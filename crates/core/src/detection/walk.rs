mod exposure;
mod git;
mod scope;
use super::rules::{classify, needs_content, Facts};
use crate::quality::{self, Finding};
use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt, OsMetadataExt};
use cap_std::{
    fs::{Dir, File, Metadata, OpenOptions},
    time::SystemTime,
};
pub(crate) use exposure::scan_secrets;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
pub(crate) use scope::Scope;
use std::{
    collections::HashMap,
    io::{self, Read},
    sync::atomic::{AtomicBool, Ordering},
    sync::{Arc, Mutex},
};

const MAX_DEPTH: usize = 32;
const MAX_ENTRIES: usize = 50_000;
const MAX_FOLDERS: usize = 5_000;
const MAX_FILE: u64 = 512 * 1024;
const MAX_TOTAL: u64 = 32 * 1024 * 1024;
const MAX_FINDINGS: usize = 100;
const ROOT_ERROR: &str = "No se puede abrir el directorio autorizado de forma segura.";
const FILTER_ERROR: &str = "Patrones de exclusión no válidos.";

#[derive(Default)]
pub(super) struct Scan {
    pub files: HashMap<String, Cached>,
    pub folders: Vec<String>,
    pub skipped: usize,
    pub limited: bool,
    pub reused: usize,
    pub git: bool,
    pub branch: Option<String>,
    pub commit: Option<String>,
}

#[derive(Clone)]
pub(super) struct Cached {
    pub size: u64,
    pub facts: Facts,
    stamp: Option<Stamp>,
}

#[derive(Clone, PartialEq)]
struct Stamp {
    size: u64,
    modified: SystemTime,
    device: u64,
    inode: u64,
    #[cfg(unix)]
    changed: (i64, i64),
}

impl Stamp {
    // On Windows the link count and identity require handle-based metadata.
    fn from_file(file: &File) -> Option<Self> {
        let m = file.metadata().ok()?;
        if !m.is_file() || linked(&m) || MetadataExt::nlink(&m) != 1 {
            return None;
        }
        Some(Self {
            size: m.len(),
            modified: m.modified().ok()?,
            device: MetadataExt::dev(&m),
            inode: MetadataExt::ino(&m),
            #[cfg(unix)]
            changed: (m.ctime(), m.ctime_nsec()),
        })
    }
}

fn linked(m: &Metadata) -> bool {
    #[cfg(windows)]
    if m.file_attributes() & 0x400 != 0 {
        return true; // FILE_ATTRIBUTE_REPARSE_POINT, including junctions.
    }
    m.file_type().is_symlink()
}

fn valid_name(name: &str) -> bool {
    #[cfg(windows)]
    {
        let stem = name
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        if name.ends_with(['.', ' '])
            || name.contains([':', '*', '?', '<', '>', '"', '|'])
            || matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            )
            || ["COM", "LPT"].iter().any(|prefix| {
                stem.strip_prefix(prefix).is_some_and(|s| {
                    matches!(
                        s,
                        "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
            })
        {
            return false;
        }
    }
    !matches!(name, "" | "." | "..")
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
}

fn open_component(parent: &Dir, name: &str) -> Option<Dir> {
    if !valid_name(name) {
        return None;
    }
    let m = parent.symlink_metadata(name).ok()?;
    if linked(&m) || !m.is_dir() {
        return None;
    }
    let child = parent.open_dir_nofollow(name).ok()?;
    let opened = child.dir_metadata().ok()?;
    #[cfg(unix)]
    if MetadataExt::dev(&opened) != MetadataExt::dev(&m)
        || MetadataExt::ino(&opened) != MetadataExt::ino(&m)
    {
        return None;
    }
    (!linked(&opened) && opened.is_dir()).then_some(child)
}

fn child_dir(parent: &Dir, name: &str) -> Option<Dir> {
    let child = open_component(parent, name)?;
    if MetadataExt::dev(&parent.dir_metadata().ok()?)
        != MetadataExt::dev(&child.dir_metadata().ok()?)
    {
        return None;
    }
    Some(child)
}

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("cancelled".into())
    } else {
        crate::budget::checkpoint(cancel)
    }
}

fn regular(dir: &Dir, name: &str, m: &Metadata) -> Option<(File, Stamp)> {
    if !valid_name(name) || linked(m) || !m.is_file() {
        return None;
    }
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_fs_ext::OpenOptionsExt;
        if MetadataExt::nlink(m) != 1
            || MetadataExt::dev(m) != MetadataExt::dev(&dir.dir_metadata().ok()?)
        {
            return None;
        }
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY);
    }
    let file = dir.open_with(name, &options).ok()?;
    let stamp = Stamp::from_file(&file)?;
    #[cfg(windows)]
    if stamp.device != MetadataExt::dev(&dir.dir_metadata().ok()?) {
        return None;
    }
    #[cfg(unix)]
    if stamp.device != MetadataExt::dev(m) || stamp.inode != MetadataExt::ino(m) {
        return None;
    }
    Some((file, stamp))
}

#[derive(Default)]
struct SourceFiles {
    root: Option<(u64, u64)>,
    files: HashMap<String, (Stamp, Vec<Finding>)>,
}

#[derive(Default)]
pub(crate) struct SourceCache(Mutex<Arc<SourceFiles>>);

#[derive(Default)]
pub(crate) struct SourceSummary {
    pub files: usize,
    pub reused: usize,
    pub limited: bool,
    pub findings: Vec<Finding>,
}

struct SourcePass {
    previous: Arc<SourceFiles>,
    next: SourceFiles,
    summary: SourceSummary,
}

impl SourceCache {
    pub(crate) fn clear(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Arc::default();
    }

    pub(crate) fn analyze(
        &self,
        root: &Scope,
        exclusions: &[String],
        cancel: &AtomicBool,
    ) -> Result<SourceSummary, String> {
        let previous = self.0.lock().map_err(|_| ROOT_ERROR)?.clone();
        let mut pass = SourcePass {
            previous,
            next: SourceFiles {
                root: Some(root.identity()),
                ..SourceFiles::default()
            },
            summary: SourceSummary::default(),
        };
        let scan = traverse(
            root,
            exclusions,
            cancel,
            &HashMap::new(),
            Some(&mut pass),
            None,
            None,
        )?;
        pass.summary.limited |= scan.limited;
        pass.summary
            .findings
            .sort_by(|a, b| (&a.file, a.line, &a.id).cmp(&(&b.file, b.line, &b.id)));
        check(cancel)?;
        let mut cache = self.0.lock().map_err(|_| ROOT_ERROR)?;
        // Una limpieza o un recorrido concurrente invalidan esta publicación.
        if Arc::ptr_eq(&cache, &pass.previous) {
            *cache = Arc::new(pass.next);
        }
        Ok(pass.summary)
    }
}

struct Walker<'a> {
    desktop: Option<Vec<Finding>>,
    dependencies: Option<&'a mut crate::sca::Workspace>,
    exposure: Option<&'a mut exposure::Pass>,
    source: Option<&'a mut SourcePass>,
    cancel: &'a AtomicBool,
    previous: &'a HashMap<String, Cached>,
    user: Gitignore,
    ignores: Vec<Gitignore>,
    entries: usize,
    bytes: u64,
    patterns: usize,
    result: Scan,
}

pub(crate) fn desktop_scan(
    root: &Scope,
    exclusions: &[String],
    cancel: &AtomicBool,
) -> Result<(Vec<Finding>, usize, bool), String> {
    let mut walker = Walker {
        desktop: Some(Vec::new()),
        dependencies: None,
        exposure: None,
        source: None,
        cancel,
        previous: &HashMap::new(),
        user: filters(exclusions, cancel)?,
        ignores: Vec::new(),
        entries: 0,
        bytes: 0,
        patterns: 0,
        result: Scan::default(),
    };
    walker.visit(&root.dir, "", 0)?;
    check(cancel)?;
    let files = walker.result.files.len();
    Ok((
        walker.desktop.unwrap_or_default(),
        files,
        walker.result.limited || files == 0,
    ))
}

fn desktop_candidate(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    [
        ".rs",
        ".swift",
        ".c",
        ".h",
        ".m",
        ".mm",
        ".cpp",
        ".cc",
        ".cxx",
        ".hpp",
        ".hh",
        ".plist",
        ".entitlements",
        ".json",
        ".toml",
    ]
    .iter()
    .any(|ext| p.ends_with(ext))
}

fn desktop_line(out: &mut Vec<Finding>, path: &str, text: &str) {
    for (line, raw) in text.lines().enumerate() {
        let s = raw.to_ascii_lowercase();
        let (id, description, tech) =
            if s.contains("std::process::command") || s.contains("command::new") {
                (
                    "desktop.child-process",
                    "Review child-process creation",
                    "Rust",
                )
            } else if s.contains("dangerousremote")
                || s.contains("dangerous_disable_asset_csp")
                || s.contains("\"all\": true")
            {
                (
                    "desktop.webview-permissive",
                    "Review permissive WebView capability",
                    "Tauri",
                )
            } else if s.contains("invoke_handler") || s.contains("#[tauri::command]") {
                (
                    "desktop.ipc-review",
                    "Review exposed IPC command boundary",
                    "Tauri",
                )
            } else if s.contains("com.apple.security.app-sandbox")
                && (s.contains("false") || s.contains("<false"))
            {
                (
                    "desktop.entitlement-review",
                    "Review disabled macOS application sandbox",
                    "macOS",
                )
            } else {
                continue;
            };
        if out.len() >= 100 {
            return;
        }
        out.push(Finding {
            review: None,
            id: id.into(),
            description: description.into(),
            technologies: vec![tech.into()],
            severity: "low".into(),
            confidence: "low".into(),
            cwe: None,
            recommendation:
                "Review effective configuration and surrounding code; lexical heuristic only."
                    .into(),
            file: path.into(),
            line: line + 1,
            evidence: description.into(),
            cause: "Lexical heuristic; does not resolve runtime behavior or effective policy."
                .into(),
            confirmed: false,
        });
    }
}

pub(super) fn scan(
    root: &Scope,
    exclusions: &[String],
    cancel: &AtomicBool,
    previous: &HashMap<String, Cached>,
) -> Result<Scan, String> {
    traverse(root, exclusions, cancel, previous, None, None, None)
}

pub(crate) fn scan_dependencies(
    root: &Scope,
    exclusions: &[String],
    cancel: &AtomicBool,
) -> Result<crate::sca::Report, String> {
    let mut workspace = crate::sca::Workspace::default();
    let scan = traverse(
        root,
        exclusions,
        cancel,
        &HashMap::new(),
        None,
        None,
        Some(&mut workspace),
    )?;
    Ok(workspace.finish(scan.limited))
}

fn traverse(
    root: &Scope,
    exclusions: &[String],
    cancel: &AtomicBool,
    previous: &HashMap<String, Cached>,
    source: Option<&mut SourcePass>,
    exposure: Option<&mut exposure::Pass>,
    dependencies: Option<&mut crate::sca::Workspace>,
) -> Result<Scan, String> {
    check(cancel)?;
    let mut walker = Walker {
        desktop: None,
        dependencies,
        exposure,
        source,
        cancel,
        previous,
        user: filters(exclusions, cancel)?,
        ignores: Vec::new(),
        entries: 0,
        bytes: 0,
        patterns: 0,
        result: Scan::default(),
    };
    walker.visit(&root.dir, "", 0)?;
    check(cancel)?;
    Ok(walker.result)
}

fn filters(exclusions: &[String], cancel: &AtomicBool) -> Result<Gitignore, String> {
    let mut user = GitignoreBuilder::new(".");
    if exclusions.len() > 64 {
        return Err(FILTER_ERROR.into());
    }
    for line in exclusions {
        check(cancel)?;
        if line.len() > 256 {
            return Err(FILTER_ERROR.into());
        }
        user.add_line(None, line).map_err(|_| FILTER_ERROR)?;
    }
    user.build().map_err(|_| FILTER_ERROR.into())
}

fn excluded(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        ".git"
            | ".hg"
            | ".svn"
            | "node_modules"
            | "bower_components"
            | "vendor"
            | "target"
            | "dist"
            | "build"
            | "out"
            | "coverage"
            | ".next"
            | ".nuxt"
            | ".cache"
            | "__pycache__"
            | ".pytest_cache"
            | ".mypy_cache"
            | ".ruff_cache"
            | ".tox"
            | ".venv"
            | "venv"
            | ".gradle"
            | ".idea"
            | ".turbo"
            | ".parcel-cache"
            | ".yarn"
            | ".pnpm-store"
            | ".npm"
            | ".cargo"
            | ".terraform"
            | ".dart_tool"
            | ".angular"
            | ".svelte-kit"
            | ".ds_store"
            | "pods"
    )
}

impl Walker<'_> {
    fn limit(&mut self) {
        self.result.limited = true;
        self.result.skipped += 1;
    }

    fn text(&mut self, mut file: File, stamp: &Stamp, limit: u64) -> Option<String> {
        if stamp.size > limit || stamp.size > MAX_TOTAL - self.bytes {
            self.limit();
            return None;
        }
        let mut bytes = vec![0; stamp.size as usize];
        for chunk in bytes.chunks_mut(8192) {
            if self.cancel.load(Ordering::Relaxed) {
                return None;
            }
            self.bytes += chunk.len() as u64;
            if file.read_exact(chunk).is_err() || chunk.contains(&0) {
                self.result.skipped += 1;
                return None;
            }
        }
        if Stamp::from_file(&file).as_ref() != Some(stamp) {
            self.result.skipped += 1;
            return None;
        }
        String::from_utf8(bytes)
            .map_err(|_| self.result.skipped += 1)
            .ok()
    }

    fn load_ignores(&mut self, dir: &Dir, prefix: &str) -> Result<bool, String> {
        let meta = match dir.symlink_metadata(".gitignore") {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(true),
            Err(_) => {
                self.limit();
                return Ok(false);
            }
        };
        let path = format!("{prefix}.gitignore");
        if self.user.matched(&path, false).is_ignore() {
            self.limit();
            return Ok(false);
        }
        let Some((file, stamp)) = regular(dir, ".gitignore", &meta) else {
            self.limit();
            return Ok(false);
        };
        let Some(text) = self.text(file, &stamp, 32 * 1024) else {
            check(self.cancel)?;
            self.result.limited = true;
            return Ok(false);
        };
        let mut builder = GitignoreBuilder::new(if prefix.is_empty() { "." } else { prefix });
        for (index, line) in text.lines().enumerate() {
            check(self.cancel)?;
            if index >= 512 || line.len() > 512 || self.patterns >= 4096 {
                self.limit();
                return Ok(false);
            }
            self.patterns += 1;
            if builder.add_line(None, line).is_err() {
                self.limit();
                return Ok(false);
            }
        }
        let Ok(ignore) = builder.build() else {
            self.limit();
            return Ok(false);
        };
        self.ignores.push(ignore);
        Ok(true)
    }

    fn ignored(&self, path: &str, is_dir: bool) -> bool {
        self.user.matched(path, is_dir).is_ignore()
            || self
                .ignores
                .iter()
                .rev()
                .map(|g| g.matched(path, is_dir))
                .find(|m| !m.is_none())
                .is_some_and(|m| m.is_ignore())
    }

    fn visit(&mut self, dir: &Dir, prefix: &str, depth: usize) -> Result<(), String> {
        check(self.cancel)?;
        let analyzing = self.source.is_some()
            || self.exposure.is_some()
            || self.dependencies.is_some()
            || self.desktop.is_some();
        let entries = match dir.entries() {
            Ok(entries) => entries,
            Err(_) if depth == 0 => return Err(ROOT_ERROR.into()),
            Err(_) => {
                self.result.limited |= analyzing;
                self.result.skipped += 1;
                return Ok(());
            }
        };
        let levels = self.ignores.len();
        if !self.load_ignores(dir, prefix)? {
            return Ok(());
        }
        if depth == 0 {
            if !analyzing {
                self.git(dir);
            }
        } else {
            self.result
                .folders
                .push(prefix.trim_end_matches('/').into());
        }
        for entry in entries {
            check(self.cancel)?;
            if self.entries >= MAX_ENTRIES {
                self.limit();
                break;
            }
            self.entries += 1;
            let Some(name) = entry.ok().and_then(|e| e.file_name().into_string().ok()) else {
                self.result.limited |= analyzing;
                self.result.skipped += 1;
                continue;
            };
            if !valid_name(&name) || excluded(&name) {
                self.result.skipped += 1;
                continue;
            }
            if prefix.len() + name.len() > 1024 {
                self.limit();
                continue;
            }
            let path = format!("{prefix}{name}");
            let Ok(meta) = dir.symlink_metadata(&name) else {
                self.result.limited |= analyzing;
                self.result.skipped += 1;
                continue;
            };
            if linked(&meta) || self.ignored(&path, meta.is_dir()) {
                self.result.skipped += 1;
                continue;
            }
            if meta.is_dir() {
                if depth >= MAX_DEPTH || self.result.folders.len() >= MAX_FOLDERS {
                    self.limit();
                } else if let Some(child) = child_dir(dir, &name) {
                    self.visit(&child, &format!("{path}/"), depth + 1)?;
                } else {
                    self.result.limited |= analyzing;
                    self.result.skipped += 1;
                }
            } else if (self.source.is_some()
                && (name.to_ascii_lowercase().starts_with(".env") || !quality::supports(&path)))
                || (self.desktop.is_some() && !desktop_candidate(&path))
                || (self.dependencies.is_some() && !crate::sca::supports(&name))
            {
                continue;
            } else if let Some((file, stamp)) = regular(dir, &name, &meta) {
                if let Some(pass) = self.dependencies.take() {
                    if let Some(text) = self.text(file, &stamp, 4 * 1024 * 1024) {
                        pass.file(prefix, &name, &text);
                    } else {
                        self.result.limited = true;
                    }
                    self.dependencies = Some(pass);
                } else if let Some(pass) = self.exposure.take() {
                    let text = self.text(file, &stamp, MAX_FILE);
                    pass.file(
                        &path,
                        text.as_deref().unwrap_or_default(),
                        &meta,
                        self.cancel,
                    );
                    self.exposure = Some(pass);
                } else if self.desktop.is_some() {
                    self.result.files.insert(
                        path.clone(),
                        Cached {
                            size: stamp.size,
                            facts: Facts::default(),
                            stamp: None,
                        },
                    );
                    let text = self.text(file, &stamp, MAX_FILE);
                    if let Some(text) = text {
                        desktop_line(self.desktop.as_mut().unwrap(), &path, &text);
                    } else {
                        self.result.limited = true;
                    }
                } else if let Some(pass) = self.source.take() {
                    self.source_file(pass, path, file, stamp)?;
                    self.source = Some(pass);
                } else {
                    self.record(path, &name, file, stamp);
                }
            } else {
                self.result.limited |= analyzing;
                self.result.skipped += 1;
            }
        }
        self.ignores.truncate(levels);
        Ok(())
    }

    fn source_file(
        &mut self,
        pass: &mut SourcePass,
        path: String,
        file: File,
        stamp: Stamp,
    ) -> Result<(), String> {
        let hit = pass
            .previous
            .files
            .get(&path)
            .filter(|(old, _)| pass.previous.root == pass.next.root && old == &stamp);
        let reused = hit.is_some();
        let mut findings = if let Some((_, cached)) = hit {
            cached.clone()
        } else {
            let Some(text) = self.text(file, &stamp, MAX_FILE) else {
                self.result.limited = true;
                return Ok(());
            };
            quality::analyze(&path, &text, self.cancel)?
        };
        pass.summary.files += 1;
        pass.summary.reused += usize::from(reused);
        let remaining = MAX_FINDINGS - pass.summary.findings.len();
        if findings.len() > remaining {
            pass.summary.limited = true;
            findings.truncate(remaining);
        } else {
            pass.next.files.insert(path, (stamp, findings.clone()));
        }
        pass.summary.findings.extend(findings);
        Ok(())
    }

    fn record(&mut self, path: String, name: &str, file: File, stamp: Stamp) {
        if let Some(old) = self
            .previous
            .get(&path)
            .filter(|c| c.stamp.as_ref() == Some(&stamp))
        {
            self.result.files.insert(path, old.clone());
            self.result.reused += 1;
            return;
        }
        let read = !name.to_ascii_lowercase().starts_with(".env") && needs_content(&path);
        let text = if read {
            self.text(file, &stamp, MAX_FILE)
        } else {
            None
        };
        let facts = classify(&path, text.as_deref());
        self.result.files.insert(
            path,
            Cached {
                size: stamp.size,
                facts,
                stamp: (!read || text.is_some()).then_some(stamp),
            },
        );
    }

    fn git_text(&mut self, dir: &Dir, path: &str, limit: u64) -> Option<String> {
        let mut parent = None;
        let mut prefix = String::from(".git");
        let mut parts = path.split('/').peekable();
        while let Some(name) = parts.next() {
            if self.cancel.load(Ordering::Relaxed) || !valid_name(name) {
                return None;
            }
            prefix.push('/');
            prefix.push_str(name);
            let is_dir = parts.peek().is_some();
            if self.user.matched(&prefix, is_dir).is_ignore() {
                return None;
            }
            let current = parent.as_ref().unwrap_or(dir);
            if !is_dir {
                let meta = current.symlink_metadata(name).ok()?;
                let (file, stamp) = regular(current, name, &meta)?;
                return self.text(file, &stamp, limit);
            }
            parent = Some(child_dir(current, name)?);
        }
        None
    }

    fn git(&mut self, root: &Dir) {
        if self.user.matched(".git", true).is_ignore() {
            return;
        }
        let Some(dir) = child_dir(root, ".git") else {
            return;
        };
        self.result.git = true;
        let Some(head) = self.git_text(&dir, "HEAD", 1024) else {
            return;
        };
        let head = head.trim_end();
        let Some(branch) = head.strip_prefix("ref: refs/heads/") else {
            self.result.commit = oid(head);
            return;
        };
        if branch.len() > 256
            || branch.starts_with('-')
            || branch.contains("..")
            || branch.contains("@{")
            || branch.contains([' ', '~', '^', ':', '?', '*', '['])
            || branch.split('/').count() > MAX_DEPTH
            || branch.split('/').any(|s| {
                !valid_name(s) || s.starts_with('.') || s.ends_with('.') || s.ends_with(".lock")
            })
        {
            return;
        }
        self.result.branch = Some(branch.to_owned());
        let reference = format!("refs/heads/{branch}");
        if let Some(value) = self.git_text(&dir, &reference, 128) {
            self.result.commit = oid(value.trim_end());
        } else if let Some(packed) = self.git_text(&dir, "packed-refs", MAX_FILE) {
            for line in packed.lines() {
                if self.cancel.load(Ordering::Relaxed) {
                    return;
                }
                if let Some((hash, name)) = line.split_once(' ') {
                    if name == reference {
                        self.result.commit = oid(hash);
                        return;
                    }
                }
            }
        }
    }
}

fn oid(value: &str) -> Option<String> {
    (matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| value.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn scan(
        root: &Path,
        exclusions: &[String],
        cancel: &AtomicBool,
        previous: &HashMap<String, Cached>,
    ) -> Result<Scan, String> {
        super::scan(&Scope::open(root)?, exclusions, cancel, previous)
    }

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap().join("project");
        fs::create_dir(&root).unwrap();
        (tmp, root)
    }

    #[test]
    fn source_cache_does_not_override_exclusions_or_cancellation() {
        let (_tmp, root) = fixture();
        let scope = Scope::open(&root).unwrap();
        let cache = SourceCache::default();
        let cancel = AtomicBool::new(false);
        fs::write(root.join("a.rs"), "// TODO: pending").unwrap();
        fs::write(root.join(".env.rs"), "// TODO: private").unwrap();
        let first = cache.analyze(&scope, &[], &cancel).unwrap();
        assert_eq!((first.files, first.findings.len()), (1, 1));
        cancel.store(true, Ordering::Relaxed);
        assert!(cache.analyze(&scope, &[], &cancel).is_err());
        cancel.store(false, Ordering::Relaxed);
        assert_eq!(cache.analyze(&scope, &[], &cancel).unwrap().reused, 1);
        let filtered = cache.analyze(&scope, &["a.rs".into()], &cancel).unwrap();
        assert_eq!((filtered.files, filtered.findings.len()), (0, 0));
        assert_eq!(cache.analyze(&scope, &[], &cancel).unwrap().reused, 0);
        fs::write(root.join(".gitignore"), "a.rs\n").unwrap();
        assert_eq!(cache.analyze(&scope, &[], &cancel).unwrap().files, 0);
    }

    fn run(root: &Path) -> Scan {
        scan(root, &[], &AtomicBool::new(false), &HashMap::new()).unwrap()
    }

    #[test]
    fn scope_rejects_ambiguous_roots_and_copy_escapes() {
        let (_tmp, root) = fixture();
        let scope = Scope::open(&root).unwrap();
        assert!(scope.same_root(&Scope::open(&root).unwrap()));
        assert_eq!(scope.path(), root);
        for suffix in ["/.", "/../project", "//project"] {
            assert!(Scope::normalized(Path::new(&format!("{}{suffix}", root.display()))).is_none());
        }
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("src/a"), "original").unwrap();
        fs::write(root.join("large"), vec![0; MAX_FILE as usize + 1]).unwrap();
        fs::hard_link(root.join("src/a"), root.join("linked")).unwrap();
        for path in [
            "",
            ".",
            "src/./a",
            "src//a",
            "src/../src/a",
            "../project/src/a",
            "linked",
            "src",
        ] {
            assert!(scope.test_copy(Path::new(path)).is_err());
        }
        assert!(scope.test_copy(&root.join("src/a")).is_err());
        fs::remove_file(root.join("linked")).unwrap();
        assert!(scope.test_copy(Path::new("large")).is_err());
        #[cfg(windows)]
        assert!(scope.test_copy(Path::new("src/a")).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("src"), root.join("alias")).unwrap();
            std::os::unix::fs::symlink(root.join("src/a"), root.join("file")).unwrap();
            assert!(scope.test_copy(Path::new("alias/a")).is_err());
            assert!(scope.test_copy(Path::new("file")).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn scope_stays_on_original_directory_after_replacement() {
        let (_tmp, root) = fixture();
        fs::write(root.join("original.rs"), "original").unwrap();
        let scope = Scope::open(&root).unwrap();
        let moved = root.with_file_name("moved");
        fs::rename(&root, &moved).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(root.join("other.rs"), "other").unwrap();
        assert!(!scope.same_root(&Scope::open(&root).unwrap()));
        assert!(scope.same_root(&Scope::open(&moved).unwrap()));
        let found = super::scan(&scope, &[], &AtomicBool::new(false), &HashMap::new()).unwrap();
        assert!(found.files.contains_key("original.rs"));
        assert!(!found.files.contains_key("other.rs"));
    }

    #[test]
    fn local_filters_and_user_precedence() {
        let (_tmp, root) = fixture();
        fs::write(root.parent().unwrap().join(".gitignore"), "*").unwrap();
        fs::write(root.join(".gitignore"), "*.js\n/root.rs\n").unwrap();
        for dir in [
            "src",
            "node_modules",
            "dist",
            ".cache",
            "vendor",
            "target",
            "private",
        ] {
            fs::create_dir(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("root.rs"), "").unwrap();
        }
        fs::write(
            root.join("src/.gitignore"),
            "!keep.js\n!secret.js\n/hide.rs",
        )
        .unwrap();
        for file in [
            "src/keep.js",
            "src/drop.js",
            "src/secret.js",
            "src/hide.rs",
            "root.rs",
        ] {
            fs::write(root.join(file), "").unwrap();
        }
        let result = scan(
            &root,
            &["private/".into(), "secret.js".into()],
            &AtomicBool::new(false),
            &HashMap::new(),
        )
        .unwrap();
        assert_eq!(result.folders, ["src"]);
        assert!(result.files.contains_key("src/keep.js"));
        assert!(result.files.contains_key("src/root.rs"));
        for file in ["src/drop.js", "src/secret.js", "src/hide.rs", "root.rs"] {
            assert!(!result.files.contains_key(file));
        }
    }

    #[test]
    fn incomplete_ignores_skip_only_the_affected_subtree() {
        let (_tmp, root) = fixture();
        fs::write(root.join("ok.rs"), "").unwrap();
        let sub = root.join("sub");
        fs::create_dir_all(sub.join("nested")).unwrap();
        fs::write(sub.join("nested/private.rs"), "").unwrap();
        for rules in [
            vec![0xff],
            vec![0],
            vec![b'#'; 32 * 1024 + 1],
            vec![b'a'; 513],
            "#\n".repeat(513).into_bytes(),
            b"other.rs\n[z-a]\n".to_vec(),
        ] {
            fs::write(sub.join(".gitignore"), rules).unwrap();
            let result = run(&root);
            assert!(result.limited && result.skipped == 1);
            assert!(result.folders.is_empty());
            assert_eq!(result.files.len(), 1);
            assert!(result.files.contains_key("ok.rs"));
        }
    }

    #[test]
    fn excluded_ignore_file_blocks_scan_only_when_present() {
        let (_tmp, root) = fixture();
        fs::write(root.join("private.rs"), "").unwrap();
        let filtered = || {
            scan(
                &root,
                &[".gitignore".into()],
                &AtomicBool::new(false),
                &HashMap::new(),
            )
            .unwrap()
        };
        assert!(filtered().files.contains_key("private.rs"));
        fs::write(root.join(".gitignore"), "private.rs").unwrap();
        let result = filtered();
        assert!(result.limited && result.files.is_empty());
    }

    #[test]
    fn hard_links_and_volume_root_are_rejected() {
        let (_tmp, root) = fixture();
        let outside = root.parent().unwrap().join("outside");
        fs::write(&outside, "{}").unwrap();
        fs::hard_link(outside, root.join("package.json")).unwrap();
        assert!(run(&root).files.is_empty());
        assert!(Scope::open(root.ancestors().last().unwrap()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_and_special_files_are_rejected() {
        use std::os::unix::{fs::symlink, net::UnixListener};
        let (_tmp, root) = fixture();
        let parent = root.parent().unwrap();
        let alias = parent.join("alias");
        symlink(&root, &alias).unwrap();
        fs::create_dir(root.join("sub")).unwrap();
        for path in [&alias, &alias.join("sub")] {
            assert!(scan(path, &[], &AtomicBool::new(false), &HashMap::new()).is_err());
        }
        let outside = parent.join("outside");
        fs::write(&outside, "*").unwrap();
        symlink(&outside, root.join("package.json")).unwrap();
        symlink(parent, root.join("escape")).unwrap();
        symlink(parent, root.join(".git")).unwrap();
        let _socket = UnixListener::bind(root.join("sock")).unwrap();
        fs::write(root.join("ok.rs"), "").unwrap();
        let result = run(&root);
        assert!(!result.git);
        assert_eq!(result.folders, ["sub"]);
        assert_eq!(result.files.len(), 1);
        assert!(result.files.contains_key("ok.rs"));
        symlink(&outside, root.join(".gitignore")).unwrap();
        let blocked = run(&root);
        assert!(blocked.limited && blocked.files.is_empty() && blocked.folders.is_empty());
    }

    #[test]
    fn git_loose_packed_detached_and_invalid_refs() {
        let (_tmp, root) = fixture();
        let git = root.join(".git");
        fs::write(&git, "gitdir: ../outside").unwrap();
        assert!(!run(&root).git);
        fs::remove_file(&git).unwrap();
        fs::create_dir_all(git.join("refs/heads/topic")).unwrap();
        let hash = "a".repeat(40);
        fs::write(git.join("HEAD"), "ref: refs/heads/topic/test\n").unwrap();
        fs::write(
            git.join("packed-refs"),
            format!("{hash} refs/heads/topic/test\n"),
        )
        .unwrap();
        let packed = run(&root);
        assert!(packed.git && packed.files.is_empty());
        assert_eq!(packed.branch.as_deref(), Some("topic/test"));
        assert_eq!(packed.commit.as_ref(), Some(&hash));
        let loose = "b".repeat(64);
        fs::write(git.join("refs/heads/topic/test"), &loose).unwrap();
        assert_eq!(run(&root).commit, Some(loose));
        fs::write(git.join("HEAD"), &hash).unwrap();
        let detached = run(&root);
        assert_eq!(detached.branch, None);
        assert_eq!(detached.commit, Some(hash));
        fs::write(git.join("HEAD"), "ref: refs/heads/../../config").unwrap();
        assert_eq!(run(&root).branch, None);
    }

    #[test]
    fn incremental_changes_and_removal() {
        let (_tmp, root) = fixture();
        for name in ["a.rs", "b.rs", "package.json"] {
            fs::write(root.join(name), "{}").unwrap();
        }
        let first = run(&root);
        fs::remove_file(root.join("a.rs")).unwrap();
        fs::write(root.join("package.json"), "{\"name\":\"x\"}").unwrap();
        let second = scan(&root, &[], &AtomicBool::new(false), &first.files).unwrap();
        assert_eq!(second.reused, 1);
        assert_eq!(second.files.len(), 2);
        assert_eq!(second.files["package.json"].size, 12);
        assert!(!second.files.contains_key("a.rs"));
    }

    #[test]
    fn entry_and_total_budgets_do_not_poison_cache() {
        let (_tmp, root) = fixture();
        fs::write(root.join("package.json"), "{}").unwrap();
        let dir = Scope::open(&root).unwrap().dir;
        let mut walker = Walker {
            desktop: None,
            dependencies: None,
            exposure: None,
            source: None,
            cancel: &AtomicBool::new(false),
            previous: &HashMap::new(),
            user: GitignoreBuilder::new(".").build().unwrap(),
            ignores: Vec::new(),
            entries: MAX_ENTRIES,
            bytes: MAX_TOTAL - 1,
            patterns: 0,
            result: Scan::default(),
        };
        walker.visit(&dir, "", 0).unwrap();
        assert!(walker.result.limited && walker.result.files.is_empty());
        walker.entries = 0;
        walker.result = Scan::default();
        walker.visit(&dir, "", 0).unwrap();
        assert!(walker.result.limited && walker.result.files["package.json"].stamp.is_none());
        let retry = scan(&root, &[], walker.cancel, &walker.result.files).unwrap();
        assert!(!retry.limited && retry.files["package.json"].stamp.is_some());
        assert_eq!(retry.reused, 0);
    }

    #[test]
    fn cancellation_depth_and_read_limits() {
        let (_tmp, root) = fixture();
        assert_eq!(
            scan(&root, &[], &AtomicBool::new(true), &HashMap::new())
                .err()
                .as_deref(),
            Some("cancelled")
        );
        let deep = root.join("a/".repeat(MAX_DEPTH + 1));
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("hidden.rs"), "").unwrap();
        let big = fs::File::create(root.join("package.json")).unwrap();
        big.set_len(MAX_FILE + 1).unwrap();
        fs::write(root.join(".env"), [0xff]).unwrap();
        let first = run(&root);
        assert!(first.limited && first.skipped >= 2);
        assert_eq!(first.folders.len(), MAX_DEPTH);
        assert_eq!(first.files.len(), 2);
        assert_eq!(first.files["package.json"].size, MAX_FILE + 1);
        let second = scan(&root, &[], &AtomicBool::new(false), &first.files).unwrap();
        assert_eq!(second.reused, 1);
        assert!(second.limited);
    }
    #[test]
    fn desktop_scanner_reads_only_bounded_fixture_text() {
        let (_tmp, root) = fixture();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/main.rs"), "std::process::Command::new(x);").unwrap();
        let scope = Scope::open(&root).unwrap();
        let (findings, files, partial) =
            desktop_scan(&scope, &[], &AtomicBool::new(false)).unwrap();
        assert!(!partial);
        assert_eq!(files, 1);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].id, "desktop.child-process");
        assert!(!findings[0].confirmed);
    }

    #[test]
    fn desktop_candidates_include_source_configs_and_skip_unrelated_files() {
        let (_tmp, root) = fixture();
        fs::write(root.join("View.swift"), "Process(). // invoke_handler").unwrap();
        fs::write(root.join("main.cpp"), "system(command); // invoke_handler").unwrap();
        fs::write(root.join("main.c"), "system(command); // invoke_handler").unwrap();
        fs::write(
            root.join("tauri.conf.json"),
            r#"{"dangerousRemoteDomainIpcAccess":true}"#,
        )
        .unwrap();
        fs::write(root.join("notes.txt"), "dangerousRemoteDomainIpcAccess").unwrap();
        let scope = Scope::open(&root).unwrap();
        let (findings, files, partial) =
            desktop_scan(&scope, &[], &AtomicBool::new(false)).unwrap();
        assert!(!partial);
        assert_eq!(files, 4);
        assert!(findings
            .iter()
            .any(|f| f.id == "desktop.webview-permissive" && f.file == "tauri.conf.json"));
        assert!(findings.iter().any(|f| f.file == "View.swift"));
        assert!(findings.iter().any(|f| f.file == "main.c"));
        assert!(findings.iter().any(|f| f.file == "main.cpp"));
        assert!(findings
            .iter()
            .all(|f| f.confidence == "low" && !f.confirmed));
        assert!(!findings.iter().any(|f| f.file == "notes.txt"));
    }

    #[test]
    fn desktop_scan_marks_oversized_candidate_partial() {
        let (_tmp, root) = fixture();
        let big = fs::File::create(root.join("main.rs")).unwrap();
        big.set_len(MAX_FILE + 1).unwrap();
        let scope = Scope::open(&root).unwrap();
        let (_, files, partial) = desktop_scan(&scope, &[], &AtomicBool::new(false)).unwrap();
        assert_eq!(files, 1);
        assert!(partial);
    }

    #[test]
    fn desktop_scan_with_no_candidate_is_unassessed() {
        let (_tmp, root) = fixture();
        fs::write(root.join("readme.txt"), "not a desktop source").unwrap();
        let scope = Scope::open(&root).unwrap();
        let (findings, files, partial) =
            desktop_scan(&scope, &[], &AtomicBool::new(false)).unwrap();
        assert!(findings.is_empty());
        assert_eq!(files, 0);
        assert!(partial);
    }

    #[test]
    fn desktop_scan_honors_exclusions() {
        let (_tmp, root) = fixture();
        fs::write(root.join("excluded.rs"), "std::process::Command::new(x);").unwrap();
        fs::write(root.join("included.swift"), "invoke_handler").unwrap();
        let scope = Scope::open(&root).unwrap();
        let (findings, files, partial) =
            desktop_scan(&scope, &["excluded.rs".into()], &AtomicBool::new(false)).unwrap();
        assert!(!partial);
        assert_eq!(files, 1);
        assert!(findings.iter().all(|f| f.file != "excluded.rs"));
        assert!(findings.iter().any(|f| f.file == "included.swift"));
    }
}
