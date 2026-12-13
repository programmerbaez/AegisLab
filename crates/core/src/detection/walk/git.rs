use super::{
    check, child_dir, regular, valid_name, Scope, Stamp, MAX_DEPTH, MAX_ENTRIES, MAX_FILE,
    MAX_TOTAL,
};
use cap_std::fs::Dir;
use flate2::{Decompress, FlushDecompress, Status};
use std::{
    collections::{BTreeSet, HashMap},
    io::{ErrorKind, Read},
    sync::atomic::AtomicBool,
};

pub(super) fn scan(
    scope: &Scope,
    history: bool,
    cancel: &AtomicBool,
    mut visit: impl FnMut(&str, Option<&str>),
) -> bool {
    if check(cancel).is_err() {
        return true;
    }
    let Some(git) = child_dir(&scope.dir, ".git") else {
        return !missing(&scope.dir, ".git");
    };
    let mut pass = Pass {
        cancel,
        visit: &mut visit,
        left: MAX_TOTAL,
        entries: MAX_ENTRIES,
        partial: false,
    };
    if !missing(&git, "index") && pass.index(&git).is_none() {
        pass.partial = true;
    }
    if history && check(cancel).is_ok() {
        pass.partial |= !missing(&git, "shallow");
        if pass.history(&git).is_none() {
            pass.partial = true;
        }
    }
    pass.partial || check(cancel).is_err()
}

fn missing(dir: &Dir, name: &str) -> bool {
    matches!(dir.symlink_metadata(name), Err(e) if e.kind() == ErrorKind::NotFound)
}

fn component(name: &str) -> bool {
    valid_name(name) && !name.eq_ignore_ascii_case(".git") && !name.contains(':')
}

type Id = [u8; 20];

fn id(hex: &str) -> Option<Id> {
    if hex.len() != 40 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0; 20];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

enum Object {
    Tree(Vec<u8>),
    Blob(Vec<u8>),
}

struct Pass<'a> {
    cancel: &'a AtomicBool,
    visit: &'a mut dyn FnMut(&str, Option<&str>),
    left: u64,
    entries: usize,
    partial: bool,
}

impl Pass<'_> {
    fn step(&mut self) -> Option<()> {
        check(self.cancel).ok()?;
        self.entries = self.entries.checked_sub(1)?;
        Some(())
    }

    fn read(&mut self, dir: &Dir, name: &str) -> Option<Vec<u8>> {
        let (mut file, stamp) = regular(dir, name, &dir.symlink_metadata(name).ok()?)?;
        if stamp.size > MAX_FILE {
            return None;
        }
        self.left = self.left.checked_sub(stamp.size)?;
        let mut data = vec![0; stamp.size as usize];
        file.read_exact(&mut data).ok()?;
        (Stamp::from_file(&file)? == stamp).then_some(data)
    }

    // Índices SHA-1 v2/v3. No resolver índices divididos ni extensiones obligatorias.
    fn index(&mut self, git: &Dir) -> Option<()> {
        let data = self.read(git, "index")?;
        let body = data.get(..data.len().checked_sub(20)?)?;
        let header = body.get(..12)?;
        if &header[..4] != b"DIRC" || !matches!(&header[4..8], b"\0\0\0\x02" | b"\0\0\0\x03") {
            return None;
        }
        let mut rest = &body[12..];
        for _ in 0..u32::from_be_bytes(header[8..12].try_into().ok()?) {
            self.step()?;
            let flags = u16::from_be_bytes(rest.get(60..62)?.try_into().ok()?);
            let start = if flags & 0x4000 != 0 && header[7] == 3 {
                64
            } else {
                62
            };
            let end = start + rest.get(start..)?.iter().position(|&b| b == 0)?;
            let name = &rest[start..end];
            rest = rest.get((end + 8) & !7..)?;
            let Ok(path) = std::str::from_utf8(name) else {
                self.partial = true;
                continue;
            };
            if (flags & 0xfff) as usize != path.len().min(0xfff)
                || path.len() > 4096
                || path.split('/').count() > MAX_DEPTH + 1
                || !path.split('/').all(component)
            {
                self.partial = true;
                continue;
            }
            (self.visit)(path, None);
        }
        while !rest.is_empty() {
            self.step()?;
            if !rest[0].is_ascii_uppercase() {
                return None;
            }
            let len = u32::from_be_bytes(rest.get(4..8)?.try_into().ok()?) as usize;
            rest = rest.get(8..)?.get(len..)?;
        }
        Some(())
    }

    // Enumerar commits sueltos de todas las ramas sin interpretar refs, config ni alternates.
    fn history(&mut self, git: &Dir) -> Option<()> {
        let store = child_dir(git, "objects")?;
        let mut objects = HashMap::new();
        let mut roots = BTreeSet::new();
        let mut decoded = Vec::with_capacity(MAX_FILE as usize + 1);
        for entry in store.entries().ok()? {
            self.step()?;
            let name = entry.ok()?.file_name();
            let prefix = name.to_str()?;
            if !matches!(prefix, "pack" | "info")
                && (prefix.len() != 2 || !prefix.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                self.partial = true;
                continue;
            }
            let Some(dir) = child_dir(&store, prefix) else {
                self.partial = true;
                continue;
            };
            if matches!(prefix, "pack" | "info") {
                self.partial |= dir.entries().ok()?.next().is_some();
                continue;
            }
            for file in dir.entries().ok()? {
                self.step()?;
                let name = file.ok()?.file_name();
                let suffix = name.to_str()?;
                let Some(key) = id(&format!("{prefix}{suffix}")) else {
                    self.partial = true;
                    continue;
                };
                let Some(raw) = self.read(&dir, suffix) else {
                    self.partial = true;
                    continue;
                };
                decoded.clear();
                let mut z = Decompress::new(true);
                let status = z.decompress_vec(&raw, &mut decoded, FlushDecompress::Finish);
                self.left = self.left.checked_sub(decoded.len() as u64)?;
                if !matches!(status, Ok(Status::StreamEnd))
                    || z.total_in() != raw.len() as u64
                    || decoded.len() as u64 > MAX_FILE
                {
                    self.partial = true;
                    continue;
                }
                match object(&decoded) {
                    Some(("commit", body)) => {
                        let tree = body
                            .split(|&b| b == b'\n')
                            .next()?
                            .strip_prefix(b"tree ")
                            .and_then(|hex| id(std::str::from_utf8(hex).ok()?));
                        if let Some(tree) = tree {
                            roots.insert(tree);
                        } else {
                            self.partial = true;
                        }
                    }
                    Some(("tree", body)) => {
                        objects.insert(key, Object::Tree(body.to_vec()));
                    }
                    Some(("blob", body)) => {
                        objects.insert(key, Object::Blob(body.to_vec()));
                    }
                    Some(("tag", _)) => {}
                    _ => self.partial = true,
                }
            }
        }
        for root in roots {
            self.step()?;
            if self.tree(&objects, root, "", 0).is_none() {
                self.partial = true;
            }
        }
        Some(())
    }

    fn tree(
        &mut self,
        objects: &HashMap<Id, Object>,
        key: Id,
        prefix: &str,
        depth: usize,
    ) -> Option<()> {
        if depth > MAX_DEPTH {
            return None;
        }
        let Object::Tree(data) = objects.get(&key)? else {
            return None;
        };
        self.left = self.left.checked_sub(data.len() as u64)?;
        let mut rest = data.as_slice();
        while !rest.is_empty() {
            self.step()?;
            let end = rest.iter().position(|&b| b == 0)?;
            let entry = &rest[..end];
            let key: Id = rest.get(end + 1..end + 21)?.try_into().ok()?;
            rest = &rest[end + 21..];
            let Some((mode, name)) = std::str::from_utf8(entry)
                .ok()
                .and_then(|s| s.split_once(' '))
            else {
                self.partial = true;
                continue;
            };
            if prefix.len() + name.len() > 4096 || !component(name) {
                self.partial = true;
                continue;
            }
            let path = format!("{prefix}{name}");
            match mode {
                "40000" => {
                    if self
                        .tree(objects, key, &format!("{path}/"), depth + 1)
                        .is_none()
                    {
                        self.partial = true;
                    }
                }
                "100644" | "100755" => {
                    if let Some(Object::Blob(blob)) = objects.get(&key) {
                        self.left = self.left.checked_sub(blob.len() as u64)?;
                        if let Ok(text) = std::str::from_utf8(blob) {
                            if !text.contains('\0') {
                                (self.visit)(&path, Some(text));
                            }
                        }
                    } else {
                        self.partial = true;
                    }
                }
                "120000" | "160000" => {}
                _ => self.partial = true,
            }
        }
        Some(())
    }
}

fn object(data: &[u8]) -> Option<(&str, &[u8])> {
    let end = data.iter().position(|&b| b == 0)?;
    let (kind, len) = std::str::from_utf8(&data[..end]).ok()?.split_once(' ')?;
    let body = &data[end + 1..];
    (len.parse::<usize>().ok()? == body.len()).then_some((kind, body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::ZlibEncoder, Compression};
    use std::{fs, io::Write, path::Path, sync::atomic::Ordering};

    fn fixture() -> (tempfile::TempDir, Scope) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        fs::create_dir_all(root.join(".git/objects/pack")).unwrap();
        (temp, Scope::open(&root).unwrap())
    }

    fn index(paths: &[&str]) -> Vec<u8> {
        let mut data = b"DIRC\0\0\0\x02".to_vec();
        data.extend((paths.len() as u32).to_be_bytes());
        for path in paths {
            let start = data.len();
            data.extend([0; 60]);
            data.extend((path.len() as u16).to_be_bytes());
            data.extend(path.as_bytes());
            data.resize(start + (63 + path.len()).next_multiple_of(8), 0);
        }
        data.extend([0; 20]);
        data
    }

    fn loose(root: &Path, byte: u8, kind: &str, body: &[u8]) {
        let id = format!("{byte:02x}");
        let dir = root.join(".git/objects").join(&id);
        fs::create_dir_all(&dir).unwrap();
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        write!(encoder, "{kind} {}\0", body.len()).unwrap();
        encoder.write_all(body).unwrap();
        fs::write(dir.join(id.repeat(19)), encoder.finish().unwrap()).unwrap();
    }

    #[test]
    fn index_and_opt_in_commit_blobs_only() {
        let (_temp, scope) = fixture();
        let root = scope.path();
        fs::write(root.join(".git/index"), index(&[".env", "src/key.pem"])).unwrap();
        loose(
            root,
            1,
            "commit",
            format!("tree {}\n\nmsg", "02".repeat(20)).as_bytes(),
        );
        loose(root, 2, "tree", &[&b"40000 src\0"[..], &[3; 20]].concat());
        loose(
            root,
            3,
            "tree",
            &[&b"100644 old\0"[..], &[4; 20], b"120000 link\0", &[5; 20]].concat(),
        );
        loose(root, 4, "blob", b"old text");
        loose(root, 5, "blob", b"not visited");
        let cancel = AtomicBool::new(false);
        for history in [false, true] {
            let mut hits = Vec::new();
            assert!(!scan(&scope, history, &cancel, |path, text| {
                hits.push(format!("{path}:{}", text.unwrap_or_default()));
            }));
            let mut expected = vec![".env:", "src/key.pem:"];
            if history {
                expected.push("src/old:old text");
            }
            assert_eq!(hits, expected);
        }
        fs::write(root.join(".git/objects/pack/x.pack"), []).unwrap();
        assert!(scan(&scope, true, &cancel, |_, _| {}));
        assert!(!scan(&scope, false, &cancel, |_, _| {}));
    }

    #[test]
    fn caps_inflated_objects() {
        let (_temp, scope) = fixture();
        loose(scope.path(), 1, "blob", &vec![b'x'; MAX_FILE as usize + 1]);
        assert!(scan(&scope, true, &AtomicBool::new(false), |_, _| panic!()));
    }

    #[test]
    fn rejects_unsafe_names_and_stops_on_cancellation() {
        let (_temp, scope) = fixture();
        let path = scope.path().join(".git/index");
        let cancel = AtomicBool::new(false);
        fs::write(&path, index(&["../escape", ".git/config", "a\\b"])).unwrap();
        assert!(scan(&scope, false, &cancel, |_, _| panic!()));
        fs::write(&path, b"DIRC").unwrap();
        assert!(scan(&scope, false, &cancel, |_, _| panic!()));
        fs::write(&path, index(&["one", "two"])).unwrap();
        assert!(scan(&scope, true, &cancel, |name, _| {
            assert_eq!(name, "one");
            cancel.store(true, Ordering::Relaxed);
        }));
    }

    #[cfg(unix)]
    #[test]
    fn refuses_linked_index_and_object_directory() {
        use std::os::unix::fs::symlink;
        let (_temp, scope) = fixture();
        let root = scope.path();
        fs::write(root.join("other"), index(&["not-visited"])).unwrap();
        symlink("../other", root.join(".git/index")).unwrap();
        let cancel = AtomicBool::new(false);
        assert!(scan(&scope, false, &cancel, |_, _| panic!()));
        fs::remove_file(root.join(".git/index")).unwrap();
        symlink("../..", root.join(".git/objects/aa")).unwrap();
        assert!(scan(&scope, true, &cancel, |_, _| panic!()));
    }
}
