#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod files;
mod preferences;

use aegis_core::performance::{
    PerformanceConfig, PerformanceEngine, PerformanceResult, PerformanceSnapshot,
};
use aegis_core::{
    audit::{Job, Orchestrator, Plan, Profile},
    AppStatus, Detection, Detector, Preferences, Project, Storage, Store,
};
use files::{ensure_private_dir, Files};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::{Emitter, Manager, State};
use tracing_subscriber::{filter::Targets, prelude::*};

// Un fallo de apertura no debe abortar Tauri ni crear una base vacía.
struct Database(Result<Arc<Store>, aegis_core::AppError>);

struct Audits(Result<Arc<Orchestrator>, String>);
#[tauri::command]
fn performance_start(
    profile: String,
    custom: Option<PerformanceConfig>,
    engine: State<'_, PerformanceEngine>,
) -> Result<PerformanceSnapshot, String> {
    engine.start(profile, custom)?;
    Ok(engine.snapshot())
}
#[tauri::command]
fn performance_stop(engine: State<'_, PerformanceEngine>) -> Result<(), String> {
    engine.stop();
    Ok(())
}
#[tauri::command]
fn performance_snapshot(engine: State<'_, PerformanceEngine>) -> PerformanceSnapshot {
    engine.snapshot()
}
#[tauri::command]
fn performance_history(engine: State<'_, PerformanceEngine>) -> Vec<PerformanceResult> {
    engine.history()
}

impl Audits {
    fn get(&self) -> Result<&Arc<Orchestrator>, String> {
        self.0.as_ref().map_err(Clone::clone)
    }
}

#[derive(Default)]
struct Reader {
    detector: Arc<tauri::async_runtime::Mutex<Detector>>,
}

impl Reader {
    fn idle(&self) -> Result<impl std::ops::DerefMut<Target = Detector> + Send + 'static, String> {
        self.detector
            .clone()
            .try_lock_owned()
            .map_err(|_| "Hay una detección en curso".into())
    }
}

impl Database {
    fn get(&self) -> Result<&Store, String> {
        self.0.as_deref().map_err(|e| e.to_string())
    }
}

#[derive(Serialize, Clone)]
struct Locations {
    local: PathBuf,
    documents: Option<PathBuf>,
    recovery: Option<String>,
}

impl Locations {
    fn documents_dir(&self) -> Result<&Path, String> {
        let dir = self
            .documents
            .as_deref()
            .ok_or("Documentos no está disponible")?;
        ensure_private_dir(dir).map_err(|_| "No se pudo preparar el directorio de copias")?;
        Ok(dir)
    }

    fn save(&self, store: &Store, prefs: Preferences) -> Result<Preferences, String> {
        prefs.validate().map_err(|e| e.to_string())?;
        if matches!(prefs.storage, Storage::Documents) {
            self.documents_dir()?;
        }
        store.save(prefs).map_err(|e| e.to_string())
    }

    fn snapshot(&self, store: &Store, prefs: &Preferences) -> Result<(), String> {
        store.backup().map_err(|e| e.to_string())?;
        if matches!(prefs.storage, Storage::Documents) {
            let file = self.documents_dir()?.join("aegislab.backup.sqlite3");
            store.backup_to(&file).map_err(|e| e.to_string())?;
        }
        let _ = fs::remove_file(self.local.join("backup.failed"));
        Ok(())
    }
}

#[tauri::command]
fn app_status(store: State<'_, Database>) -> AppStatus {
    let mut status = aegis_core::status();
    status.database_ready = store.0.is_ok();
    status
}

#[tauri::command]
fn get_storage(locations: State<'_, Locations>) -> Locations {
    locations.inner().clone()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OptionalTool {
    id: &'static str,
    name: &'static str,
    purpose: &'static str,
    status: &'static str,
    version: Option<String>,
}

#[tauri::command]
fn optional_tools() -> Vec<OptionalTool> {
    if std::env::consts::OS != "macos" {
        return Vec::new();
    }
    const TOOLS: &[(&str, &str, &str, &[&str])] = &[
        (
            "gitleaks",
            "Gitleaks",
            "Secret detection",
            &[
                "/opt/homebrew/bin/gitleaks",
                "/usr/local/bin/gitleaks",
                "/usr/bin/gitleaks",
            ],
        ),
        (
            "osv-scanner",
            "OSV-Scanner",
            "Dependency vulnerabilities",
            &[
                "/opt/homebrew/bin/osv-scanner",
                "/usr/local/bin/osv-scanner",
                "/usr/bin/osv-scanner",
            ],
        ),
        (
            "cargo-audit",
            "cargo-audit",
            "Rust dependency audit",
            &[
                "/opt/homebrew/bin/cargo-audit",
                "/usr/local/bin/cargo-audit",
                "/usr/bin/cargo-audit",
            ],
        ),
        (
            "semgrep",
            "Semgrep",
            "Static analysis",
            &[
                "/opt/homebrew/bin/semgrep",
                "/usr/local/bin/semgrep",
                "/usr/bin/semgrep",
            ],
        ),
        (
            "zap",
            "OWASP ZAP",
            "Dynamic application security testing",
            &[],
        ),
        (
            "cargo-deny",
            "cargo-deny",
            "Dependency policy and license checks",
            &[
                "/opt/homebrew/bin/cargo-deny",
                "/usr/local/bin/cargo-deny",
                "/usr/bin/cargo-deny",
            ],
        ),
        (
            "trivy",
            "Trivy",
            "Vulnerability and configuration scanning",
            &[
                "/opt/homebrew/bin/trivy",
                "/usr/local/bin/trivy",
                "/usr/bin/trivy",
            ],
        ),
        (
            "k6",
            "k6",
            "Load testing",
            &["/opt/homebrew/bin/k6", "/usr/local/bin/k6", "/usr/bin/k6"],
        ),
        (
            "cargo-fuzz",
            "cargo-fuzz",
            "Rust fuzzing",
            &[
                "/opt/homebrew/bin/cargo-fuzz",
                "/usr/local/bin/cargo-fuzz",
                "/usr/bin/cargo-fuzz",
            ],
        ),
        ("playwright", "Playwright", "Browser automation", &[]),
    ];
    TOOLS
        .iter()
        .map(|(id, name, purpose, paths)| {
            let detected = paths.iter().any(|path| Path::new(path).is_file());
            OptionalTool {
                id,
                name,
                purpose,
                status: if detected { "detected" } else { "pending" },
                version: None,
            }
        })
        .collect()
}

#[tauri::command]
async fn get_preferences(store: State<'_, Database>) -> Result<Preferences, String> {
    store.get()?.load().map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_preferences(
    prefs: Preferences,
    store: State<'_, Database>,
    locations: State<'_, Locations>,
) -> Result<Preferences, String> {
    locations.save(store.get()?, prefs)
}

#[tauri::command]
async fn reset_preferences(store: State<'_, Database>) -> Result<Preferences, String> {
    let store = store.get()?;
    let current = store.load().map_err(|e| e.to_string())?;
    store
        .save(Preferences {
            setup_complete: current.setup_complete,
            ..Preferences::default()
        })
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_preferences(store: State<'_, Database>) -> Result<String, String> {
    preferences::export(store.get()?.load().map_err(|e| e.to_string())?)
}

#[tauri::command]
async fn import_preferences(
    json: String,
    store: State<'_, Database>,
    locations: State<'_, Locations>,
) -> Result<Preferences, String> {
    let store = store.get()?;
    let current = store.load().map_err(|e| e.to_string())?;
    let prefs = preferences::import(&json, &current)?;
    locations.save(store, prefs)
}

#[tauri::command]
async fn get_projects(store: State<'_, Database>) -> Result<Vec<Project>, String> {
    store.get()?.projects().map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_project(
    name: String,
    path: String,
    store: State<'_, Database>,
) -> Result<Vec<Project>, String> {
    store
        .get()?
        .add_project(name, path)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_project(
    id: i64,
    name: String,
    path: String,
    store: State<'_, Database>,
    reader: State<'_, Reader>,
    audits: State<'_, Audits>,
) -> Result<Vec<Project>, String> {
    let mut detector = reader.idle()?;
    let list = store
        .get()?
        .update_project(id, name, path)
        .map_err(|e| e.to_string())?;
    if let Ok(worker) = audits.get() {
        worker.clear_source_cache();
    }
    *detector = Detector::default();
    Ok(list)
}

#[tauri::command]
async fn remove_project(
    id: i64,
    store: State<'_, Database>,
    reader: State<'_, Reader>,
    audits: State<'_, Audits>,
) -> Result<Vec<Project>, String> {
    let mut detector = reader.idle()?;
    let list = store.get()?.remove_project(id).map_err(|e| e.to_string())?;
    if let Ok(worker) = audits.get() {
        worker.clear_source_cache();
    }
    *detector = Detector::default();
    Ok(list)
}

#[tauri::command]
async fn detect_project(
    id: i64,
    exclusions: Vec<String>,
    app: tauri::AppHandle,
) -> Result<Detection, String> {
    let reader = app.state::<Reader>();
    let mut detector = reader.idle()?;
    let request = app.state::<Audits>().get()?.begin_detection()?;
    tauri::async_runtime::spawn_blocking(move || {
        let result = request.run(&mut detector, id, &exclusions);
        tracing::info!(ok = result.is_ok(), "Detección local");
        result
    })
    .await
    .map_err(|_| "No se pudo completar la detección")?
}

#[tauri::command]
async fn scan_dependencies(
    project_id: i64,
    online: bool,
    exclusions: Vec<String>,
    app: tauri::AppHandle,
) -> Result<aegis_core::sca::Report, String> {
    let mut detector = app.state::<Reader>().idle()?;
    let request = app.state::<Audits>().get()?.begin_detection()?;
    let cache = app
        .try_state::<Files>()
        .and_then(|files| files.dependency_cache().ok());
    tauri::async_runtime::spawn_blocking(move || {
        request.dependencies(
            &mut detector,
            project_id,
            &exclusions,
            cache.as_deref(),
            online,
        )
    })
    .await
    .map_err(|_| "No se pudo completar el análisis de dependencias")?
}

#[tauri::command]
fn dependency_sbom(project_id: i64, reader: State<'_, Reader>) -> Result<String, String> {
    reader.idle()?.dependency_sbom(project_id)
}

#[tauri::command]
fn cancel_detection(audits: State<'_, Audits>) -> Result<(), String> {
    audits.get()?.cancel_detection();
    tracing::info!("Cancelación de detección solicitada");
    Ok(())
}

#[tauri::command]
fn security_stopped(audits: State<'_, Audits>) -> bool {
    audits.get().map_or(true, |a| a.stopped())
}

#[tauri::command]
fn stop_all(audits: State<'_, Audits>) -> Result<(), String> {
    let result = audits.get()?.stop_all();
    tracing::warn!(persisted = result.is_ok(), "Parada global activada");
    result
}

#[tauri::command]
fn resume_operations(audits: State<'_, Audits>) -> Result<(), String> {
    let result = audits.get()?.resume();
    tracing::info!(ok = result.is_ok(), "Solicitud de reactivación");
    result
}

#[tauri::command]
fn import_api_contract(raw: String) -> Result<Vec<aegis_core::audit::Endpoint>, &'static str> {
    aegis_core::audit::import_api_contract(&raw)
}

#[tauri::command]
async fn plan_database(
    project_id: i64,
    raw: Option<String>,
    lab: bool,
    audits: State<'_, Audits>,
) -> Result<Plan, String> {
    audits.get()?.plan_database(project_id, raw.as_deref(), lab)
}

#[tauri::command]
async fn plan_audit(
    project_id: i64,
    profile: Profile,
    exclusions: Vec<String>,
    engines: Vec<String>,
    auth: Option<aegis_core::audit::AuthConfig>,
    api: Option<aegis_core::audit::ApiConfig>,
    audits: State<'_, Audits>,
) -> Result<Plan, String> {
    let result = audits
        .get()?
        .plan_with_labs(project_id, profile, exclusions, engines, auth, api);
    tracing::info!(ok = result.is_ok(), "Plan local");
    result
}

#[tauri::command]
async fn approve_audit(plan_id: String, audits: State<'_, Audits>) -> Result<String, String> {
    let result = audits.get()?.approve(&plan_id);
    tracing::info!(ok = result.is_ok(), "Aprobación de auditoría");
    result
}

#[tauri::command]
async fn cancel_audit(id: String, audits: State<'_, Audits>) -> Result<(), String> {
    let result = audits.get()?.cancel(&id);
    tracing::info!(ok = result.is_ok(), "Solicitud de cancelación de auditoría");
    result
}

#[tauri::command]
async fn review_finding(
    job_id: String,
    engine: String,
    id: String,
    review: Option<aegis_core::audit::Review>,
    store: State<'_, Database>,
) -> Result<Job, String> {
    store
        .get()?
        .review_finding(&job_id, &engine, &id, review)
        .map_err(|_| "No se pudo actualizar el hallazgo".into())
}

#[tauri::command]
async fn list_audits(
    store: State<'_, Database>,
    audits: State<'_, Audits>,
) -> Result<Vec<Job>, String> {
    audits.get()?;
    store.get()?.list_audits().map_err(|e| e.to_string())
}

#[tauri::command]
async fn compare_audits(
    before_id: String,
    after_id: String,
    store: State<'_, Database>,
    audits: State<'_, Audits>,
) -> Result<aegis_core::audit::regression::Comparison, String> {
    audits.get()?;
    let jobs = store.get()?.list_audits().map_err(|e| e.to_string())?;
    let before = jobs
        .iter()
        .find(|job| job.id == before_id)
        .ok_or("No se encontró la auditoría base")?;
    let after = jobs
        .iter()
        .find(|job| job.id == after_id)
        .ok_or("No se encontró la auditoría comparada")?;
    aegis_core::audit::regression::compare(before, after).map_err(str::to_owned)
}

#[tauri::command]
async fn backup(store: State<'_, Database>, locations: State<'_, Locations>) -> Result<(), String> {
    let store = store.get()?;
    let prefs = store.load().map_err(|e| e.to_string())?;
    locations.snapshot(store, &prefs)
}

#[tauri::command]
async fn clear_cache(
    files: State<'_, Files>,
    reader: State<'_, Reader>,
    audits: State<'_, Audits>,
) -> Result<(), String> {
    let mut detector = reader.idle()?;
    *detector = Detector::default();
    if let Ok(worker) = audits.get() {
        worker.clear_source_cache();
    }
    files
        .clear_cache()
        .map_err(|_| "No se pudo vaciar la caché".into())
}

fn shutdown(app: &tauri::AppHandle) {
    app.state::<PerformanceEngine>().stop();
    if let Ok(audits) = app.state::<Audits>().get() {
        audits.cancel_all();
    }
    let db = app.state::<Database>();
    let locations = app.state::<Locations>();
    if let Ok(store) = db.get() {
        let result = store.load().map_err(|e| e.to_string()).and_then(|prefs| {
            if prefs.setup_complete && prefs.auto_backup {
                locations.snapshot(store, &prefs)?;
            }
            Ok(())
        });
        if result.is_err() {
            let _ = fs::File::create_new(locations.local.join("backup.failed"));
            tracing::error!("No se pudo completar la copia automática");
        }
    }
    if app
        .try_state::<Files>()
        .is_some_and(|files| files.cleanup().is_err())
    {
        tracing::warn!("No se pudieron eliminar los temporales de sesión");
    }
    tracing::info!("Sesión cerrada");
}

fn main() {
    let result = tauri::Builder::default()
        .setup(|app| {
            let paths = app.path();
            let local = paths.app_data_dir()?;
            let files = Files::new(&paths.app_cache_dir()?, &paths.app_log_dir()?, &paths.temp_dir()?);
            if let Ok(files) = files {
                tracing_subscriber::registry()
                    .with(Targets::new().with_target("aegislab", tracing::Level::INFO))
                    .with(tracing_subscriber::fmt::layer().with_ansi(false).with_target(false).with_writer(files.log_writer()))
                    .try_init()?;
                app.manage(files);
            }
            let store = ensure_private_dir(&local)
                .map_err(|_| aegis_core::AppError::Database)
                .and_then(|()| Store::open(&local.join("aegislab.sqlite3")));
            let recovery = match &store {
                Ok(db) => db.recovery().or_else(|| local.join("backup.failed").exists()
                    .then(|| "La última copia automática no se completó. Revisa el destino y vuelve a intentarlo.".into())),
                Err(err) => {
                    tracing::error!("No se pudo abrir la base de datos");
                    Some(err.to_string())
                }
            };
            app.manage(Locations {
                local,
                documents: paths.document_dir().ok().map(|p| p.join("AegisLab Backups")),
                recovery,
            });
            let store = store.map(Arc::new);
            let handle = app.handle().clone();
            let audits = store.as_ref().map_err(ToString::to_string).and_then(|db| {
                Orchestrator::new(db.clone(), move |event| {
                    let _ = handle.emit("audit-progress", event);
                }).map(Arc::new).map_err(|e| e.to_string())
            });
            app.manage(Audits(audits));
            app.manage(Database(store));
            app.manage(Reader::default());
            app.manage(PerformanceEngine::default());
            tracing::info!("Sesión iniciada");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_status, get_storage, optional_tools, get_preferences, set_preferences,
            reset_preferences, export_preferences, import_preferences,
            get_projects, add_project, update_project, remove_project,
            detect_project, cancel_detection, backup, clear_cache,
            scan_dependencies, dependency_sbom,
            security_stopped, stop_all, resume_operations,
            import_api_contract, plan_audit, plan_database, approve_audit, cancel_audit, list_audits, compare_audits, review_finding,
            performance_start, performance_stop, performance_snapshot, performance_history
        ])
        .build(tauri::generate_context!());
    match result {
        Ok(app) => app.run(|handle, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                shutdown(handle);
            }
        }),
        Err(_) => {
            eprintln!("No se pudo iniciar AegisLab. Comprueba el almacenamiento local.");
            std::process::exit(1);
        }
    }
}
