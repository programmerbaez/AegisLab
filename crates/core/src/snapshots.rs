use crate::{database, AppError};
use rusqlite::{Connection, DatabaseName, OpenFlags};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::{Builder, NamedTempFile, TempPath};

pub(crate) fn sibling(path: &Path) -> PathBuf {
    path.with_file_name("aegislab.backup.sqlite3")
}

pub(crate) fn file_size(path: &Path) -> Result<Option<u64>, AppError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(Some(meta.len())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err(AppError::Database),
    }
}

// macOS puede entregar temporales bajo /var, alias de /private/var.
// Resolver solo el directorio y dejar que SQLITE_OPEN_NOFOLLOW proteja el archivo.
pub(crate) fn sqlite_path(path: &Path) -> Result<PathBuf, AppError> {
    #[cfg(unix)]
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        return Ok(parent
            .canonicalize()
            .map_err(|_| AppError::Database)?
            .join(path.file_name().ok_or(AppError::Database)?));
    }
    Ok(path.to_owned())
}

// No sustituir una base que pueda depender de un diario o WAL externo.
fn standalone(path: &Path) -> Result<(), AppError> {
    for suffix in ["-journal", "-wal", "-shm"] {
        let mut sidecar = path.as_os_str().to_owned();
        sidecar.push(suffix);
        if file_size(Path::new(&sidecar))?.is_some() {
            return Err(AppError::Backup);
        }
    }
    Ok(())
}

fn snapshot(conn: &Connection, destination: &Path) -> Result<TempPath, AppError> {
    standalone(destination)?;
    let parent = destination.parent().ok_or(AppError::Backup)?;
    let temp = NamedTempFile::new_in(parent)?.into_temp_path();
    conn.backup(DatabaseName::Main, &temp, None)?;
    // Validar y, para copias antiguas, migrar solo la copia temporal.
    drop(database::initialize(&temp)?);
    standalone(&temp)?;
    fs::OpenOptions::new().write(true).open(&temp)?.sync_all()?;
    Ok(temp)
}

fn read_only(path: &Path) -> Result<Connection, AppError> {
    standalone(path)?;
    Ok(Connection::open_with_flags(
        sqlite_path(path)?,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?)
}

pub(crate) fn publish(
    conn: &Connection,
    source: &Path,
    destination: &Path,
) -> Result<(), AppError> {
    if file_size(source)?.unwrap_or_default() == 0 {
        return Err(AppError::Backup);
    }
    if let Some(size) = file_size(destination)? {
        if fs::canonicalize(source)? == fs::canonicalize(destination)? {
            return Err(AppError::Backup);
        }
        if size > 0 {
            database::version(&read_only(destination)?)?;
        }
    }
    let temp = snapshot(conn, destination)?;
    temp.persist(destination).map_err(|_| AppError::Backup)
}

pub(crate) fn restore(path: &Path) -> Result<(), AppError> {
    let backup = sibling(path);
    file_size(&backup)?;
    let conn = read_only(&backup)?;
    if database::check(&conn)? == 0 {
        return Err(AppError::Schema);
    }
    let temp = snapshot(&conn, path)?;
    drop(conn);
    file_size(path)?;
    // Conservar el original antes del reemplazo atómico, sin intervalo sin base.
    let mut quarantine = Builder::new()
        .prefix("aegislab.corrupt-")
        .suffix(".sqlite3")
        .tempfile_in(path.parent().ok_or(AppError::Backup)?)?;
    std::io::copy(&mut fs::File::open(path)?, quarantine.as_file_mut())?;
    quarantine.as_file().sync_all()?;
    quarantine.keep().map_err(|_| AppError::Backup)?;
    temp.persist(path).map_err(|_| AppError::Backup)
}
