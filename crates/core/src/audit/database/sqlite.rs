use super::{check, DbCheck};
use std::{path::Path, sync::atomic::AtomicBool};

fn blocked() -> Vec<DbCheck> {
    vec![check(
        "Seguridad",
        "Aislamiento del laboratorio SQLite",
        None,
        "No se garantizó un temporal privado, local y externo al proyecto.",
        "Usar un temporal local con permisos privados verificables.",
    )]
}

pub(super) fn lab(cancel: &AtomicBool, root: &Path) -> Result<Vec<DbCheck>, &'static str> {
    let start = std::time::Instant::now();
    let checkpoint = || {
        crate::budget::checkpoint(cancel).map_err(|e| {
            if e == "cancelled" {
                "cancelled"
            } else {
                "Presupuesto SQLite agotado"
            }
        })?;
        if start.elapsed() >= std::time::Duration::from_secs(3) {
            return Err("Tiempo SQLite agotado");
        }
        Ok(())
    };
    checkpoint()?;
    #[cfg(not(target_os = "macos"))]
    {
        // En Windows no se ha verificado una DACL privada.
        let _ = root;
        Ok(blocked())
    }
    #[cfg(target_os = "macos")]
    {
        let Some(dir) = private_dir(root) else {
            return Ok(blocked());
        };
        let checks = exercise(&dir, checkpoint)?;
        dir.close()
            .map_err(|_| "No se pudo limpiar el laboratorio SQLite")?;
        checkpoint()?;
        Ok(checks)
    }
}

#[cfg(target_os = "macos")]
fn private_dir(root: &Path) -> Option<tempfile::TempDir> {
    use std::{
        fs,
        os::unix::fs::{MetadataExt, PermissionsExt},
    };

    let temp = std::env::temp_dir().canonicalize().ok()?;
    let project = root.canonicalize().ok()?;
    if temp.starts_with(&project) {
        return None;
    }
    let scope = crate::detection::Scope::open(&temp).ok()?;
    let parent = scope.path().symlink_metadata().ok()?;
    // SAFETY: geteuid no recibe argumentos ni requiere precondiciones.
    let euid = unsafe { libc::geteuid() };
    if !parent.is_dir() || parent.uid() != euid || parent.mode() & 0o022 != 0 {
        return None;
    }
    // Comprobar también identidad para alias en volúmenes sin distinción de mayúsculas.
    let project = project.metadata().ok()?;
    for ancestor in temp.ancestors() {
        let meta = ancestor.metadata().ok()?;
        if (meta.dev(), meta.ino()) == (project.dev(), project.ino()) {
            return None;
        }
    }
    let dir = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(scope.path())
        .ok()?;
    let meta = dir.path().symlink_metadata().ok()?;
    (meta.is_dir() && meta.mode() & 0o7777 == 0o700).then_some(dir)
}

#[cfg(target_os = "macos")]
fn exercise(
    dir: &tempfile::TempDir,
    checkpoint: impl Fn() -> Result<(), &'static str>,
) -> Result<Vec<DbCheck>, &'static str> {
    use rusqlite::{
        backup::{Backup, StepResult},
        Connection, ErrorCode,
    };
    use std::{fs, io::Write, time::Duration};

    const LIMIT: u64 = 64 * 4096;
    const TIMEOUT: Duration = Duration::from_millis(25);
    const COUNT: &str = "SELECT count(*) FROM items WHERE parent=1";
    fn failed<T>(_: T) -> &'static str {
        "No se pudo completar el laboratorio SQLite"
    }
    let copy = |from: &str, to: &str| {
        let source = dir.path().join(from);
        if fs::metadata(&source).map_err(failed)?.len() > LIMIT {
            return Err("Copia SQLite demasiado grande");
        }
        fs::copy(source, dir.path().join(to)).map_err(failed)
    };
    let open = |name: &str| -> rusqlite::Result<Connection> {
        let db = Connection::open(dir.path().join(name))?;
        db.busy_timeout(TIMEOUT)?;
        db.execute_batch(
            "PRAGMA temp_store=MEMORY; PRAGMA max_page_count=64; PRAGMA foreign_keys=ON;",
        )?;
        Ok(db)
    };
    checkpoint()?;
    let fixture = open("fixture").map_err(failed)?;
    fixture
        .execute_batch(
            "CREATE TABLE parents(id INTEGER PRIMARY KEY);
         CREATE TABLE items(parent INTEGER REFERENCES parents(id));
         CREATE INDEX items_parent ON items(parent);
         INSERT INTO parents VALUES(1);",
        )
        .map_err(failed)?;
    drop(fixture);
    copy("fixture", "work")?;
    checkpoint()?;
    let mut work = open("work").map_err(failed)?;
    work.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;")
        .map_err(failed)?;
    let peer = open("work").map_err(failed)?;
    // El lector fija la instantánea anterior e impide volcar la nueva fila.
    peer.execute_batch("BEGIN").map_err(failed)?;
    let before: i64 = peer.query_row(COUNT, [], |r| r.get(0)).map_err(failed)?;
    work.execute("INSERT INTO items VALUES(1)", [])
        .map_err(failed)?;
    checkpoint()?;
    let mut backup = open("backup").map_err(failed)?;
    {
        let task = Backup::new(&work, &mut backup).map_err(failed)?;
        for _ in 0..8 {
            checkpoint()?;
            match task.step(8).map_err(failed)? {
                StepResult::Done => break,
                StepResult::More => continue,
                _ => return Err("Respaldo SQLite bloqueado"),
            }
        }
        if task.progress().remaining != 0 {
            return Err("Respaldo SQLite incompleto");
        }
    }
    drop(backup);
    let (frames, saved): (i64, i64) = work
        .query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |r| {
            Ok((r.get(1)?, r.get(2)?))
        })
        .map_err(failed)?;
    peer.execute_batch("ROLLBACK").map_err(failed)?;
    checkpoint()?;
    copy("backup", "restored")?;
    let restored = open("restored").map_err(failed)?;
    let integrity: String = restored
        .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
        .map_err(failed)?;
    let after: i64 = restored
        .query_row(COUNT, [], |r| r.get(0))
        .map_err(failed)?;
    let plan: String = restored
        .query_row(
            "EXPLAIN QUERY PLAN SELECT parent FROM items WHERE parent=1",
            [],
            |r| r.get(3),
        )
        .map_err(failed)?;
    drop(restored);
    checkpoint()?;
    let fk = work
        .execute("INSERT INTO items VALUES(2)", [])
        .is_err_and(|e| {
            e.sqlite_error()
                .is_some_and(|s| s.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY)
        });
    let tx = work.transaction().map_err(failed)?;
    let removed = tx.execute("DELETE FROM items", []).map_err(failed)?;
    let busy = peer
        .execute("INSERT INTO items VALUES(1)", [])
        .is_err_and(|e| e.sqlite_error_code() == Some(ErrorCode::DatabaseBusy));
    tx.rollback().map_err(failed)?;
    let remaining: i64 = peer.query_row(COUNT, [], |r| r.get(0)).map_err(failed)?;
    checkpoint()?;
    copy("backup", "damaged")?;
    let damaged = dir.path().join("damaged");
    fs::OpenOptions::new()
        .write(true)
        .open(&damaged)
        .map_err(failed)?
        .write_all(b"INVALID")
        .map_err(failed)?;
    let detected = Connection::open_with_flags(damaged, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|db| {
            db.busy_timeout(TIMEOUT)?;
            db.query_row("PRAGMA quick_check(1)", [], |r| r.get::<_, String>(0))
        })
        .is_err_and(|e| {
            matches!(
                e.sqlite_error_code(),
                Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
            )
        });
    Ok(vec![
        check("Recuperación", "Respaldo WAL y restauración", Some(before == 0 && frames > saved && saved >= 0 && after == 1 && integrity == "ok"),
            &format!("WAL: {saved}/{frames} páginas volcadas; filas: {before} → {after}; quick_check correcto: {}.", integrity == "ok"),
            "Usar la API de respaldo y verificar la restauración."),
        check("Integridad", "Rollback", Some(removed == 1 && remaining == 1),
            &format!("Filas eliminadas: {removed}; visibles tras rollback: {remaining}."),
            "Revertir las transacciones fallidas."),
        check("Rendimiento", "Contención de escritura", Some(busy),
            &format!("Segundo escritor con límite de 25 ms; SQLITE_BUSY: {busy}."),
            "Acortar las transacciones de escritura."),
        check("Recuperación", "Detección de corrupción", Some(detected),
            &format!("Cabecera alterada en copia; NOTADB o CORRUPT: {detected}."),
            "Aislar la copia dañada y restaurar un respaldo verificado."),
        check("Integridad", "Clave foránea", Some(fk),
            &format!("Inserción sin padre; SQLITE_CONSTRAINT_FOREIGNKEY: {fk}."),
            "Activar foreign_keys en cada conexión."),
        check("Rendimiento", "Plan de consulta", Some(plan.contains("SEARCH") && plan.contains("items_parent")),
            &format!("EXPLAIN QUERY PLAN: {plan}."),
            "Verificar los índices de las claves relacionadas."),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_lab() {
        let temp = std::env::temp_dir();
        assert_eq!(lab(&AtomicBool::new(true), &temp).err(), Some("cancelled"));
        let cancel = AtomicBool::new(false);
        let blocked = lab(&cancel, &temp).unwrap();
        assert_eq!(blocked.len(), 1);
        assert_eq!(blocked[0].status, crate::audit::CheckStatus::Blocked);
        #[cfg(target_os = "macos")]
        {
            let project = tempfile::tempdir().unwrap();
            let checks = lab(&cancel, project.path()).unwrap();
            assert_eq!(checks.len(), 6);
            assert!(checks
                .iter()
                .all(|c| c.status == crate::audit::CheckStatus::Passed));
            assert_eq!(project.path().read_dir().unwrap().count(), 0);
        }
    }
}
