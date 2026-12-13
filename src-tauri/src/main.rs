#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use aegis_core::{AppStatus, Preferences, Store};
use tauri::{Manager, State};
#[tauri::command]
fn app_status(_store: State<'_, Store>) -> AppStatus { aegis_core::status() }
#[tauri::command]
async fn get_preferences(store: State<'_, Store>) -> Result<Preferences, String> {
    store.load().map_err(|e| e.to_string())
}
#[tauri::command]
async fn set_preferences(prefs: Preferences, store: State<'_, Store>) -> Result<Preferences, String> {
    store.save(prefs).map_err(|e| e.to_string())
}
fn main() {
    tracing_subscriber::fmt().with_target(false).init();
    let result = tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let store = Store::open(&dir.join("aegislab.sqlite3"))?;
            app.manage(store);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![app_status, get_preferences, set_preferences])
        .run(tauri::generate_context!());
    if let Err(error) = result {
        tracing::error!(%error, "No se pudo iniciar AegisLab");
        std::process::exit(1);
    }
}
