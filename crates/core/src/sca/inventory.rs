use super::{advisory::satisfies, javascript, manifests, Component, Report};
use std::collections::{BTreeMap, BTreeSet};

const MAX_ENTRIES: usize = 20_000;

pub(crate) fn supports(name: &str) -> bool {
    matches!(
        name,
        "package.json"
            | "package-lock.json"
            | "npm-shrinkwrap.json"
            | "pnpm-lock.yaml"
            | "yarn.lock"
            | "Cargo.toml"
            | "Cargo.lock"
            | "composer.json"
            | "composer.lock"
            | "requirements.txt"
            | "requirements-dev.txt"
            | "requirements-test.txt"
            | "pyproject.toml"
            | "poetry.lock"
            | "uv.lock"
            | "Pipfile.lock"
            | "Package.swift"
            | "Package.resolved"
    )
}

#[derive(Default)]
pub(crate) struct Workspace {
    dirs: BTreeMap<String, Inventory>,
    entries: usize,
    files: usize,
    errors: usize,
}

impl Workspace {
    pub(crate) fn file(&mut self, prefix: &str, name: &str, text: &str) {
        if !supports(name) {
            return;
        }
        self.files += 1;
        if self.files > 2048 || prefix.len() > 4096 || self.entries >= MAX_ENTRIES {
            self.errors += 1;
            return;
        }
        let out = self.dirs.entry(prefix.into()).or_default();
        out.used = self.entries;
        out.invalid = false;
        let ok = match name {
            "package.json"
            | "package-lock.json"
            | "npm-shrinkwrap.json"
            | "pnpm-lock.yaml"
            | "yarn.lock" => javascript::parse(name, text, out),
            _ => manifests::parse(name, text, out),
        };
        self.entries = out.used;
        self.errors += usize::from(!ok || out.invalid);
    }

    pub(crate) fn finish(self, limited: bool) -> Report {
        Report {
            packages: self
                .dirs
                .into_values()
                .flat_map(Inventory::finish)
                .collect(),
            partial: limited || self.errors != 0,
            files: self.files,
            errors: self.errors,
            ..Default::default()
        }
    }
}

#[derive(Default)]
pub(super) struct Inventory {
    packages: BTreeMap<(String, String), Package>,
    pub(super) npm_manifest: bool,
    used: usize,
    invalid: bool,
}

#[derive(Default)]
struct Package {
    requirements: BTreeSet<String>,
    versions: BTreeMap<String, Resolution>,
}

#[derive(Default)]
struct Resolution {
    license: Option<String>,
    candidate: bool,
    requirement: Option<String>,
}

impl Inventory {
    pub(super) fn start_npm_manifest(&mut self) {
        // A lockfile's root snapshot can be stale, regardless of traversal order.
        self.npm_manifest = true;
        for ((eco, _), package) in &mut self.packages {
            if eco == "npm" {
                package.requirements.clear();
            }
        }
    }

    fn package(&mut self, eco: &str, name: &str) -> Option<&mut Package> {
        if self.used >= MAX_ENTRIES
            || name.is_empty()
            || name.len() > 512
            || name.chars().any(|c| c.is_whitespace() || c.is_control())
            || (eco != "SwiftURL"
                && !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"@/_-.~".contains(&b)))
        {
            self.invalid = true;
            return None;
        }
        self.used += 1;
        let name = match eco {
            "PyPI" => name
                .to_ascii_lowercase()
                .split(['-', '_', '.'])
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join("-"),
            "Packagist" => name.to_ascii_lowercase(),
            _ => name.into(),
        };
        if name.is_empty() {
            self.invalid = true;
            return None;
        }
        Some(self.packages.entry((eco.into(), name)).or_default())
    }

    pub(super) fn declare(&mut self, eco: &str, name: &str, req: &str) {
        let req = req.trim();
        if req.is_empty()
            || req.len() > 512
            || !req
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" ._+-*^~<>=!,|".contains(&b))
        {
            self.invalid = true;
            return;
        }
        if let Some(pkg) = self.package(eco, name) {
            // Bound the requirement × version matching cost per package.
            if pkg.requirements.len() >= 16 {
                self.invalid = true;
            } else {
                pkg.requirements.insert(req.into());
            }
        }
    }

    pub(super) fn lock(&mut self, eco: &str, name: &str, version: &str, license: Option<&str>) {
        self.resolution(eco, name, version, license, true);
    }

    pub(super) fn resolution(
        &mut self,
        eco: &str,
        name: &str,
        version: &str,
        license: Option<&str>,
        candidate: bool,
    ) {
        if version.is_empty()
            || version.len() > 256
            || !version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._+-!".contains(&b))
        {
            self.invalid = true;
            return;
        }
        let license =
            license.filter(|l| !l.is_empty() && l.len() <= 256 && !l.chars().any(char::is_control));
        if let Some(pkg) = self.package(eco, name) {
            let row = pkg.versions.entry(version.into()).or_default();
            row.candidate |= candidate;
            if row.license.is_none() {
                row.license = license.map(str::to_owned);
            }
        }
    }

    pub(super) fn finish(self) -> Vec<Component> {
        let mut rows = Vec::new();
        for ((ecosystem, name), mut pkg) in self.packages {
            let base = || Component {
                ecosystem: ecosystem.clone(),
                name: name.clone(),
                ..Default::default()
            };
            for req in pkg.requirements {
                let pin = exact(&ecosystem, &req);
                let mut matches = pkg.versions.iter_mut().filter(|(v, r)| {
                    r.candidate && (pin == Some(v.as_str()) || compatible(&ecosystem, v, &req))
                });
                // A range alone cannot select between multiple compatible lock entries.
                if let Some((_, row)) = matches.next() {
                    if matches.next().is_none() {
                        row.requirement.get_or_insert(req);
                        continue;
                    }
                }
                rows.push(Component {
                    direct: true,
                    version: pin.map(str::to_owned),
                    requirement: Some(req),
                    ..base()
                });
            }
            for (version, row) in pkg.versions {
                rows.push(Component {
                    version: Some(version),
                    direct: row.requirement.is_some(),
                    requirement: row.requirement,
                    license: row.license,
                    ..base()
                });
            }
        }
        rows
    }
}

fn compatible(eco: &str, version: &str, req: &str) -> bool {
    if eco == "PyPI" && req.starts_with('^') {
        // Poetry caret constraints are not PEP 440 specifiers.
        return semver::VersionReq::parse(req)
            .is_ok_and(|r| semver::Version::parse(version).is_ok_and(|v| r.matches(&v)));
    }
    satisfies(eco, version, req) == Some(true)
}

fn exact<'a>(eco: &str, req: &'a str) -> Option<&'a str> {
    let value = match eco {
        "PyPI" => req.strip_prefix("==")?,
        "crates.io" | "SwiftURL" => req.strip_prefix('=')?,
        _ => req.strip_prefix('=').unwrap_or(req),
    }
    .trim();
    if value.len() > 256 {
        return None;
    }
    match eco {
        "PyPI" | "Packagist" => {
            let n = value.strip_prefix('v').unwrap_or(value);
            (n.starts_with(|c: char| c.is_ascii_digit())
                && n.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._+-!".contains(&b)))
            .then_some(value)
        }
        _ => semver::Version::parse(value.strip_prefix('v').unwrap_or(value))
            .ok()
            .map(|_| value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_and_ecosystem_isolation() {
        let mut ws = Workspace::default();
        ws.file("app", "package.json", r#"{"dependencies":{"demo":"^1"}}"#);
        ws.file("other", "yarn.lock", "demo@^1:\n  version \"1.0.0\"");
        ws.file("app", "requirements.txt", "Demo==1.0.0");
        ws.file("app", "ignored", "");
        let report = ws.finish(false);
        assert_eq!((report.files, report.errors, report.partial), (3, 0, false));
        assert_eq!(report.packages.len(), 3);
        assert!(report
            .packages
            .iter()
            .any(|c| c.ecosystem == "npm" && !c.direct && c.version.is_some()));
        assert!(report
            .packages
            .iter()
            .any(|c| c.ecosystem == "npm" && c.direct && c.version.is_none()));
    }

    #[test]
    fn npm_manifest_overrides_stale_snapshot_in_either_order() {
        let files = [
            ("package.json", r#"{"dependencies":{"demo":"^2"}}"#),
            (
                "package-lock.json",
                r#"{"lockfileVersion":3,"packages":{"":{"dependencies":{"demo":"^1"}},"node_modules/demo":{"version":"1.0.0"}}}"#,
            ),
        ];
        for order in [files, [files[1], files[0]]] {
            let mut ws = Workspace::default();
            for (name, text) in order {
                ws.file("", name, text);
            }
            let rows = ws.finish(false).packages;
            assert_eq!(rows.len(), 2);
            assert!(rows.iter().all(|r| r.direct == r.version.is_none()));
        }
    }

    #[test]
    fn nested_npm_is_not_a_root_resolution() {
        let mut ws = Workspace::default();
        ws.file("", "package-lock.json", r#"{"lockfileVersion":3,"packages":{"node_modules/a/node_modules/demo":{"version":"1.1.0"},"node_modules/demo":{"version":"1.0.0"}}}"#);
        ws.file("", "package.json", r#"{"dependencies":{"demo":"^1"}}"#);
        let rows = ws.finish(false).packages;
        assert_eq!(rows.len(), 2);
        assert!(rows
            .iter()
            .any(|c| c.direct && c.version.as_deref() == Some("1.0.0")));
    }

    #[test]
    fn incompatible_ambiguous_and_unpinned() {
        let mut inv = Inventory::default();
        inv.declare("crates.io", "one", "1.2.3");
        inv.lock("crates.io", "one", "2.0.0", None);
        inv.declare("PyPI", "Some__package", ">=1");
        inv.lock("PyPI", "some.package", "1.0", None);
        inv.lock("PyPI", "some-package", "2.0", None);
        let rows = inv.finish();
        assert_eq!(rows.len(), 5);
        assert!(rows.iter().all(|c| c.direct == c.version.is_none()));
    }

    #[test]
    fn incomplete_and_bounded() {
        let mut ws = Workspace::default();
        ws.file("", "requirements.txt", "good==1.0\n-r bad.txt");
        ws.file("", "Cargo.toml", "[");
        ws.entries = MAX_ENTRIES;
        ws.file("", "requirements-dev.txt", "other");
        let report = ws.finish(false);
        assert_eq!((report.errors, report.packages.len()), (3, 1));
        assert!(report.partial);
        assert!(Workspace::default().finish(true).partial);
    }
}
