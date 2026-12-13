use crate::AppError;
use rusqlite::Connection;
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Serialize)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub path: String,
}

fn path_key(path: &str) -> Result<String, AppError> {
    if !Path::new(path).is_absolute()
        || path.chars().any(char::is_control)
        || path.len() > 32768
        || path.split(['/', '\\']).any(|s| matches!(s, "." | ".."))
    {
        return Err(AppError::Path);
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(Path::new(path).components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
            || path[2..].contains(['<', '>', ':', '"', '|', '?', '*'])
            || path.split(['/', '\\']).any(|s| s.ends_with([' ', '.']))
        {
            return Err(AppError::Path);
        }
        Ok(path
            .replace('\\', "/")
            .split('/')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("/")
            .to_lowercase())
    }
    #[cfg(not(windows))]
    {
        if path.starts_with("//") || path.starts_with("/\\") {
            return Err(AppError::Path);
        }
        Ok(Path::new(path)
            .components()
            .collect::<std::path::PathBuf>()
            .to_string_lossy()
            .into_owned())
    }
}

pub(crate) fn list(conn: &Connection) -> Result<Vec<Project>, AppError> {
    let mut stmt = conn.prepare("SELECT id,name,path FROM projects ORDER BY id DESC")?;
    let rows = stmt.query_map([], |row| {
        Ok(Project {
            id: row.get(0)?,
            name: row.get(1)?,
            path: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(crate) fn registered_path(conn: &Connection, id: i64) -> Result<String, AppError> {
    use rusqlite::OptionalExtension;
    let path: String = conn
        .query_row("SELECT path FROM projects WHERE id=?1", [id], |row| {
            row.get(0)
        })
        .optional()?
        .ok_or(AppError::Missing)?;
    path_key(&path)?;
    Ok(path)
}

pub(crate) fn save(
    conn: &Connection,
    id: Option<i64>,
    name: &str,
    path: &str,
) -> Result<(), AppError> {
    if name.chars().any(char::is_control) || path.chars().any(char::is_control) {
        return Err(AppError::Control);
    }
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(AppError::Name);
    }
    let key = path_key(path)?;
    if let Some(id) = id {
        if conn.execute(
            "UPDATE projects SET name=?1,path=?2,path_key=?3 WHERE id=?4",
            rusqlite::params![name, path, key, id],
        ).map_err(|e| match e.sqlite_error_code() {
            Some(rusqlite::ErrorCode::ConstraintViolation) => AppError::Duplicate,
            _ => e.into(),
        })? == 0 {
            return Err(AppError::Missing);
        }
    } else if conn.execute(
        "INSERT INTO projects(name,path,path_key) VALUES(?1,?2,?3) ON CONFLICT(path_key) DO NOTHING",
        [name,path,&key],
    )? == 0 {
        return Err(AppError::Duplicate)
    }
    Ok(())
}

pub(crate) fn remove(conn: &Connection, id: i64) -> Result<(), AppError> {
    if id <= 0 || conn.execute("DELETE FROM projects WHERE id=?1", [id])? == 0 {
        return Err(AppError::Missing);
    }
    Ok(())
}
