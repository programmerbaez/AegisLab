//! Inventario estático. Solo una actualización explícita construye el cliente HTTP.
mod advisory;
mod feed;
mod inventory;
mod javascript;
mod manifests;
mod transport;

use crate::{
    budget::checkpoint,
    detection::{scan_dependencies, Scope},
};
use inventory::Inventory;
pub(crate) use inventory::{supports, Workspace};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{path::Path, sync::atomic::AtomicBool, time::SystemTime};

#[derive(Default, Debug, Clone, Serialize, Deserialize, PartialEq)]
struct Advisory {
    id: String,
    affected: String,
    reference: String,
    fixed: Option<String>,
    severity: Option<String>,
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Component {
    ecosystem: String,
    name: String,
    version: Option<String>,
    requirement: Option<String>,
    direct: bool,
    license: Option<String>,
    latest: Option<String>,
    outdated: bool,
    checked: bool,
    updated_at: Option<String>,
    advisories: Vec<Advisory>,
}

#[derive(Default, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    packages: Vec<Component>,
    partial: bool,
    updated_at: Option<String>,
    files: usize,
    errors: usize,
}

impl Report {
    pub fn sbom(&self) -> Result<String, String> {
        let components: Vec<_> = self.packages.iter().enumerate().map(|(i, row)| {
            let mut entry = json!({
                "type":"library", "bom-ref":format!("component-{i}"), "name":row.name,
                "properties":[
                    {"name":"aegislab:ecosystem","value":row.ecosystem},
                    {"name":"aegislab:relation","value":if row.direct {"direct"} else {"transitive"}}
                ]
            });
            if let Some(version) = &row.version {
                entry["version"] = json!(version);
            }
            if let Some(license) = &row.license {
                entry["licenses"] = json!([{"license":{"name":license}}]);
            }
            entry
        }).collect();
        serde_json::to_string_pretty(&json!({
            "bomFormat":"CycloneDX", "specVersion":"1.5", "version":1, "components":components
        }))
        .map_err(|_| "No se pudo generar el SBOM".into())
    }
}

fn cache(path: &Path, online: bool) -> rusqlite::Result<Connection> {
    let flags = if online {
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
    if online {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS metadata(
            key BLOB PRIMARY KEY, data TEXT NOT NULL
        ) WITHOUT ROWID;",
        )?;
    }
    Ok(db)
}

fn timestamp() -> String {
    let now: chrono::DateTime<chrono::Utc> = SystemTime::now().into();
    now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub(crate) fn analyze(
    root: &Scope,
    exclusions: &[String],
    path: Option<&Path>,
    online: bool,
    cancel: &AtomicBool,
) -> Result<Report, String> {
    let mut report = scan_dependencies(root, exclusions, cancel)?;
    checkpoint(cancel)?;
    let db = path
        .filter(|p| online || p.exists())
        .and_then(|p| cache(p, online).ok());
    if db.is_none() && (online || path.is_some_and(Path::exists)) {
        report.errors += 1;
    }
    let mut feed = online.then(feed::Feed::new);
    enrich(&mut report, db.as_ref(), cancel, |row| {
        feed.as_mut().map(|f| f.refresh(row, cancel))
    })?;
    Ok(report)
}

fn enrich(
    report: &mut Report,
    db: Option<&Connection>,
    cancel: &AtomicBool,
    mut refresh: impl FnMut(&mut Component) -> Option<bool>,
) -> Result<(), String> {
    use ring::digest::{digest, SHA256};
    let mut pending = Vec::new();
    for (i, row) in report.packages.iter_mut().enumerate() {
        checkpoint(cancel)?;
        let Some(version) = &row.version else {
            report.partial = true;
            continue;
        };
        let key = digest(
            &SHA256,
            format!("{}\0{}\0{}", row.ecosystem, row.name, version).as_bytes(),
        );
        let license = row.license.take();
        if let Some(db) = db {
            let data = db
                .query_row(
                    "SELECT data FROM metadata WHERE key=? AND length(data)<=1048576",
                    [key.as_ref()],
                    |r| r.get::<_, String>(0),
                )
                .optional();
            match data {
                Ok(Some(raw)) => match serde_json::from_str::<Component>(&raw) {
                    Ok(saved) => {
                        row.advisories = saved.advisories;
                        row.latest = saved.latest;
                        row.license = saved.license;
                        row.updated_at = saved.updated_at;
                        row.checked = saved.checked;
                    }
                    Err(_) => report.errors += 1,
                },
                Err(_) => report.errors += 1,
                Ok(None) => {}
            }
        }
        pending.push((i, key, license));
    }
    // Un presupuesto de solicitudes agotado no debe dejar siempre la misma cola sin consultar.
    pending.sort_by(|a, b| {
        report.packages[a.0]
            .updated_at
            .cmp(&report.packages[b.0].updated_at)
    });
    for (i, key, license) in pending {
        checkpoint(cancel)?;
        let row = &mut report.packages[i];
        let prior_hits = row.advisories.len();
        if let Some(complete) = refresh(row) {
            checkpoint(cancel)?;
            report.errors += usize::from(!complete);
            // Conservar coincidencias verificadas aunque no se hayan podido
            // evaluar todos los rangos. Un fallo de red no renueva la fecha.
            if complete || row.advisories.len() > prior_hits {
                row.checked = complete;
                row.updated_at = Some(timestamp());
                if let Some(db) = db {
                    // No persistir nombres, requisitos ni licencias procedentes del proyecto.
                    let saved = Component {
                        checked: row.checked,
                        updated_at: row.updated_at.clone(),
                        latest: row.latest.clone(),
                        license: row.license.clone(),
                        advisories: row.advisories.clone(),
                        ..Default::default()
                    };
                    let data =
                        serde_json::to_string(&saved).map_err(|_| "Error de serialización")?;
                    if data.len() > 1048576
                        || db
                            .execute(
                                "INSERT OR REPLACE INTO metadata VALUES (?,?)",
                                rusqlite::params![key.as_ref(), data],
                            )
                            .is_err()
                    {
                        report.errors += 1;
                    }
                }
            }
        }
        row.license = license.or(row.license.take());
        row.outdated = row.latest.as_deref().is_some_and(|latest| {
            advisory::newer(
                &row.ecosystem,
                row.version.as_deref().unwrap_or_default(),
                latest,
            )
        });
        report.partial |= !row.checked;
        if row.updated_at > report.updated_at {
            report.updated_at.clone_from(&row.updated_at);
        }
    }
    report.partial |= report.errors != 0;
    checkpoint(cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_matches_are_version_specific_and_survive_failed_refresh() {
        let dir = tempfile::tempdir().unwrap();
        // En macOS /var es un enlace; SQLite abre la caché con NOFOLLOW.
        let path = dir.path().canonicalize().unwrap().join("cache.sqlite3");
        let cancel = AtomicBool::new(false);
        let inventory = || {
            let mut workspace = Workspace::default();
            workspace.file(
                "",
                "package.json",
                r#"{"dependencies":{"lodash":"^4.17.0"}}"#,
            );
            workspace.file(
                "",
                "package-lock.json",
                r#"{"lockfileVersion":3,"packages":{
                "node_modules/lodash":{"version":"4.17.20","license":"MIT"},
                "node_modules/other/node_modules/lodash":{"version":"4.17.21"}
            }}"#,
            );
            workspace.finish(false)
        };
        let records = [json!({"id":"GHSA-35jh-r3h4-6jhm","affected":[{
            "package":{"name":"lodash","ecosystem":"npm"},
            "ranges":[{"type":"SEMVER","events":[{"introduced":"0"},{"fixed":"4.17.21"}]}]
        }]})];
        let mut first = inventory();
        assert_eq!(first.packages.len(), 2);
        enrich(
            &mut first,
            Some(&cache(&path, true).unwrap()),
            &cancel,
            |row| {
                let (hits, partial) = advisory::evaluate(
                    &row.ecosystem,
                    &row.name,
                    row.version.as_deref().unwrap(),
                    &records,
                );
                row.advisories = hits;
                row.latest = Some("4.17.21".into());
                Some(!partial)
            },
        )
        .unwrap();
        assert!(first.updated_at.is_some());
        let db = cache(&path, false).unwrap();
        for result in [None, Some(false)] {
            let mut report = inventory();
            enrich(&mut report, Some(&db), &cancel, |_| result).unwrap();
            assert_eq!(report.updated_at, first.updated_at);
            assert_eq!(report.partial, result.is_some());
            for row in report.packages {
                assert!(row.checked);
                let old = row.version.as_deref() == Some("4.17.20");
                assert_eq!(row.outdated, old);
                assert_eq!(row.advisories.len(), usize::from(old));
                if old {
                    assert_eq!(row.advisories[0].fixed.as_deref(), Some("4.17.21"));
                    assert_eq!(row.license.as_deref(), Some("MIT"));
                }
            }
        }
        drop(db);
        let db = cache(&path, true).unwrap();
        let mut revised = inventory();
        enrich(&mut revised, Some(&db), &cancel, |row| {
            row.advisories.clear();
            Some(true)
        })
        .unwrap();
        assert!(revised
            .packages
            .iter()
            .any(|row| row.outdated && row.advisories.is_empty()));
        let mut partial = inventory();
        enrich(&mut partial, Some(&db), &cancel, |row| {
            row.advisories = advisory::evaluate(
                &row.ecosystem,
                &row.name,
                row.version.as_deref().unwrap(),
                &records,
            )
            .0;
            Some(false)
        })
        .unwrap();
        let mut offline = inventory();
        enrich(&mut offline, Some(&db), &cancel, |_| None).unwrap();
        assert!(offline.partial);
        assert!(offline
            .packages
            .iter()
            .any(|row| !row.checked && row.advisories.len() == 1));
    }
}
