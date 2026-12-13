#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod files;
mod preferences;

use aegis_core::{AppStatus, Detection, Detector, Preferences, Project, Storage, Store};
use files::{ensure_private_dir, Files};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use tauri::{Manager, State};
use tracing_subscriber::{filter::Targets, prelude::*};

// Un fallo de apertura no debe abortar Tauri ni crear una base vacía.
struct Database(Result<Store, aegis_core::AppError>);

#[derive(Default)]
struct Reader {
    detector: Arc<tauri::async_runtime::Mutex<Detector>>,
    cancel: AtomicBool,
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
        self.0.as_ref().map_err(|e| e.to_string())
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
) -> Result<Vec<Project>, String> {
    let mut detector = reader.idle()?;
    let list = store
        .get()?
        .update_project(id, name, path)
        .map_err(|e| e.to_string())?;
    *detector = Detector::default();
    Ok(list)
}

#[tauri::command]
async fn remove_project(
    id: i64,
    store: State<'_, Database>,
    reader: State<'_, Reader>,
) -> Result<Vec<Project>, String> {
    let mut detector = reader.idle()?;
    let list = store.get()?.remove_project(id).map_err(|e| e.to_string())?;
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
    reader.cancel.store(false, Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || {
        let reader = app.state::<Reader>();
        let database = app.state::<Database>();
        detector.detect(database.get()?, id, &exclusions, &reader.cancel)
    })
    .await
    .map_err(|_| "No se pudo completar la detección")?
}

#[tauri::command]
fn cancel_detection(reader: State<'_, Reader>) {
    reader.cancel.store(true, Ordering::Relaxed);
}

#[tauri::command]
async fn backup(store: State<'_, Database>, locations: State<'_, Locations>) -> Result<(), String> {
    let store = store.get()?;
    let prefs = store.load().map_err(|e| e.to_string())?;
    locations.snapshot(store, &prefs)
}

#[tauri::command]
async fn clear_cache(files: State<'_, Files>, reader: State<'_, Reader>) -> Result<(), String> {
    *reader.idle()? = Detector::default();
    files
        .clear_cache()
        .map_err(|_| "No se pudo vaciar la caché".into())
}

fn shutdown(app: &tauri::AppHandle) {
    app.state::<Reader>().cancel.store(true, Ordering::Relaxed);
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
            app.manage(Database(store));
            app.manage(Reader::default());
            tracing::info!("Sesión iniciada");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_status, get_storage, get_preferences, set_preferences,
            reset_preferences, export_preferences, import_preferences,
            get_projects, add_project, update_project, remove_project,
            detect_project, cancel_detection, backup, clear_cache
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
