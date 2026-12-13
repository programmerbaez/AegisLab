use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Mutex, time::Duration};
use thiserror::Error;
#[derive(Debug, Error)]
pub enum AppError {
    #[error("No se pudo acceder al almacenamiento local")]
    Database(#[from] rusqlite::Error),
    #[error("No se pudo interpretar la configuración")]
    Serialization(#[from] serde_json::Error),
    #[error("Almacenamiento temporalmente no disponible")]
    Lock,
    #[error("Versión de base de datos no compatible")]
    Schema,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Theme { System, Light, Dark }
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Preferences { pub theme: Theme }
impl Default for Preferences { fn default() -> Self { Self { theme: Theme::System } } }
pub struct Store(Mutex<Connection>);
impl Store {
    pub fn open(path: &Path) -> Result<Self, AppError> {
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(3))?;
        let tx = conn.transaction()?;
        let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match version {
            0 => { tx.execute_batch("CREATE TABLE preferences (id INTEGER PRIMARY KEY CHECK(id = 1), value TEXT NOT NULL); PRAGMA user_version = 1;")?; }
            1 => {},
            _ => return Err(AppError::Schema),
        }
        tx.commit()?;
        tracing::info!("Almacenamiento inicializado");
        Ok(Self(Mutex::new(conn)))
    }
    pub fn load(&self) -> Result<Preferences, AppError> {
        let conn = self.0.lock().map_err(|_| AppError::Lock)?;
        let raw: Option<String> = conn.query_row("SELECT value FROM preferences WHERE id = 1", [], |r| r.get(0)).optional()?;
        match raw { Some(s) => Ok(serde_json::from_str(&s)?), None => Ok(Preferences::default()) }
    }
    pub fn save(&self, prefs: Preferences) -> Result<Preferences, AppError> {
        let raw = serde_json::to_string(&prefs)?;
        let conn = self.0.lock().map_err(|_| AppError::Lock)?;
        conn.execute("INSERT INTO preferences(id,value) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET value=excluded.value", params![raw])?;
        Ok(prefs)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn default_and_update() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        assert_eq!(store.load().unwrap(), Preferences::default());
        let prefs = Preferences { theme: Theme::Dark };
        store.save(prefs.clone()).unwrap();
        assert_eq!(store.load().unwrap(), prefs);
    }
    #[test] fn invalid_theme_rejected() {
        assert!(serde_json::from_str::<Preferences>(r#"{"theme":"invalid"}"#).is_err());
    }
}
