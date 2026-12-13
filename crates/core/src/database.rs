use crate::{projects, settings, snapshots, Preferences, Project};
use rusqlite::{Connection, ErrorCode, OpenFlags, TransactionBehavior};
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::Duration,
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("No se pudo acceder al almacenamiento local")]
    Database,
    #[error("No se pudo interpretar la configuración")]
    Serialization,
    #[error("Almacenamiento temporalmente no disponible")]
    Lock,
    #[error("Versión o estructura de base de datos no compatible")]
    Schema,
    #[error("La base de datos está dañada y no se pudo restaurar una copia válida")]
    Corrupt,
    #[error("No se pudo guardar la copia de seguridad")]
    Backup,
    #[error("Usa entre 10 y 100 % de CPU y entre 256 y 65536 MB de memoria")]
    Resources,
    #[error("Usa una ruta local absoluta sin segmentos «.» ni «..»")]
    Path,
    #[error("El nombre debe tener entre 1 y 100 caracteres")]
    Name,
    #[error("El nombre y la ruta no admiten caracteres de control")]
    Control,
    #[error("Esta ruta ya está registrada")]
    Duplicate,
    #[error("El proyecto no existe")]
    Missing,
    #[error("Espera a que terminen las auditorías del proyecto antes de editarlo o eliminarlo")]
    ActiveAudit,
}

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        match err.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::Lock,
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => Self::Corrupt,
            _ => Self::Database,
        }
    }
}

impl From<serde_json::Error> for AppError {
    fn from(_: serde_json::Error) -> Self {
        Self::Serialization
    }
}

impl From<std::io::Error> for AppError {
    fn from(_: std::io::Error) -> Self {
        Self::Backup
    }
}

const V1: &str = "
    CREATE TABLE preferences(id INTEGER PRIMARY KEY CHECK(id=1), value TEXT NOT NULL);
    PRAGMA user_version=1;";

pub(crate) const V2: &str = "
    CREATE TABLE projects(
        id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL,
        path TEXT NOT NULL, path_key TEXT NOT NULL UNIQUE);
    CREATE TABLE engines(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, version TEXT);
    CREATE TABLE audits(
        id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL REFERENCES projects ON DELETE CASCADE,
        engine_id INTEGER REFERENCES engines ON DELETE SET NULL,
        status TEXT NOT NULL, started_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, finished_at TEXT);
    CREATE TABLE findings(
        id INTEGER PRIMARY KEY, audit_id INTEGER NOT NULL REFERENCES audits ON DELETE CASCADE,
        title TEXT NOT NULL, severity TEXT NOT NULL);
    CREATE TABLE evidence(
        id INTEGER PRIMARY KEY, finding_id INTEGER NOT NULL REFERENCES findings ON DELETE CASCADE,
        description TEXT NOT NULL);
    CREATE TABLE metrics(
        id INTEGER PRIMARY KEY, audit_id INTEGER NOT NULL REFERENCES audits ON DELETE CASCADE,
        name TEXT NOT NULL, value REAL NOT NULL);
    PRAGMA user_version=2;";

const V3: &str = "
    ALTER TABLE audits ADD COLUMN public_id TEXT;
    ALTER TABLE audits ADD COLUMN job_json TEXT CHECK ((public_id IS NULL) = (job_json IS NULL));
    CREATE UNIQUE INDEX audits_public_id ON audits(public_id);
    CREATE VIEW active_audits AS
        SELECT id, project_id, job_json FROM audits
        WHERE public_id IS NOT NULL AND status IN ('queued','running','cancelling');
    PRAGMA user_version=3;";

pub(crate) fn version(conn: &Connection) -> Result<i64, AppError> {
    let version = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if !(0..=3).contains(&version) {
        return Err(AppError::Schema);
    }
    Ok(version)
}

pub(crate) fn check(conn: &Connection) -> Result<i64, AppError> {
    let version = version(conn)?;
    let integrity: String = conn.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    if integrity != "ok" {
        return Err(AppError::Corrupt);
    }
    Ok(version)
}

pub(crate) fn initialize(path: &Path) -> Result<Connection, AppError> {
    if snapshots::file_size(path)? == Some(0) {
        return Err(AppError::Corrupt);
    }
    let mut conn = Connection::open_with_flags(
        snapshots::sqlite_path(path)?,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    conn.busy_timeout(Duration::from_secs(3))?;
    conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF;")?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version = check(&tx)?;
    if version == 0 {
        tx.execute_batch(V1)?;
    }
    if version < 2 {
        settings::migrate_v1(&tx)?;
        tx.execute_batch(V2)?;
    }
    if version < 3 {
        tx.execute_batch(V3)?;
    }
    tx.prepare("SELECT id, project_id, job_json FROM active_audits")
        .map_err(|_| AppError::Schema)?;
    if tx.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE type='table' AND name IN
        ('preferences','projects','audits','engines','findings','evidence','metrics')",
        [],
        |r| r.get::<_, i64>(0),
    )? != 7
        || tx.prepare("PRAGMA foreign_key_check")?.exists([])?
    {
        return Err(AppError::Schema);
    }
    settings::load(&tx)?;
    tx.commit()?;
    Ok(conn)
}

pub struct Store {
    conn: Mutex<Connection>,
    path: PathBuf,
    recovery: Option<String>,
}

impl Store {
    pub(crate) fn stop_marker(&self) -> PathBuf {
        let mut path = self.path.as_os_str().to_owned();
        path.push(".stopped");
        path.into()
    }

    pub fn open(path: &Path) -> Result<Self, AppError> {
        let (conn, recovery) = match initialize(path) {
            Ok(conn) => (conn, None),
            Err(AppError::Corrupt | AppError::Serialization | AppError::Resources) => {
                snapshots::restore(path).map_err(|_| AppError::Corrupt)?;
                let notice = "Se restauró la última copia de seguridad. La base dañada se conservó en cuarentena. Pueden faltar cambios recientes.";
                (initialize(path)?, Some(notice.into()))
            }
            Err(e) => return Err(e),
        };
        Ok(Self {
            conn: Mutex::new(conn),
            path: path.to_owned(),
            recovery,
        })
    }

    pub(crate) fn connection(&self) -> Result<MutexGuard<'_, Connection>, AppError> {
        self.conn.lock().map_err(|_| AppError::Lock)
    }

    pub fn recovery(&self) -> Option<String> {
        self.recovery.clone()
    }
    pub fn load(&self) -> Result<Preferences, AppError> {
        settings::load(&*self.connection()?)
    }
    pub fn save(&self, prefs: Preferences) -> Result<Preferences, AppError> {
        settings::save(&*self.connection()?, &prefs)?;
        Ok(prefs)
    }
    pub fn projects(&self) -> Result<Vec<Project>, AppError> {
        projects::list(&*self.connection()?)
    }
    fn edit_projects(
        &self,
        id: Option<i64>,
        edit: impl FnOnce(&Connection) -> Result<(), AppError>,
    ) -> Result<Vec<Project>, AppError> {
        let mut conn = self.connection()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(id) = id {
            if tx
                .prepare("SELECT 1 FROM active_audits WHERE project_id=?1")?
                .exists([id])?
            {
                return Err(AppError::ActiveAudit);
            }
        }
        edit(&tx)?;
        let projects = projects::list(&tx)?;
        tx.commit()?;
        Ok(projects)
    }
    pub fn add_project(&self, name: String, path: String) -> Result<Vec<Project>, AppError> {
        self.edit_projects(None, |conn| projects::save(conn, None, &name, &path))
    }
    pub fn update_project(
        &self,
        id: i64,
        name: String,
        path: String,
    ) -> Result<Vec<Project>, AppError> {
        self.edit_projects(Some(id), |conn| {
            projects::save(conn, Some(id), &name, &path)
        })
    }
    pub(crate) fn project_path(&self, id: i64) -> Result<String, AppError> {
        projects::registered_path(&*self.connection()?, id)
    }
    pub fn remove_project(&self, id: i64) -> Result<Vec<Project>, AppError> {
        self.edit_projects(Some(id), |conn| projects::remove(conn, id))
    }
    pub fn backup(&self) -> Result<(), AppError> {
        self.backup_to(&snapshots::sibling(&self.path))
    }
    pub fn backup_to(&self, destination: &Path) -> Result<(), AppError> {
        snapshots::publish(&*self.connection()?, &self.path, destination)
    }
}
