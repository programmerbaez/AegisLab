use super::{child_dir, open_component, valid_name, ROOT_ERROR};
#[cfg(unix)]
use super::{regular, Stamp, MAX_DEPTH, MAX_FILE};
use cap_fs_ext::MetadataExt;
#[cfg(unix)]
use cap_fs_ext::{FollowSymlinks, OpenOptionsExt, OpenOptionsFollowExt};
#[cfg(unix)]
use cap_std::fs::{DirBuilder, DirBuilderExt, OpenOptions};
use cap_std::{ambient_authority, fs::Dir};
#[cfg(unix)]
use std::io::{self, Read, Seek};
use std::{
    fs::File,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub(crate) struct Scope {
    pub(super) dir: Dir,
    path: PathBuf,
    id: (u64, u64),
}

fn identity(dir: &Dir) -> Option<(u64, u64)> {
    let m = dir.dir_metadata().ok()?;
    Some((MetadataExt::dev(&m), MetadataExt::ino(&m)))
}

#[cfg(target_os = "macos")]
fn local(dir: &Dir) -> bool {
    use std::{mem::MaybeUninit, os::fd::AsRawFd};
    let mut info = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: the descriptor is borrowed and fstatfs initializes info on success.
    unsafe {
        libc::fstatfs(dir.as_raw_fd(), info.as_mut_ptr()) == 0
            && info.assume_init().f_flags & libc::MNT_LOCAL as u32 != 0
    }
}

#[cfg(windows)]
fn local(dir: &Dir) -> bool {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFinalPathNameByHandleW(
            handle: *mut std::ffi::c_void,
            path: *mut u16,
            len: u32,
            flags: u32,
        ) -> u32;
    }
    // VOLUME_NAME_GUID is unavailable on network shares.
    let mut path = [0u16; 32768];
    // SAFETY: the borrowed handle and output buffer remain valid throughout the call.
    let len = unsafe {
        GetFinalPathNameByHandleW(dir.as_raw_handle(), path.as_mut_ptr(), path.len() as u32, 1)
    };
    len > 0
        && (len as usize) < path.len()
        && path.starts_with(&r"\\?\Volume{".encode_utf16().collect::<Vec<_>>())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn local(_: &Dir) -> bool {
    false
}

#[cfg(windows)]
fn local_drive(anchor: &str) -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let root: Vec<_> = anchor.encode_utf16().chain([0]).collect();
    // SAFETY: root is a NUL-terminated drive root. Reject mapped drives before opening.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6)
}

impl Scope {
    pub(crate) fn normalized(path: &Path) -> Option<String> {
        let raw = path.to_str()?;
        if raw.len() > 32768 || !path.is_absolute() {
            return None;
        }
        #[cfg(windows)]
        let raw = {
            use std::path::{Component, Prefix};
            match path.components().next()? {
                Component::Prefix(p)
                    if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) => {}
                _ => return None,
            }
            raw.strip_prefix(r"\\?\").unwrap_or(raw).replace('/', "\\")
        };
        #[cfg(windows)]
        let raw = raw.as_str();
        let raw = raw.strip_suffix(std::path::MAIN_SEPARATOR).unwrap_or(raw);
        let (_, names) = raw.split_once(std::path::MAIN_SEPARATOR)?;
        names
            .split(std::path::MAIN_SEPARATOR)
            .all(valid_name)
            .then(|| raw.to_owned())
    }

    pub(crate) fn open(path: &Path) -> Result<Self, String> {
        Self::resolve(path, None).ok_or_else(|| ROOT_ERROR.into())
    }

    fn resolve(path: &Path, forbidden: Option<(u64, u64)>) -> Option<Self> {
        let normalized = Self::normalized(path)?;
        let (drive, names) = normalized.split_once(std::path::MAIN_SEPARATOR)?;
        let anchor = format!("{drive}{}", std::path::MAIN_SEPARATOR);
        #[cfg(windows)]
        if !local_drive(&anchor) {
            return None;
        }
        // Ambient authority only for the volume anchor. Never reopen a project by path.
        let mut dir = Dir::open_ambient_dir(anchor, ambient_authority()).ok()?;
        if !local(&dir) {
            return None;
        }
        let mut parts = names.split(std::path::MAIN_SEPARATOR).peekable();
        while let Some(name) = parts.next() {
            dir = if parts.peek().is_none() {
                child_dir(&dir, name)?
            } else {
                open_component(&dir, name)?
            };
            if !local(&dir) || Some(identity(&dir)?) == forbidden {
                return None;
            }
        }
        Some(Self {
            id: identity(&dir)?,
            dir,
            path: path.to_owned(),
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn same_root(&self, other: &Self) -> bool {
        self.id == other.id
    }

    pub(in crate::detection) fn identity(&self) -> (u64, u64) {
        self.id
    }

    // Reserved for isolated tests; never expose to IPC or the read-only scanner.
    #[allow(dead_code)]
    pub(crate) fn test_copy(&self, relative: &Path) -> Result<TestCopy, String> {
        // Windows inherits the parent's ACL; refuse until a private DACL is guaranteed.
        #[cfg(windows)]
        {
            let _ = relative;
            Err("No se puede garantizar un directorio temporal privado.".into())
        }
        #[cfg(unix)]
        self.copy_file(relative, &std::env::temp_dir())
            .ok_or_else(|| "No se pudo aislar la copia de prueba.".into())
    }

    #[cfg(unix)]
    fn copy_file(&self, relative: &Path, temp: &Path) -> Option<TestCopy> {
        let raw = relative.to_str()?;
        if raw.len() > 32768 || relative.is_absolute() {
            return None;
        }
        // Split raw input before Path::components can normalize away interior ".".
        let mut parts = raw.split(std::path::is_separator);
        let name = parts.next_back().filter(|s| valid_name(s))?;
        let mut dir = self.dir.try_clone().ok()?;
        for (depth, part) in parts.enumerate() {
            if depth >= MAX_DEPTH {
                return None;
            }
            dir = child_dir(&dir, part)?;
        }
        let (mut source, stamp) = regular(&dir, name, &dir.symlink_metadata(name).ok()?)?;
        if stamp.size > MAX_FILE {
            return None;
        }
        // macOS presents its private temporary directory through the system /var alias.
        #[cfg(target_os = "macos")]
        let temp = &temp
            .strip_prefix("/var")
            .map(|tail| Path::new("/private/var").join(tail))
            .unwrap_or_else(|_| temp.to_owned());
        let parent = Self::resolve(temp, Some(self.id))?.dir;
        let mut copy = TestCopy::new(parent).ok()?;
        let count = io::copy(&mut source.by_ref().take(stamp.size), &mut copy.file).ok()?;
        if count != stamp.size || Stamp::from_file(&source)? != stamp {
            return None;
        }
        copy.file.rewind().ok()?;
        Some(copy)
    }
}

pub(crate) struct TestCopy {
    file: File,
    #[cfg(unix)]
    _scratch: Scratch,
}

#[cfg(unix)]
struct Scratch {
    parent: Dir,
    name: String,
}

#[cfg(unix)]
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = self.parent.remove_dir(&self.name);
    }
}

#[cfg(unix)]
impl TestCopy {
    fn new(parent: Dir) -> io::Result<Self> {
        let name = uuid::Uuid::new_v4().to_string();
        let mut builder = DirBuilder::new();
        builder.mode(0o700);
        parent.create_dir_with(&name, &builder)?;
        let scratch = Scratch { parent, name };
        let dir =
            child_dir(&scratch.parent, &scratch.name).ok_or(io::ErrorKind::PermissionDenied)?;
        let mut options = OpenOptions::new();
        options
            .read(true)
            .write(true)
            .create_new(true)
            .follow(FollowSymlinks::No);
        options.mode(0o600);
        let file = dir.open_with("copy", &options)?.into_std();
        dir.remove_file("copy")?;
        Ok(Self {
            file,
            _scratch: scratch,
        })
    }
}

impl std::ops::Deref for TestCopy {
    type Target = File;
    fn deref(&self) -> &File {
        &self.file
    }
}

impl std::ops::DerefMut for TestCopy {
    fn deref_mut(&mut self) -> &mut File {
        &mut self.file
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, io::Write};

    #[test]
    fn private_copy_is_bounded_to_external_scratch_and_removed_on_drop() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let root = base.join("project");
        fs::create_dir_all(root.join("src")).unwrap();
        let name = Path::new("src/input");
        fs::write(root.join(name), "original").unwrap();
        let scope = Scope::open(&root).unwrap();
        assert!(scope.copy_file(name, &root.join("src")).is_none());
        let mut copy = scope.copy_file(name, &base).unwrap();
        let scratch = base.join(&copy._scratch.name);
        assert!(scratch.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&scratch).unwrap().permissions().mode() & 0o077,
                0
            );
        }
        let mut text = String::new();
        copy.read_to_string(&mut text).unwrap();
        assert_eq!(text, "original");
        copy.write_all(b"changed").unwrap();
        drop(copy);
        assert_eq!(fs::read_to_string(root.join(name)).unwrap(), "original");
        assert!(!scratch.exists());
    }
}
