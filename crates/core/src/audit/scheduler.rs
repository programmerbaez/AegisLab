use super::*;
use crate::{budget, security, AppError, Detection};
use std::{
    collections::HashMap,
    fs, io,
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};
use uuid::Uuid;

const SLOTS: u32 = 2;
const TICK: Duration = Duration::from_millis(50);
const BUSY: &str = "Cola de auditorías no disponible";
const STALE: &str = "Genera un nuevo plan";

#[derive(Default)]
struct Queue {
    stopped: bool,
    generation: u64,
    plans: HashMap<String, (Plan, Instant, Arc<Scope>)>,
    active: HashMap<String, Arc<AtomicBool>>,
}

impl Queue {
    fn generation(&self) -> Result<u64, String> {
        if self.stopped {
            return Err("Parada global activa".into());
        }
        Ok(self.generation)
    }
}

pub struct Orchestrator {
    store: Arc<Store>,
    source: Arc<SourceCache>,
    pub(super) engines: Vec<Arc<dyn Scanner>>,
    queue: Mutex<Queue>,
    manual_cancel: AtomicBool,
    slots: Arc<Semaphore>,
    emit: Box<dyn Fn(Event) + Send + Sync>,
}

pub struct ManualRead {
    owner: Arc<Orchestrator>,
    _permit: OwnedSemaphorePermit,
}

impl ManualRead {
    pub fn dependencies(
        self,
        detector: &mut Detector,
        id: i64,
        exclusions: &[String],
        cache: Option<&Path>,
        online: bool,
    ) -> Result<crate::sca::Report, String> {
        let cancel = &self.owner.manual_cancel;
        budget::checkpoint(cancel)?;
        let prefs = self.owner.store.load().map_err(|e| e.to_string())?;
        let _budget = budget::start(prefs.cpu_percent, prefs.memory_mb, Duration::from_secs(120))?;
        let path = self
            .owner
            .store
            .project_path(id)
            .map_err(|e| e.to_string())?;
        let scope = Scope::open(Path::new(&path))?;
        let report = crate::sca::analyze(&scope, exclusions, cache, online, cancel)?;
        let sbom = report.sbom()?;
        budget::checkpoint(cancel)?;
        detector.sbom = Some((id, sbom));
        Ok(report)
    }

    pub fn run(
        self,
        detector: &mut Detector,
        id: i64,
        exclusions: &[String],
    ) -> Result<Detection, String> {
        let cancel = &self.owner.manual_cancel;
        budget::checkpoint(cancel)?;
        let prefs = self.owner.store.load().map_err(|e| e.to_string())?;
        let _budget = budget::start(prefs.cpu_percent, prefs.memory_mb, Duration::from_secs(120))?;
        detector.detect(&self.owner.store, id, exclusions, cancel)
    }
}

impl Orchestrator {
    pub fn new(
        store: Arc<Store>,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Self, AppError> {
        store.recover_audits()?;
        let source = Arc::new(SourceCache::default());
        let stopped = !matches!(fs::symlink_metadata(store.stop_marker()), Err(e) if e.kind()==io::ErrorKind::NotFound);
        Ok(Self {
            store,
            engines: vec![
                Arc::new(Inventory),
                Arc::new(Desktop),
                source.clone(),
                Arc::new(Secrets { history: false }),
                Arc::new(Secrets { history: true }),
                Arc::new(web::Lab),
                Arc::new(auth::Lab),
                Arc::new(api::Lab),
                Arc::new(database::Audit),
            ],
            source,
            queue: Mutex::new(Queue {
                stopped,
                ..Queue::default()
            }),
            manual_cancel: AtomicBool::new(false),
            slots: Arc::new(Semaphore::new(SLOTS as usize)),
            emit: Box::new(emit),
        })
    }

    pub fn clear_source_cache(&self) {
        self.source.clear();
    }

    pub fn plan(
        &self,
        project_id: i64,
        profile: Profile,
        exclusions: Vec<String>,
        engines: Vec<String>,
    ) -> Result<Plan, String> {
        self.plan_with_auth(project_id, profile, exclusions, engines, None)
    }

    pub fn plan_with_auth(
        &self,
        project_id: i64,
        profile: Profile,
        exclusions: Vec<String>,
        engines: Vec<String>,
        auth: Option<AuthConfig>,
    ) -> Result<Plan, String> {
        self.plan_with_labs(project_id, profile, exclusions, engines, auth, None)
    }

    pub fn plan_with_labs(
        &self,
        project_id: i64,
        profile: Profile,
        exclusions: Vec<String>,
        engines: Vec<String>,
        auth: Option<AuthConfig>,
        api: Option<ApiConfig>,
    ) -> Result<Plan, String> {
        let generation = self.queue.lock().map_err(|_| BUSY)?.generation()?;
        if engines.iter().any(|id| id == "apiLab") != api.is_some()
            || api
                .as_ref()
                .is_some_and(|config| engines.len() != 1 || !config.valid())
        {
            return Err("Contrato o caso de API no válido".into());
        }
        if engines.iter().any(|id| id == "authLab") != auth.is_some()
            || auth.as_ref().is_some_and(|config| !config.valid())
        {
            return Err("Configuración de acceso no válida".into());
        }
        if engines.iter().any(|id| id == "database")
            || engines.len() > self.engines.len()
            || (!engines.is_empty() && profile != Profile::Custom)
            || engines.iter().enumerate().any(|(i, id)| {
                engines[..i].contains(id) || !self.engines.iter().any(|e| e.descriptor().id == *id)
            })
        {
            return Err("Selección de motores no válida".into());
        }
        let mut filters = ignore::gitignore::GitignoreBuilder::new(".");
        if exclusions.len() > 64
            || exclusions.iter().any(|s| {
                s.len() > 256
                    || s.trim().is_empty()
                    || s.chars().any(char::is_control)
                    || filters.add_line(None, s).is_err()
            })
            || filters.build().is_err()
        {
            return Err("Exclusiones no válidas".into());
        }
        let plan = self.prepare(project_id, profile, exclusions, &engines, auth, api)?;
        self.remember(plan, generation)
    }

    pub fn plan_database(
        &self,
        project_id: i64,
        raw: Option<&str>,
        lab: bool,
    ) -> Result<Plan, String> {
        let generation = self.queue.lock().map_err(|_| BUSY)?.generation()?;
        let config = DatabasePlan::parse(raw, lab)?;
        let mut plan = self.prepare(
            project_id,
            Profile::Custom,
            vec![],
            &["database".into()],
            None,
            None,
        )?;
        plan.database = Some(config);
        self.remember(plan, generation)
    }

    fn remember(&self, plan: Plan, generation: u64) -> Result<Plan, String> {
        let scope = Arc::new(Scope::open(Path::new(&plan.path))?);
        let mut queue = self.queue.lock().map_err(|_| BUSY)?;
        if queue.generation()? != generation {
            return Err(STALE.into());
        }
        queue
            .plans
            .retain(|_, (_, time, _)| time.elapsed().as_secs() < 600);
        if queue.plans.len() >= 32 {
            let oldest = queue
                .plans
                .iter()
                .min_by_key(|(_, (_, time, _))| *time)
                .unwrap()
                .0
                .clone();
            queue.plans.remove(&oldest);
        }
        queue
            .plans
            .insert(plan.id.clone(), (plan.clone(), Instant::now(), scope));
        Ok(plan)
    }

    fn prepare(
        &self,
        project_id: i64,
        profile: Profile,
        exclusions: Vec<String>,
        selected: &[String],
        auth: Option<AuthConfig>,
        api: Option<ApiConfig>,
    ) -> Result<Plan, String> {
        let project = self
            .store
            .projects()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|p| p.id == project_id)
            .ok_or(STALE)?;
        let prefs = self.store.load().map_err(|e| e.to_string())?;
        let mut concurrency = SLOTS;
        let mut engines = Vec::new();
        for scanner in &self.engines {
            let mut e = scanner.descriptor();
            let has = |name| e.capabilities.iter().any(|c| c == name);
            let exclusive = has("webLab") || has("authLab") || has("apiLab") || has("database");
            let included = match profile {
                _ if has("gitHistory") || exclusive => {
                    profile == Profile::Custom && selected.contains(&e.id)
                }
                Profile::Quick => has("inventory") || has("quick"),
                Profile::Full => !has("deep") && !has("performance"),
                Profile::Deep => !has("performance"),
                Profile::Performance => has("performance"),
                Profile::Custom => selected.contains(&e.id),
            };
            e.skip = if !included {
                Some("profile")
            } else if e.risk != "readOnly" {
                Some("risk")
            } else if !security::static_allowed(&e.risk, &e.requirements) {
                Some("requirements")
            } else if !e.technologies.iter().any(|t| t == "*") {
                Some("technology")
            } else if !(1..=prefs.cpu_percent).contains(&e.cpu_percent)
                || !(1..=prefs.memory_mb).contains(&e.memory_mb)
                || !(1..=120_000).contains(&e.timeout_ms)
            {
                Some("resources")
            } else {
                if exclusive {
                    concurrency = 1;
                }
                concurrency = concurrency
                    .min(u32::from(prefs.cpu_percent) / u32::from(e.cpu_percent.max(1)))
                    .min(prefs.memory_mb / e.memory_mb.max(1));
                None
            }
            .map(str::to_owned);
            engines.push(e);
        }
        Ok(Plan {
            database: None,
            api,
            auth,
            id: Uuid::new_v4().to_string(),
            project_id,
            project: project.name,
            path: project.path,
            profile,
            exclusions,
            engines,
            concurrency,
        })
    }

    pub fn approve(self: &Arc<Self>, plan_id: &str) -> Result<String, String> {
        let mut q = self.queue.lock().map_err(|_| BUSY)?;
        let generation = q.generation()?;
        if q.active.len() >= 32 {
            return Err(BUSY.into());
        }
        let (plan, created, scope) = q.plans.remove(plan_id).ok_or(STALE)?;
        drop(q);
        let eligible: Vec<_> = plan
            .engines
            .iter()
            .filter(|e| e.skip.is_none())
            .map(|e| e.id.clone())
            .collect();
        if created.elapsed().as_secs() >= 600 || eligible.is_empty() {
            return Err(STALE.into());
        }
        let mut current = self.prepare(
            plan.project_id,
            plan.profile,
            plan.exclusions.clone(),
            &eligible,
            plan.auth.clone(),
            plan.api.clone(),
        )?;
        current.id.clone_from(&plan.id);
        current.database.clone_from(&plan.database);
        if current != plan || !scope.same_root(&Scope::open(Path::new(&plan.path))?) {
            return Err(STALE.into());
        }
        let mut q = self.queue.lock().map_err(|_| BUSY)?;
        if q.generation()? != generation
            || q.active.len() >= 32
            || created.elapsed().as_secs() >= 600
        {
            return Err(STALE.into());
        }
        let id = Uuid::new_v4().to_string();
        let job = Job {
            id: id.clone(),
            plan,
            state: State::Queued,
            progress: 0,
            elapsed_ms: 0,
            results: vec![],
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| BUSY)?;
        self.store.create_audit(&job).map_err(|e| e.to_string())?;
        q.active.insert(id.clone(), cancel.clone());
        drop(q);
        self.event(&job, None);
        let this = self.clone();
        runtime.spawn(async move {
            let mut job = job;
            if this.execute(&mut job, cancel, scope).await.is_err() {
                job.state = State::Interrupted;
                let _ = this.store.save_audit(&job);
                this.event(&job, None);
            }
            if let Ok(mut q) = this.queue.lock() {
                q.active.remove(&job.id);
            }
        });
        Ok(id)
    }

    pub fn cancel(&self, id: &str) -> Result<(), String> {
        let q = self.queue.lock().map_err(|_| BUSY)?;
        q.active
            .get(id)
            .ok_or(STALE)?
            .store(true, Ordering::Relaxed);
        Ok(())
    }

    pub fn cancel_all(&self) {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        self.halt(&mut q);
    }

    fn halt(&self, q: &mut Queue) {
        q.stopped = true;
        q.generation = q.generation.wrapping_add(1);
        q.plans.clear();
        self.cancel_detection();
        for flag in q.active.values() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    pub fn stopped(&self) -> bool {
        self.queue.lock().map_or(true, |q| q.stopped)
    }

    pub fn stop_all(&self) -> Result<(), String> {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        self.halt(&mut q);
        match fs::File::create_new(self.store.stop_marker()) {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            Err(_) => Err("Parada activa, pero no se pudo guardar para el reinicio".into()),
        }
    }

    pub fn resume(&self) -> Result<(), String> {
        let mut q = self.queue.lock().map_err(|_| BUSY)?;
        if let Err(e) = fs::remove_file(self.store.stop_marker()) {
            if e.kind() != io::ErrorKind::NotFound {
                return Err("No se pudo desactivar la parada".into());
            }
        }
        q.stopped = false;
        Ok(())
    }

    pub fn cancel_detection(&self) {
        self.manual_cancel.store(true, Ordering::Relaxed);
    }

    pub fn begin_detection(self: &Arc<Self>) -> Result<ManualRead, String> {
        let q = self.queue.lock().map_err(|_| BUSY)?;
        q.generation()?;
        // El lector manual ocupa ambas plazas y no puede rearmar otra lectura.
        let permit = self
            .slots
            .clone()
            .try_acquire_many_owned(SLOTS)
            .map_err(|_| BUSY)?;
        self.manual_cancel.store(false, Ordering::Relaxed);
        Ok(ManualRead {
            owner: self.clone(),
            _permit: permit,
        })
    }

    fn event(&self, job: &Job, engine: Option<&str>) {
        (self.emit)(Event {
            id: job.id.clone(),
            state: job.state,
            progress: job.progress,
            engine: engine.map(str::to_owned),
            elapsed_ms: job.elapsed_ms,
        });
    }

    fn save(&self, job: &Job, engine: Option<&str>) -> Result<(), AppError> {
        self.store.save_audit(job)?;
        self.event(job, engine);
        Ok(())
    }

    async fn acquire(
        &self,
        concurrency: u32,
        cancel: &AtomicBool,
    ) -> Result<Option<OwnedSemaphorePermit>, AppError> {
        // La cola FIFO del semáforo conserva el turno entre comprobaciones de cancelación.
        let acquire = self.slots.clone().acquire_many_owned(SLOTS / concurrency);
        tokio::pin!(acquire);
        while !cancel.load(Ordering::Relaxed) {
            if let Ok(result) = timeout(TICK, &mut acquire).await {
                return result.map(Some).map_err(|_| AppError::Lock);
            }
        }
        Ok(None)
    }

    async fn execute(
        &self,
        job: &mut Job,
        cancel: Arc<AtomicBool>,
        scope: Arc<Scope>,
    ) -> Result<(), AppError> {
        let Some(first) = self.acquire(job.plan.concurrency, &cancel).await? else {
            job.state = State::Cancelled;
            return self.save(job, None);
        };
        let mut reservation = Some(first);
        let start = Instant::now();
        job.state = State::Running;
        self.save(job, None)?;
        let total = job.plan.engines.iter().filter(|e| e.skip.is_none()).count();
        let mut finished = 0;
        for (index, scanner) in self.engines.iter().enumerate() {
            let desc = job.plan.engines[index].clone();
            let mut result = Outcome {
                database_checks: vec![],
                cases: vec![],
                matrix: vec![],
                checks: vec![],
                findings: vec![],
                engine: desc.id.clone(),
                state: State::Skipped,
                passed: 0,
                metrics: BTreeMap::new(),
                error: desc.skip,
                elapsed_ms: 0,
            };
            if result.error.is_none() && !cancel.load(Ordering::Relaxed) {
                let permit = match reservation.take() {
                    Some(permit) => permit,
                    None => match self.acquire(job.plan.concurrency, &cancel).await? {
                        Some(permit) => permit,
                        None => break,
                    },
                };
                let scanner = scanner.clone();
                let plan = job.plan.clone();
                let prefs = self.store.load()?;
                let stop = Arc::new(AtomicBool::new(false));
                let progress = Arc::new(AtomicU8::new(0));
                let began = Instant::now();
                let limit = Duration::from_millis(desc.timeout_ms);
                let mut task = {
                    let scope = scope.clone();
                    let (stop, progress) = (stop.clone(), progress.clone());
                    tokio::task::spawn_blocking(move || {
                        // Un motor tardío no libera su plaza hasta salir realmente.
                        let _permit = permit;
                        if u32::from(desc.cpu_percent) * plan.concurrency
                            > u32::from(prefs.cpu_percent)
                            || desc.memory_mb * plan.concurrency > prefs.memory_mb
                        {
                            return Err("resources");
                        }
                        let _budget = budget::start(desc.cpu_percent, prefs.memory_mb, limit)
                            .map_err(|_| "resources")?;
                        if stop.load(Ordering::Relaxed) {
                            return Err("cancelled");
                        }
                        if !scope.same_root(&Scope::open(scope.path()).map_err(|_| "scope")?) {
                            return Err("scope");
                        }
                        scanner.run(Context {
                            plan: &plan,
                            scope: &scope,
                            cancel: &stop,
                            progress: &progress,
                        })
                    })
                };
                self.event(job, Some(&desc.id));
                loop {
                    let remaining = limit.saturating_sub(began.elapsed());
                    let response = timeout(remaining.min(TICK), &mut task).await;
                    if cancel.load(Ordering::Relaxed) || began.elapsed() >= limit {
                        stop.store(true, Ordering::Relaxed);
                        task.abort();
                        if cancel.load(Ordering::Relaxed) {
                            job.state = State::Cancelling;
                            self.save(job, Some(&desc.id))?;
                            result.state = State::Cancelled;
                        } else {
                            result.state = State::TimedOut;
                        }
                        break;
                    }
                    match response {
                        Ok(Ok(Ok(report))) => {
                            result.state = if report.partial {
                                State::Partial
                            } else {
                                State::Completed
                            };
                            result.metrics = report.metrics;
                            result.checks = report.checks;
                            result.matrix = report.matrix;
                            result.cases = report.cases;
                            result.database_checks = report.database_checks;
                            result.findings = report.findings;
                            if !report.partial {
                                result.passed = report.passed;
                            }
                            break;
                        }
                        Ok(failure) => {
                            result.state = State::Failed;
                            result.error =
                                Some(failure.ok().and_then(Result::err).unwrap_or("panic").into());
                            break;
                        }
                        Err(_) => {
                            let value = ((finished * 100
                                + progress.load(Ordering::Relaxed) as usize)
                                / total) as u8;
                            if job.progress != value
                                || start.elapsed().as_millis() as u64 >= job.elapsed_ms + 1000
                            {
                                job.progress = value;
                                job.elapsed_ms = start.elapsed().as_millis() as u64;
                                if let Err(error) = self.save(job, Some(&desc.id)) {
                                    stop.store(true, Ordering::Relaxed);
                                    task.abort();
                                    return Err(error);
                                }
                            }
                        }
                    }
                }
                result.elapsed_ms = began.elapsed().as_millis() as u64;
                if result.state != State::Cancelled {
                    finished += 1;
                    job.progress = (finished * 100 / total) as u8;
                }
            }
            job.results.push(result);
            job.elapsed_ms = start.elapsed().as_millis() as u64;
            self.save(job, Some(&desc.id))?;
        }
        let count = |state| job.results.iter().filter(|r| r.state == state).count();
        job.state = if cancel.load(Ordering::Relaxed) {
            State::Cancelled
        } else if count(State::Completed) == total {
            State::Completed
        } else if count(State::Completed) + count(State::Partial) > 0 {
            State::Partial
        } else if count(State::TimedOut) == total {
            State::TimedOut
        } else {
            State::Failed
        };
        self.save(job, None)
    }
}
