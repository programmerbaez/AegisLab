use super::Inventory;
use serde_json::Value;

pub(super) fn parse(name: &str, text: &str, out: &mut Inventory) -> bool {
    if text.len() > 4 * 1024 * 1024 || text.contains('\0') {
        return false;
    }
    let text = text.trim_start_matches('\u{feff}');
    match name {
        "package.json" | "package-lock.json" | "npm-shrinkwrap.json" => {
            let Ok(Value::Object(root)) = serde_json::from_str(text) else {
                return false;
            };
            if name == "package.json" {
                out.start_npm_manifest();
                declarations(&root, out)
            } else {
                npm_lock(&root, out)
            }
        }
        "pnpm-lock.yaml" => pnpm(text, out),
        "yarn.lock" => yarn(text, out),
        _ => false,
    }
}

type Object = serde_json::Map<String, Value>;

fn valid_name(name: &str) -> bool {
    fn part(s: &str) -> bool {
        !s.is_empty()
            && !s.starts_with('.')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
    }
    name.len() <= 214
        && match name.strip_prefix('@') {
            Some(s) => s
                .split_once('/')
                .is_some_and(|(scope, pkg)| part(scope) && part(pkg)),
            None => part(name),
        }
}

fn valid_version(s: &str) -> bool {
    s.len() <= 256 && semver::Version::parse(s.strip_prefix('v').unwrap_or(s)).is_ok()
}

fn declarations(root: &Object, out: &mut Inventory) -> bool {
    let mut ok = true;
    for key in [
        "dependencies",
        "devDependencies",
        "optionalDependencies",
        "peerDependencies",
    ] {
        let Some(entries) = root.get(key) else {
            continue;
        };
        let Some(entries) = entries.as_object() else {
            ok = false;
            continue;
        };
        for (name, spec) in entries {
            let Some(spec) = spec.as_str() else {
                ok = false;
                continue;
            };
            if valid_name(name)
                && spec.len() <= 512
                && !spec.trim().is_empty()
                && spec
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b" .-*+^~<>=|".contains(&b))
            {
                out.declare("npm", name, spec);
            } else {
                ok = false;
            }
        }
    }
    ok
}

fn record(
    out: &mut Inventory,
    name: &str,
    version: &str,
    license: Option<&str>,
    candidate: bool,
) -> bool {
    if !valid_name(name) || !valid_version(version) {
        return false;
    }
    let safe = license.filter(|s| {
        !s.trim().is_empty()
            && s.len() <= 256
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" .-+()".contains(&b))
    });
    out.resolution("npm", name, version, safe, candidate);
    safe == license
}

fn npm_lock(root: &Object, out: &mut Inventory) -> bool {
    match root.get("lockfileVersion").and_then(Value::as_u64) {
        Some(1) => root
            .get("dependencies")
            .is_some_and(|deps| npm_entries(deps, true, true, out)),
        Some(2 | 3) => root
            .get("packages")
            .is_some_and(|deps| npm_entries(deps, false, true, out)),
        _ => false,
    }
}

fn npm_entries(entries: &Value, legacy: bool, root: bool, out: &mut Inventory) -> bool {
    let Some(entries) = entries.as_object() else {
        return false;
    };
    let mut ok = true;
    for (path, entry) in entries {
        let Some(entry) = entry.as_object() else {
            ok = false;
            continue;
        };
        let name = if legacy {
            if let Some(children) = entry.get("dependencies") {
                ok &= npm_entries(children, true, false, out);
            }
            path.as_str()
        } else {
            if path.is_empty() {
                if !out.npm_manifest {
                    ok &= declarations(entry, out);
                }
                continue;
            }
            if entry.get("link") == Some(&Value::Bool(true)) {
                ok = false;
                continue;
            }
            let Some(pkg) = path
                .rsplit_once("/node_modules/")
                .map(|(_, p)| p)
                .or_else(|| path.strip_prefix("node_modules/"))
            else {
                ok = false;
                continue;
            };
            entry.get("name").and_then(Value::as_str).unwrap_or(pkg)
        };
        let version = entry
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or_default();
        ok &= record(
            out,
            name,
            version,
            entry.get("license").and_then(Value::as_str),
            root && !path.contains("/node_modules/"),
        );
    }
    ok
}

// Only read flat scalars at known indentation levels. Never expand YAML aliases,
// follow references, or retain resolution URLs, checksums or registry metadata.
fn scalar(s: &str) -> &str {
    let s = s.trim();
    for quote in ['\'', '"'] {
        if let Some(inner) = s.strip_prefix(quote).and_then(|s| s.strip_suffix(quote)) {
            return inner;
        }
    }
    s
}

fn pnpm_key(key: &str) -> Option<(&str, &str)> {
    let key = scalar(key);
    let key = key.strip_prefix('/').unwrap_or(key).split('(').next()?;
    let start = if key.starts_with('@') {
        key.find('/')? + 1
    } else {
        0
    };
    let name_end = start + key[start..].find(['@', '/'])?;
    let (name, version) = (&key[..name_end], &key[name_end + 1..]);
    Some((name, version.split('_').next()?))
}

fn pnpm(text: &str, out: &mut Inventory) -> bool {
    let (mut supported, mut seen, mut packages, mut ok) = (false, false, false, true);
    let mut pending = None;
    for line in text.lines() {
        if line.len() > 32 * 1024 || line.contains('\t') {
            return false;
        }
        let line = line.trim_end();
        if line.is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if !line.starts_with("    ") {
            if let Some((name, version, license)) = pending.take() {
                ok &= record(out, name, version, license, true);
            }
        }
        if !line.starts_with(' ') {
            let Some((key, value)) = line.split_once(':') else {
                return false;
            };
            packages = key == "packages";
            match key {
                "lockfileVersion" => {
                    supported = matches!(scalar(value).split('.').next(), Some("5" | "6" | "9"))
                }
                "packages" => {
                    ok &= !seen && matches!(value.trim(), "" | "{}");
                    seen = true;
                }
                _ => {}
            }
        } else if packages {
            if let Some(license) = line.strip_prefix("    license: ") {
                if let Some((_, _, l)) = &mut pending {
                    *l = Some(scalar(license));
                }
            } else if !line.starts_with("    ") {
                let key = line
                    .strip_prefix("  ")
                    .and_then(|s| s.strip_suffix(':').or_else(|| s.strip_suffix(": {}")));
                pending = key.and_then(pnpm_key).map(|(n, v)| (n, v, None));
                ok &= pending.is_some();
            } else if pending.is_none() {
                ok = false;
            }
        }
    }
    if let Some((name, version, license)) = pending {
        ok &= record(out, name, version, license, true);
    }
    ok && supported && seen
}

fn yarn_name(header: &str) -> Option<&str> {
    let mut name = None;
    for selector in scalar(header).split(',') {
        let selector = selector.trim().trim_matches('"');
        let start = usize::from(selector.starts_with('@'));
        let pos = selector[start..].find('@')? + start;
        let pkg = &selector[..pos];
        let spec = &selector[pos + 1..];
        let spec = spec.strip_prefix("npm:").unwrap_or(spec);
        if !valid_name(pkg)
            || spec.is_empty()
            || spec.contains([':', '/', '@'])
            || name.is_some_and(|n| n != pkg)
        {
            return None;
        }
        name = Some(pkg);
    }
    name
}

fn yarn(text: &str, out: &mut Inventory) -> bool {
    let (mut seen, mut skip, mut ok) = (false, false, true);
    let (mut pkg, mut version, mut license) = (None, None, None);
    for line in text.lines().chain(std::iter::once("__metadata:")) {
        if line.len() > 32 * 1024 || line.contains('\t') {
            return false;
        }
        let line = line.trim_end();
        if line.is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') {
            if let Some(name) = pkg.take() {
                ok &= record(out, name, version.unwrap_or_default(), license, true);
            }
            version = None;
            license = None;
            let Some(header) = line.strip_suffix(':') else {
                return false;
            };
            skip = header == "__metadata" || scalar(header).ends_with("@workspace:.");
            if !skip {
                pkg = yarn_name(header);
                seen = true;
                ok &= pkg.is_some();
            }
        } else if !skip {
            if let Some(v) = line
                .strip_prefix("  version ")
                .or_else(|| line.strip_prefix("  version: "))
            {
                ok &= version.replace(scalar(v)).is_none();
            } else if let Some(l) = line
                .strip_prefix("  license ")
                .or_else(|| line.strip_prefix("  license: "))
            {
                license = Some(scalar(l));
            } else if pkg.is_none() || !line.starts_with("  ") {
                ok = false;
            }
        }
    }
    ok && seen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_and_nested_npm_lock_versions() {
        for (version, entries) in [
            (
                1,
                r#""dependencies":{"@org/a":{"version":"1.0.0","license":"MIT","dependencies":{"b":{"version":"2.0.0"}}},"b":{"version":"3.0.0"}}"#,
            ),
            (
                2,
                r#""packages":{"":{},"node_modules/@org/a":{"version":"1.0.0","license":"MIT"},"node_modules/@org/a/node_modules/b":{"version":"2.0.0"},"node_modules/b":{"version":"3.0.0"}}"#,
            ),
            (
                3,
                r#""packages":{"node_modules/@org/a":{"version":"1.0.0","license":"MIT"},"node_modules/@org/a/node_modules/b":{"version":"2.0.0"},"node_modules/b":{"version":"3.0.0"}}"#,
            ),
        ] {
            let mut out = Inventory::default();
            assert!(parse(
                "package.json",
                r#"{"devDependencies":{"@org/a":"^1"}}"#,
                &mut out
            ));
            assert!(parse(
                "package-lock.json",
                &format!(r#"{{"lockfileVersion":{version},{entries}}}"#),
                &mut out
            ));
            let rows = out.finish();
            assert_eq!(rows.len(), 3);
            assert!(rows.iter().any(|r| r.name == "@org/a"
                && r.direct
                && r.requirement.as_deref() == Some("^1")
                && r.license.as_deref() == Some("MIT")));
            for v in ["2.0.0", "3.0.0"] {
                assert!(rows
                    .iter()
                    .any(|r| r.name == "b" && !r.direct && r.version.as_deref() == Some(v)));
            }
        }
    }

    #[test]
    fn pnpm_and_yarn_generations() {
        for (file, text) in [
            ("pnpm-lock.yaml", "lockfileVersion: 5.4\npackages:\n  /@org/a/1.2.3_peer@1.0.0:\n    dev: false\n"),
            ("pnpm-lock.yaml", "lockfileVersion: '6.0'\npackages:\n  /@org/a@1.2.3(peer@1.0.0): {}\n"),
            ("pnpm-lock.yaml", "lockfileVersion: '9.0'\npackages:\n  '@org/a@1.2.3':\n    resolution: {integrity: abc}\nsnapshots:\n  '@org/a@1.2.3': {}\n"),
            ("yarn.lock", "# yarn lockfile v1\n\"@org/a@^1\", \"@org/a@~1.2\":\n  version \"1.2.3\"\n  resolved \"https://example.invalid/a\"\n"),
            ("yarn.lock", "__metadata:\n  version: 8\n\"root@workspace:.\":\n  version: 0.0.0-use.local\n\"@org/a@npm:^1, @org/a@npm:~1.2\":\n  version: 1.2.3\n"),
        ] {
            let mut out = Inventory::default();
            assert!(parse(file, text, &mut out), "{text}");
            let rows = out.finish();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].name, "@org/a");
            assert_eq!(rows[0].version.as_deref(), Some("1.2.3"));
        }
    }

    #[test]
    fn partial_or_unsafe_inputs() {
        for (file, text) in [
            (
                "package.json",
                r#"{"dependencies":{"bad":"https://user:pass@example.invalid/"}}"#,
            ),
            (
                "package-lock.json",
                r#"{"lockfileVersion":4,"packages":{}}"#,
            ),
            ("package-lock.json", "{"),
            ("pnpm-lock.yaml", "lockfileVersion: 9\npackages: *alias"),
            (
                "yarn.lock",
                "bad@^1:\n  dependencies:\n    version \"1.2.3\"",
            ),
        ] {
            let mut out = Inventory::default();
            assert!(!parse(file, text, &mut out));
            assert!(out.finish().is_empty());
        }
    }
}
