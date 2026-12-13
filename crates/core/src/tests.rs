use super::*;
use rusqlite::Connection;
use std::{fs, path::Path};
use tempfile::tempdir;

#[cfg(windows)]
const PROJECT: &str = r"C:\Projects\alpha";
#[cfg(not(windows))]
const PROJECT: &str = "/Projects/alpha";

fn legacy(path: &Path) {
    Connection::open(path)
        .unwrap()
        .execute_batch(
            r#"
        CREATE TABLE preferences(id INTEGER PRIMARY KEY CHECK(id=1), value TEXT NOT NULL);
        INSERT INTO preferences VALUES(1,'{"theme":"dark"}');
        PRAGMA user_version=1;"#,
        )
        .unwrap();
}

#[test]
fn migrate_theme_and_reopen() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("aegislab.sqlite3");
    legacy(&path);
    let store = Store::open(&path).unwrap();
    assert_eq!(
        store.load().unwrap(),
        Preferences {
            theme: Theme::Dark,
            ..Preferences::default()
        }
    );
    let prefs = Preferences {
        theme: Theme::Light,
        language: Language::En,
        storage: Storage::Documents,
        cpu_percent: 100,
        memory_mb: 65536,
        auto_backup: false,
        setup_complete: true,
    };
    store.save(prefs.clone()).unwrap();
    let id = store.add_project(" Alpha ".into(), PROJECT.into()).unwrap()[0].id;
    drop(store);
    let store = Store::open(&path).unwrap();
    assert_eq!(store.load().unwrap(), prefs);
    assert_eq!(store.projects().unwrap()[0].name, "Alpha");
    assert!(store.remove_project(id).unwrap().is_empty());
    assert!(store.remove_project(id).is_err());
    drop(store);
    assert!(Store::open(&path).unwrap().projects().unwrap().is_empty());
}

#[test]
fn migration_rolls_back_data_and_ddl() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("aegislab.sqlite3");
    legacy(&path);
    let db = Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE metrics(id INTEGER)")
        .unwrap();
    assert!(Store::open(&path).is_err());
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        db.query_row("SELECT value FROM preferences", [], |r| r
            .get::<_, String>(0))
            .unwrap(),
        r#"{"theme":"dark"}"#
    );
    assert!(db.prepare("SELECT * FROM projects").is_err());
}

#[test]
fn restore_v2_migrates_only_the_temporary_copy() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("aegislab.sqlite3");
    let backup = snapshots::sibling(&path);
    legacy(&backup);
    let db = Connection::open(&backup).unwrap();
    settings::migrate_v1(&db).unwrap();
    db.execute_batch(database::V2).unwrap();
    projects::save(&db, None, "Alpha", PROJECT).unwrap();
    db.execute_batch(
        "INSERT INTO audits(project_id,status) VALUES(1,'running');
         INSERT INTO metrics(audit_id,name,value) VALUES(1,'legacy',7);",
    )
    .unwrap();
    drop(db);
    let original = fs::read(&backup).unwrap();
    fs::write(&path, b"damaged").unwrap();
    let store = Store::open(&path).unwrap();
    assert!(store.recovery().is_some());
    assert_eq!(fs::read(&backup).unwrap(), original);
    assert_eq!(store.load().unwrap().theme, Theme::Dark);
    assert!(store.list_audits().unwrap().is_empty());
    store
        .update_project(1, "Beta".into(), PROJECT.into())
        .unwrap();
    let db = store.connection().unwrap();
    assert_eq!(database::version(&db).unwrap(), 3);
    assert!(db
        .prepare(
            "SELECT 1 FROM audits JOIN metrics ON audits.id=metrics.audit_id
                  WHERE public_id IS NULL AND status='running' AND value=7"
        )
        .unwrap()
        .exists([])
        .unwrap());
}

#[test]
fn v3_rolls_back_partial_alter_table() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("aegislab.sqlite3");
    legacy(&path);
    let db = Connection::open(&path).unwrap();
    db.execute_batch(database::V2).unwrap();
    db.execute_batch("ALTER TABLE audits ADD COLUMN job_json TEXT")
        .unwrap();
    assert!(Store::open(&path).is_err());
    assert_eq!(database::version(&db).unwrap(), 2);
    assert!(db.prepare("SELECT public_id FROM audits").is_err());
}

#[test]
fn active_audits_protect_only_their_project() {
    let store = Store::open(Path::new(":memory:")).unwrap();
    store.add_project("Alpha".into(), PROJECT.into()).unwrap();
    store
        .add_project("Beta".into(), format!("{PROJECT}/beta"))
        .unwrap();
    let insert = "INSERT INTO audits(project_id,status,public_id,job_json)
                  VALUES(1,'queued','job-1','{}')";
    store.connection().unwrap().execute(insert, []).unwrap();
    assert!(store.connection().unwrap().execute(insert, []).is_err());
    store.remove_project(2).unwrap();
    for state in ["queued", "running", "cancelling"] {
        store
            .connection()
            .unwrap()
            .execute("UPDATE audits SET status=?1", [state])
            .unwrap();
        assert!(matches!(
            store.remove_project(1),
            Err(AppError::ActiveAudit)
        ));
        assert!(matches!(
            store.update_project(1, "Other".into(), PROJECT.into()),
            Err(AppError::ActiveAudit)
        ));
    }
    store
        .connection()
        .unwrap()
        .execute("UPDATE audits SET status='interrupted'", [])
        .unwrap();
    assert!(store.remove_project(1).unwrap().is_empty());
}

#[test]
fn foreign_keys_and_cascade() {
    let db = database::initialize(Path::new(":memory:")).unwrap();
    let insert = "INSERT INTO audits(project_id,status) VALUES(1,'test')";
    assert!(db.execute(insert, []).is_err());
    projects::save(&db, None, "Alpha", PROJECT).unwrap();
    db.execute(insert, []).unwrap();
    projects::remove(&db, 1).unwrap();
    assert!(!db
        .prepare("SELECT * FROM audits")
        .unwrap()
        .exists([])
        .unwrap());
}

#[test]
fn validation_preserves_data() {
    let store = Store::open(Path::new(":memory:")).unwrap();
    for (cpu_percent, memory_mb) in [(9, 256), (101, 256), (10, 255), (10, 65537)] {
        assert!(store
            .save(Preferences {
                cpu_percent,
                memory_mb,
                ..Preferences::default()
            })
            .is_err());
    }
    assert_eq!(store.load().unwrap(), Preferences::default());
    let mut json = serde_json::to_value(Preferences::default()).unwrap();
    json["theme"] = "invalid".into();
    assert!(serde_json::from_value::<Preferences>(json.clone()).is_err());
    json["theme"] = "system".into();
    json["extra"] = true.into();
    assert!(serde_json::from_value::<Preferences>(json).is_err());
    for path in [
        "relative",
        "//server/share",
        r"\\server\share",
        "https://example.org",
        &format!("{PROJECT}/../beta"),
        &format!("{PROJECT}/./beta"),
    ] {
        assert!(store.add_project("Alpha".into(), path.into()).is_err());
    }
    for name in [" ", "bad\nname", &"a".repeat(101)] {
        assert!(store.add_project(name.into(), PROJECT.into()).is_err());
    }
    store.add_project("Alpha".into(), PROJECT.into()).unwrap();
    assert!(matches!(
        store.add_project("Beta".into(), format!("{PROJECT}/")),
        Err(AppError::Duplicate)
    ));
}

#[test]
fn online_backup_replacement_restore_and_quarantine() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("aegislab.sqlite3");
    let export = dir.path().join("manual.sqlite3");
    let store = Store::open(&path).unwrap();
    assert!(store.backup_to(&path).is_err());
    store.backup_to(&export).unwrap();
    store.backup().unwrap();
    let id = store.add_project("Alpha".into(), PROJECT.into()).unwrap()[0].id;
    store.backup().unwrap();
    store.remove_project(id).unwrap();
    drop(store);
    assert!(Store::open(&export).unwrap().projects().unwrap().is_empty());
    fs::write(&path, b"corrupt database").unwrap();
    let restored = Store::open(&path).unwrap();
    assert!(restored.recovery().is_some());
    assert_eq!(restored.projects().unwrap()[0].id, id);
    let quarantine = fs::read_dir(dir.path())
        .unwrap()
        .map(|f| f.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("aegislab.corrupt-")
        })
        .unwrap();
    assert_eq!(fs::read(quarantine).unwrap(), b"corrupt database");
    drop(restored);
    assert_eq!(Store::open(&path).unwrap().recovery(), None);
}

#[test]
fn invalid_backup_never_replaces_corrupt_original() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("aegislab.sqlite3");
    fs::write(&path, b"corrupt database").unwrap();
    for bytes in [b"".as_slice(), b"invalid"] {
        fs::write(snapshots::sibling(&path), bytes).unwrap();
        assert!(matches!(Store::open(&path), Err(AppError::Corrupt)));
        assert_eq!(fs::read(&path).unwrap(), b"corrupt database");
    }
}

#[test]
fn truncated_and_invalid_preferences_recover_from_backup() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("aegislab.sqlite3");
    let store = Store::open(&path).unwrap();
    store.add_project("Alpha".into(), PROJECT.into()).unwrap();
    store.backup().unwrap();
    drop(store);
    fs::write(&path, []).unwrap();
    let restored = Store::open(&path).unwrap();
    assert!(restored.recovery().is_some());
    assert_eq!(restored.projects().unwrap().len(), 1);
    drop(restored);
    Connection::open(&path)
        .unwrap()
        .execute_batch("INSERT INTO preferences VALUES(1,'{')")
        .unwrap();
    let restored = Store::open(&path).unwrap();
    assert!(restored.recovery().is_some());
    assert_eq!(restored.load().unwrap(), Preferences::default());
}

#[cfg(unix)]
#[test]
fn symlinks_are_not_followed() {
    use std::os::unix::fs::symlink;
    let dir = tempdir().unwrap();
    let path = dir.path().join("aegislab.sqlite3");
    let other = dir.path().join("other.sqlite3");
    drop(Store::open(&other).unwrap());
    symlink(&other, &path).unwrap();
    assert!(Store::open(&path).is_err());
    fs::remove_file(&path).unwrap();
    symlink(&other, snapshots::sibling(&path)).unwrap();
    let store = Store::open(&path).unwrap();
    assert!(store.backup().is_err());
    drop(store);
    fs::write(&path, b"damaged").unwrap();
    assert!(Store::open(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"damaged");
}

#[test]
fn future_backup_is_not_replaced_or_restored() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("aegislab.sqlite3");
    let backup = snapshots::sibling(&path);
    let store = Store::open(&path).unwrap();
    store.backup().unwrap();
    Connection::open(&backup)
        .unwrap()
        .execute_batch("PRAGMA user_version=4")
        .unwrap();
    let original = fs::read(&backup).unwrap();
    assert!(matches!(store.backup(), Err(AppError::Schema)));
    drop(store);
    fs::write(&path, []).unwrap();
    assert!(Store::open(&path).is_err());
    assert_eq!(fs::metadata(&path).unwrap().len(), 0);
    assert_eq!(fs::read(&backup).unwrap(), original);
}

#[test]
fn locked_and_future_databases_are_not_replaced() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("aegislab.sqlite3");
    Store::open(&path).unwrap().backup().unwrap();
    let db = Connection::open(&path).unwrap();
    db.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert!(matches!(Store::open(&path), Err(AppError::Lock)));
    db.execute_batch("ROLLBACK; PRAGMA user_version=4").unwrap();
    assert!(matches!(Store::open(&path), Err(AppError::Schema)));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}
