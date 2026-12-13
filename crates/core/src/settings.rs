use crate::AppError;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Es,
    En,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Storage {
    Local,
    Documents,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Preferences {
    pub theme: Theme,
    pub language: Language,
    pub storage: Storage,
    pub cpu_percent: u8,
    pub memory_mb: u32,
    pub auto_backup: bool,
    pub setup_complete: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            language: Language::Es,
            storage: Storage::Local,
            cpu_percent: 50,
            memory_mb: 2048,
            auto_backup: true,
            setup_complete: false,
        }
    }
}

impl Preferences {
    pub fn validate(&self) -> Result<(), AppError> {
        if !(10..=100).contains(&self.cpu_percent) || !(256..=65536).contains(&self.memory_mb) {
            return Err(AppError::Resources);
        }
        Ok(())
    }
}

fn raw(conn: &Connection) -> Result<Option<String>, AppError> {
    Ok(conn
        .query_row("SELECT value FROM preferences WHERE id = 1", [], |r| {
            r.get(0)
        })
        .optional()?)
}

pub(crate) fn migrate_v1(conn: &Connection) -> Result<(), AppError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Legacy {
        theme: Theme,
    }
    if let Some(raw) = raw(conn)? {
        let legacy: Legacy = serde_json::from_str(&raw)?;
        save(
            conn,
            &Preferences {
                theme: legacy.theme,
                ..Preferences::default()
            },
        )?;
    }
    Ok(())
}

pub(crate) fn load(conn: &Connection) -> Result<Preferences, AppError> {
    let prefs: Preferences = raw(conn)?
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?
        .unwrap_or_default();
    prefs.validate()?;
    Ok(prefs)
}

pub(crate) fn save(conn: &Connection, prefs: &Preferences) -> Result<(), AppError> {
    prefs.validate()?;
    conn.execute("INSERT INTO preferences(id,value) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET value=excluded.value", [serde_json::to_string(prefs)?])?;
    Ok(())
}
