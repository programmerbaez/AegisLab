mod rules;
mod walk;
pub(crate) mod desktop {
    pub(crate) use super::walk::desktop_scan as scan;
}
pub(crate) use walk::{scan_dependencies, scan_secrets, Scope, SourceCache};

use crate::Store;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
    sync::atomic::AtomicBool,
};

#[derive(Serialize, Debug)]
pub struct Technology {
    name: String,
    confirmed: bool,
    evidence: Vec<String>,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Detection {
    languages: BTreeSet<String>,
    technologies: Vec<Technology>,
    managers: BTreeSet<String>,
    manifests: Vec<String>,
    lockfiles: Vec<String>,
    configs: Vec<String>,
    databases: BTreeSet<String>,
    services: BTreeSet<String>,
    tests: Vec<String>,
    folders: Vec<String>,
    git: bool,
    branch: Option<String>,
    commit: Option<String>,
    total_bytes: u64,
    file_count: usize,
    relevant_files: usize,
    monorepo: bool,
    reused: usize,
    skipped: usize,
    limited: bool,
}

// Una sola raíz por sesión de lectura. Nunca se conserva el contenido original.
#[derive(Default)]
pub struct Detector {
    pub(crate) sbom: Option<(i64, String)>,
    root: Option<(u64, u64)>,
    files: HashMap<String, walk::Cached>,
}

impl Detector {
    pub fn dependency_sbom(&self, id: i64) -> Result<String, String> {
        self.sbom
            .as_ref()
            .filter(|(project, _)| *project == id)
            .map(|(_, json)| json.clone())
            .ok_or_else(|| "Vuelve a analizar las dependencias del proyecto".into())
    }

    pub(crate) fn detect(
        &mut self,
        store: &Store,
        id: i64,
        exclusions: &[String],
        cancel: &AtomicBool,
    ) -> Result<Detection, String> {
        let root = store.project_path(id).map_err(|e| e.to_string())?;
        let scope = Scope::open(Path::new(&root))?;
        self.detect_with_progress(&scope, exclusions, cancel, || {})
    }

    pub(crate) fn detect_with_progress(
        &mut self,
        root: &Scope,
        exclusions: &[String],
        cancel: &AtomicBool,
        scanned: impl FnOnce(),
    ) -> Result<Detection, String> {
        if exclusions.len() > 64
            || exclusions
                .iter()
                .any(|s| s.len() > 256 || s.trim().is_empty() || s.chars().any(char::is_control))
        {
            return Err("Exclusiones no válidas".into());
        }
        let empty = HashMap::new();
        let previous = if self.root == Some(root.identity()) {
            &self.files
        } else {
            &empty
        };
        let scan = walk::scan(root, exclusions, cancel, previous)?;
        scanned();
        let result = summarize(&scan, cancel)?;
        self.root = Some(root.identity());
        self.files = scan.files;
        Ok(result)
    }
}

impl Detection {
    pub(crate) fn inventory_metrics(&self) -> BTreeMap<String, u64> {
        BTreeMap::from([
            ("files".into(), self.file_count as u64),
            ("relevantFiles".into(), self.relevant_files as u64),
            ("bytes".into(), self.total_bytes),
            ("languages".into(), self.languages.len() as u64),
            ("skipped".into(), self.skipped as u64),
            ("limited".into(), self.limited as u64),
        ])
    }
}

fn summarize(scan: &walk::Scan, cancel: &AtomicBool) -> Result<Detection, String> {
    let mut result = Detection {
        file_count: scan.files.len(),
        git: scan.git,
        branch: scan.branch.clone(),
        commit: scan.commit.clone(),
        skipped: scan.skipped,
        limited: scan.limited,
        reused: scan.reused,
        folders: scan.folders.clone(),
        ..Default::default()
    };
    let mut tech = BTreeMap::new();
    let mut packages = BTreeSet::new();
    let mut paths: Vec<_> = scan.files.iter().collect();
    paths.sort_unstable_by_key(|(path, _)| *path);
    for (path, file) in paths {
        crate::budget::checkpoint(cancel)?;
        result.total_bytes = result.total_bytes.saturating_add(file.size);
        let f = &file.facts;
        result.limited |= f.limited;
        result.monorepo |= f.workspace;
        if f.manifest {
            if let Some((dir, name)) = path.rsplit_once('/') {
                if matches!(
                    name,
                    "Cargo.toml"
                        | "package.json"
                        | "composer.json"
                        | "pyproject.toml"
                        | "Package.swift"
                        | "pom.xml"
                        | "build.gradle"
                        | "build.gradle.kts"
                ) {
                    packages.insert(dir);
                    result.monorepo |= scan.files.contains_key(name);
                }
            }
        }
        for (present, list) in [
            (f.manifest, &mut result.manifests),
            (f.lockfile, &mut result.lockfiles),
            (f.config, &mut result.configs),
            (f.test, &mut result.tests),
        ] {
            if present {
                list.push(path.clone());
            }
        }
        if f.manifest
            || f.lockfile
            || f.config
            || f.test
            || f.workspace
            || !f.languages.is_empty()
            || !f.managers.is_empty()
            || !f.services.is_empty()
            || !f.databases.is_empty()
            || !f.confirmed.is_empty()
            || !f.probable.is_empty()
        {
            result.relevant_files += 1;
        }
        result.languages.extend(f.languages.iter().cloned());
        result.managers.extend(f.managers.iter().cloned());
        result.databases.extend(f.databases.iter().cloned());
        result.services.extend(f.services.iter().cloned());
        for (names, confirmed) in [(&f.confirmed, true), (&f.probable, false)] {
            for name in names {
                let entry = tech.entry(name).or_insert_with(|| Technology {
                    name: name.clone(),
                    confirmed,
                    evidence: Vec::new(),
                });
                // No presentar indicios débiles como justificación de una confirmación.
                if confirmed && !entry.confirmed {
                    entry.confirmed = true;
                    entry.evidence.clear();
                }
                if entry.confirmed == confirmed
                    && entry.evidence.len() < 8
                    && entry.evidence.last() != Some(path)
                {
                    entry.evidence.push(path.clone());
                }
            }
        }
    }
    result.monorepo |= packages.len() >= 2;
    result.technologies = tech.into_values().collect();
    result.folders.sort_unstable();
    // Acotar el IPC y el trabajo de la vista sin alterar los totales.
    for list in [
        &mut result.folders,
        &mut result.tests,
        &mut result.manifests,
        &mut result.lockfiles,
        &mut result.configs,
    ] {
        if list.len() > 256 {
            list.truncate(256);
            result.limited = true;
        }
    }
    while result.services.len() > 256 {
        result.services.pop_last();
        result.limited = true;
    }
    crate::budget::checkpoint(cancel)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, sync::atomic::Ordering};

    #[test]
    fn local_ecosystems_report_manifest_evidence_without_running_scripts() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("registry.sqlite3")).unwrap();
        let root = dir.path().join("fixture");
        fs::create_dir(&root).unwrap();
        for (name, content) in [
            (
                "package.json",
                r#"{"dependencies":{"vue":"3","react":"18","vite":"6","express":"5","@angular/core":"19"},"scripts":{"test":"never-run"}}"#,
            ),
            (
                "composer.json",
                r#"{"require":{"laravel/framework":"^11"}}"#,
            ),
            ("Cargo.toml", "[dependencies]\ntauri = '2'"),
            ("requirements.txt", "Django==5.1\nFlask==3.1"),
            ("compose.yaml", "services:\n  db:\n    image: postgres:16\n"),
            ("Package.swift", ""),
            ("AppTest.java", ""),
            ("main.c", ""),
            ("main.cpp", ""),
            ("index.html", ""),
            ("style.css", ""),
            ("app.js", ""),
            ("yarn.lock", ""),
            ("vite.config.ts", ""),
        ] {
            fs::write(root.join(name), content).unwrap();
        }
        #[cfg(unix)]
        let root = root.canonicalize().unwrap();
        let id = store
            .add_project("Fixture".into(), root.to_str().unwrap().into())
            .unwrap()[0]
            .id;
        let result = Detector::default()
            .detect(&store, id, &[], &AtomicBool::new(false))
            .unwrap();
        for language in [
            "Java",
            "C",
            "C++",
            "Swift",
            "Rust",
            "PHP",
            "Python",
            "HTML",
            "CSS",
            "JavaScript",
        ] {
            assert!(result.languages.contains(language), "{language}");
        }
        for name in [
            "Tauri", "React", "Vite", "Vue", "Angular", "Express", "Node.js", "Docker", "Laravel",
            "Django", "Flask",
        ] {
            assert!(
                result
                    .technologies
                    .iter()
                    .any(|t| t.name == name && t.confirmed && !t.evidence.is_empty()),
                "{name}"
            );
        }
        assert_eq!(result.tests, ["AppTest.java"]);
        assert_eq!(result.lockfiles, ["yarn.lock"]);
        assert!(result.managers.contains("Yarn"));
        assert!(result.services.contains("db"));
        assert!(result.databases.contains("PostgreSQL"));
    }

    #[test]
    fn nested_package_and_cancelled_root_switch() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("registry.sqlite3")).unwrap();
        let root = dir.path().join("sample");
        let child = root.join("packages/ui");
        fs::create_dir_all(&child).unwrap();
        for folder in [&root, &child] {
            fs::write(folder.join("package.json"), r#"{"name":"fixture"}"#).unwrap();
        }
        #[cfg(unix)]
        let root = root.canonicalize().unwrap();
        let path = root.to_str().unwrap();
        let id = store.add_project("Root".into(), path.into()).unwrap()[0].id;
        let other = store
            .add_project("UI".into(), format!("{path}/packages/ui"))
            .unwrap()[0]
            .id;
        let mut detector = Detector::default();
        let flag = AtomicBool::new(false);
        assert!(detector.detect(&store, id, &[], &flag).unwrap().monorepo);
        flag.store(true, Ordering::Relaxed);
        assert_eq!(
            detector.detect(&store, other, &[], &flag).unwrap_err(),
            "cancelled"
        );
        flag.store(false, Ordering::Relaxed);
        assert_eq!(detector.detect(&store, id, &[], &flag).unwrap().reused, 2);
        #[cfg(unix)]
        {
            let distinct = store
                .add_project("Distinct".into(), format!("{path} "))
                .unwrap()[0]
                .id;
            assert!(detector.detect(&store, distinct, &[], &flag).is_err());
        }
    }

    #[test]
    fn registered_multilanguage_project_reuses_only_unchanged_evidence() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("registry.sqlite3")).unwrap();
        let root = dir.path().join("sample");
        fs::create_dir_all(root.join("apps/web")).unwrap();
        fs::create_dir_all(root.join("apps/api")).unwrap();
        fs::write(
            root.join("apps/api/Cargo.toml"),
            "[package]\nname='api'\nversion='1.0.0'",
        )
        .unwrap();
        fs::write(root.join("apps/api/main.rs"), "fn main() {}").unwrap();
        let package = root.join("apps/web/package.json");
        fs::write(
            &package,
            r#"{"dependencies":{"react":"^18.0.0"},"scripts":{"test":"never-run"}}"#,
        )
        .unwrap();
        fs::write(root.join("apps/web/index.js"), "").unwrap();
        #[cfg(unix)]
        let root = root.canonicalize().unwrap();
        let path = root.to_str().unwrap().to_string();
        let id = store.add_project("Sample".into(), path.clone()).unwrap()[0].id;
        let mut detector = Detector::default();
        let flag = AtomicBool::new(false);
        let first = detector.detect(&store, id, &[], &flag).unwrap();
        assert!(
            first.monorepo
                && first.languages.contains("Rust")
                && first.languages.contains("JavaScript")
        );
        assert_eq!(first.file_count, 4);
        assert_eq!(first.reused, 0);
        let react = first
            .technologies
            .iter()
            .find(|t| t.name == "React")
            .unwrap();
        assert!(react.confirmed);
        assert_eq!(react.evidence, ["apps/web/package.json"]);
        assert_eq!(detector.detect(&store, id, &[], &flag).unwrap().reused, 4);
        fs::write(&package, "{}").unwrap();
        let next = detector.detect(&store, id, &[], &flag).unwrap();
        assert!(!next.technologies.iter().any(|t| t.name == "React"));
        let other = store
            .add_project("Other".into(), format!("{path}/apps"))
            .unwrap()[0]
            .id;
        assert!(store
            .update_project(other, "Other".into(), path.clone())
            .is_err());
        assert!(store
            .update_project(id, "Bad".into(), "../".into())
            .is_err());
        assert_eq!(
            store
                .update_project(id, "Web".into(), format!("{path}/apps/web"))
                .unwrap()[1]
                .id,
            id
        );
        let moved = detector.detect(&store, id, &[], &flag).unwrap();
        assert_eq!((moved.file_count, moved.reused), (2, 0));
        store.remove_project(id).unwrap();
        assert!(detector.detect(&store, id, &[], &flag).is_err());
        assert_eq!(fs::read_to_string(package).unwrap(), "{}");
    }
}
