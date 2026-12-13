use super::*;
use crate::AppError;
use std::{
    collections::HashMap,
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
    plans: HashMap<String, (Plan, Instant)>,
    active: HashMap<String, Arc<AtomicBool>>,
}

pub struct Orchestrator {
    store: Arc<Store>,
    pub(super) engines: Vec<Arc<dyn Scanner>>,
    queue: Mutex<Queue>,
    slots: Arc<Semaphore>,
    emit: Box<dyn Fn(Event) + Send + Sync>,
}

impl Orchestrator {
    pub fn new(
        store: Arc<Store>,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Self, AppError> {
        store.recover_audits()?;
        Ok(Self {
            store,
            engines: vec![Arc::new(Inventory)],
            queue: Mutex::default(),
            slots: Arc::new(Semaphore::new(SLOTS as usize)),
            emit: Box::new(emit),
        })
    }

    pub fn plan(
        &self,
        project_id: i64,
        profile: Profile,
        exclusions: Vec<String>,
        engines: Vec<String>,
    ) -> Result<Plan, String> {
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
        let plan = self.prepare(project_id, profile, exclusions, &engines)?;
        let mut queue = self.queue.lock().map_err(|_| BUSY)?;
        queue
            .plans
            .retain(|_, (_, time)| time.elapsed().as_secs() < 600);
        if queue.plans.len() >= 32 {
            let oldest = queue
                .plans
                .iter()
                .min_by_key(|(_, (_, time))| *time)
                .unwrap()
                .0
                .clone();
            queue.plans.remove(&oldest);
        }
        queue
            .plans
            .insert(plan.id.clone(), (plan.clone(), Instant::now()));
        Ok(plan)
    }

    fn prepare(
        &self,
        project_id: i64,
        profile: Profile,
        exclusions: Vec<String>,
        selected: &[String],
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
            let included = match profile {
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
            } else if e.requirements.iter().any(|r| r != "local") {
                Some("requirements")
            } else if !e.technologies.iter().any(|t| t == "*") {
                Some("technology")
            } else if e.cpu_percent > prefs.cpu_percent || e.memory_mb > prefs.memory_mb {
                Some("resources")
            } else {
                concurrency = concurrency
                    .min(u32::from(prefs.cpu_percent) / u32::from(e.cpu_percent.max(1)))
                    .min(prefs.memory_mb / e.memory_mb.max(1));
                None
            }
            .map(str::to_owned);
            engines.push(e);
        }
        Ok(Plan {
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
        if q.active.len() >= 32 {
            return Err(BUSY.into());
        }
        let (plan, created) = q.plans.remove(plan_id).ok_or(STALE)?;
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
        )?;
        current.id.clone_from(&plan.id);
        if current != plan {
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
            if this.execute(&mut job, cancel).await.is_err() {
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
        if let Ok(q) = self.queue.lock() {
            for flag in q.active.values() {
                flag.store(true, Ordering::Relaxed);
            }
        }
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

    async fn execute(&self, job: &mut Job, cancel: Arc<AtomicBool>) -> Result<(), AppError> {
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
                let stop = Arc::new(AtomicBool::new(false));
                let progress = Arc::new(AtomicU8::new(0));
                let began = Instant::now();
                let limit = Duration::from_millis(desc.timeout_ms);
                let mut task = {
                    let (stop, progress) = (stop.clone(), progress.clone());
                    tokio::task::spawn_blocking(move || {
                        // Un motor tardío no libera su plaza hasta salir realmente.
                        let _permit = permit;
                        scanner.run(Context {
                            plan: &plan,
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
