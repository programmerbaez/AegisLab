use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};
use tempfile::TempDir;
use tracing_subscriber::fmt::MakeWriter;

const LOG_LIMIT: usize = 1024 * 1024;
const ARCHIVES: usize = 3;

pub struct Files {
    cache: PathBuf,
    logs: PathBuf,
    session: Mutex<Option<TempDir>>,
}

impl Files {
    pub fn new(cache_root: &Path, log_root: &Path, temp_root: &Path) -> io::Result<Self> {
        let cache = private_dir(cache_root, "aegislab-cache")?;
        let logs = private_dir(log_root, "aegislab-logs")?;
        let mut builder = tempfile::Builder::new();
        builder.prefix("aegislab-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let session = builder.tempdir_in(temp_root)?;
        Ok(Self {
            cache,
            logs,
            session: Mutex::new(Some(session)),
        })
    }

    pub fn dependency_cache(&self) -> io::Result<PathBuf> {
        check_dir(self.cache.parent().unwrap())?;
        check_dir(&self.cache)?;
        Ok(self.cache.join("sca-v1.sqlite3"))
    }

    pub fn clear_cache(&self) -> io::Result<()> {
        check_dir(self.cache.parent().unwrap())?;
        check_dir(&self.cache)?;
        for entry in fs::read_dir(&self.cache)? {
            let entry = entry?;
            let path = entry.path();
            let metadata = path.symlink_metadata()?;
            if metadata.is_dir() && !is_link(&metadata) {
                fs::remove_dir_all(path)?;
            } else {
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if metadata.file_attributes() & 0x10 != 0 {
                        fs::remove_dir(path)?;
                        continue;
                    }
                }
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    pub fn cleanup(&self) -> io::Result<()> {
        let mut session = self.session.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(dir) = session.take() {
            dir.close()?;
        }
        Ok(())
    }

    // El suscriptor debe limitar los eventos a mensajes sin datos privados.
    pub fn log_writer(&self) -> impl for<'a> MakeWriter<'a> + Send + Sync + 'static {
        Mutex::new(RotatingLog {
            dir: self.logs.clone(),
            file: None,
            size: 0,
        })
    }
}

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT incluye las uniones de directorios.
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    metadata.is_symlink()
}

fn check_dir(path: &Path) -> io::Result<()> {
    let metadata = path.symlink_metadata()?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

fn dir_builder() -> fs::DirBuilder {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true);
    builder
}

fn private_dir(root: &Path, name: &str) -> io::Result<PathBuf> {
    dir_builder().create(root)?;
    check_dir(root)?;
    let dir = root.join(name);
    ensure_private_dir(&dir)?;
    Ok(dir)
}

pub(super) fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    dir_builder().create(dir)?;
    check_dir(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

struct RotatingLog {
    dir: PathBuf,
    file: Option<File>,
    size: usize,
}

impl RotatingLog {
    fn exists(path: &Path) -> io::Result<bool> {
        match path.symlink_metadata() {
            Ok(m) if m.is_file() && !is_link(&m) => Ok(true),
            Ok(_) => Err(io::ErrorKind::InvalidInput.into()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn rotate(&mut self) -> io::Result<()> {
        self.file = None;
        check_dir(self.dir.parent().unwrap())?;
        check_dir(&self.dir)?;
        let active = self.dir.join("aegislab.log");
        // No reabrir archivos de otra sesión: podrían ser enlaces duros.
        if Self::exists(&active)? {
            for n in (0..ARCHIVES).rev() {
                let source = if n == 0 {
                    active.clone()
                } else {
                    self.dir.join(format!("aegislab.log.{n}"))
                };
                if Self::exists(&source)? {
                    fs::rename(source, self.dir.join(format!("aegislab.log.{}", n + 1)))?;
                }
            }
        }
        let mut options = File::options();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        self.file = Some(options.write(true).create_new(true).open(active)?);
        self.size = 0;
        Ok(())
    }
}

impl Write for RotatingLog {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        if self.file.is_none() || (self.size > 0 && bytes.len() > LOG_LIMIT - self.size) {
            self.rotate()?;
        }
        let n = self
            .file
            .as_mut()
            .unwrap()
            .write(&bytes[..bytes.len().min(LOG_LIMIT)])?;
        self.size += n;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(file) = &mut self.file {
            file.flush()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(root: &Path) -> io::Result<Files> {
        Files::new(&root.join("cache"), &root.join("logs"), root)
    }

    #[test]
    fn cleanup_is_scoped_and_idempotent() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let first = files(root.path())?;
        let second = files(root.path())?;
        let session = |f: &Files| {
            f.session
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .path()
                .to_owned()
        };
        let a = session(&first);
        let b = session(&second);
        fs::write(a.join("tmp"), b"")?;
        let sibling = root.path().join("cache/other");
        fs::write(&sibling, b"keep")?;
        fs::create_dir(first.cache.join("nested"))?;
        fs::write(first.cache.join("nested/item"), b"")?;
        first.clear_cache()?;
        assert_eq!(fs::read_dir(&first.cache)?.count(), 0);
        assert_eq!(fs::read(sibling)?, b"keep");
        first.cleanup()?;
        first.cleanup()?;
        assert!(!a.exists() && b.exists());
        drop(second);
        assert!(!b.exists());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn links_cannot_redirect_cache_or_logs() -> io::Result<()> {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir()?;
        let f = files(root.path())?;
        let outside = tempfile::tempdir()?;
        let keep = outside.path().join("keep");
        fs::write(&keep, b"keep")?;
        symlink(outside.path(), f.cache.join("link"))?;
        f.clear_cache()?;
        fs::remove_dir(&f.cache)?;
        symlink(outside.path(), &f.cache)?;
        assert!(f.clear_cache().is_err());
        assert!(files(root.path()).is_err());
        symlink(&keep, f.logs.join("aegislab.log"))?;
        assert!(f.log_writer().make_writer().write_all(b"event").is_err());
        assert_eq!(fs::read(keep)?, b"keep");
        Ok(())
    }

    #[test]
    fn rotation_bounds_size_and_retention() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let f = files(root.path())?;
        let writer = f.log_writer();
        for i in 0..ARCHIVES + 2 {
            writer.make_writer().write_all(&vec![i as u8; LOG_LIMIT])?;
        }
        assert_eq!(fs::read_dir(&f.logs)?.count(), ARCHIVES + 1);
        assert_eq!(
            fs::read(f.logs.join("aegislab.log"))?,
            vec![(ARCHIVES + 1) as u8; LOG_LIMIT]
        );
        assert_eq!(
            fs::read(f.logs.join(format!("aegislab.log.{ARCHIVES}")))?,
            vec![1; LOG_LIMIT]
        );
        Ok(())
    }
}
