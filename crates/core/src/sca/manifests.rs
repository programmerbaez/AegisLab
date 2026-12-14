use super::Inventory;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

const CARGO: &str = "crates.io";
const PHP: &str = "Packagist";
const PY: &str = "PyPI";
const SWIFT: &str = "SwiftURL";

// Keep usable entries even when another section is malformed or unsupported.
pub(super) fn parse(name: &str, text: &str, out: &mut Inventory) -> bool {
    if text.len() > 4 * 1024 * 1024 || text.contains('\0') {
        return false;
    }
    let text = text.trim_start_matches('\u{feff}');
    let doc = match name {
        "requirements.txt" | "requirements-dev.txt" | "requirements-test.txt" => {
            return requirements(text, out);
        }
        "Package.swift" => return swift(text, out),
        "Cargo.toml" | "Cargo.lock" | "pyproject.toml" | "poetry.lock" | "uv.lock" => {
            // Bound dotted-key depth before building or recursively visiting TOML tables.
            if text
                .lines()
                .any(|line| line.bytes().filter(|b| *b == b'.').count() > 256)
            {
                return false;
            }
            toml::from_str::<toml::Table>(text)
                .ok()
                .and_then(|t| serde_json::to_value(t).ok())
        }
        "composer.json" | "composer.lock" | "Pipfile.lock" | "Package.resolved" => {
            serde_json::from_str(text).ok()
        }
        _ => return false,
    };
    let Some(doc @ Value::Object(_)) = doc else {
        return false;
    };
    match name {
        "Cargo.toml" => {
            // The workspace table is a catalog, not a dependency declaration.
            let ok = cargo(&doc, out);
            ok & map(doc.get("target"), |_, target| {
                target.is_object() && cargo(target, out)
            })
        }
        "Cargo.lock" => locked(doc.get("package"), CARGO, out),
        "composer.json" => {
            let mut ok = true;
            for key in ["require", "require-dev"] {
                ok &= map(doc.get(key), |name, spec| {
                    let Some(req) = spec.as_str() else {
                        return false;
                    };
                    // PHP and platform extensions are not Packagist packages.
                    if name.contains('/') {
                        out.declare(PHP, name, req);
                    }
                    true
                });
            }
            ok
        }
        "composer.lock" => {
            locked(doc.get("packages"), PHP, out)
                & doc
                    .get("packages-dev")
                    .is_none_or(|v| locked(Some(v), PHP, out))
        }
        "pyproject.toml" => pyproject(&doc, out),
        "poetry.lock" | "uv.lock" => locked(doc.get("package"), PY, out),
        "Pipfile.lock" => pipfile(&doc, out),
        "Package.resolved" => resolved(&doc, out),
        _ => false,
    }
}

fn map(section: Option<&Value>, mut visit: impl FnMut(&str, &Value) -> bool) -> bool {
    match section {
        None => true,
        Some(Value::Object(entries)) => entries.iter().fold(true, |ok, (k, v)| ok & visit(k, v)),
        _ => false,
    }
}

fn field<'a>(item: &'a Value, key: &str) -> Option<&'a str> {
    item.get(key)?.as_str().filter(|s| !s.trim().is_empty())
}

fn locked(section: Option<&Value>, eco: &str, out: &mut Inventory) -> bool {
    let Some(items) = section.and_then(Value::as_array) else {
        return false;
    };
    let mut ok = true;
    for item in items {
        let (Some(name), Some(version)) = (field(item, "name"), field(item, "version")) else {
            ok = false;
            continue;
        };
        if eco == CARGO {
            // Path/workspace crates have no registry identity.
            match field(item, "source") {
                None => continue,
                Some(
                    "registry+https://github.com/rust-lang/crates.io-index"
                    | "sparse+https://index.crates.io/",
                ) => (),
                _ => {
                    ok = false;
                    continue;
                }
            }
        }
        if eco == PY
            && item.get("source").is_some()
            && item["source"].get("registry").is_none()
            && item["source"]["type"] != "legacy"
        {
            ok &=
                item["source"].get("editable").is_some() || item["source"].get("virtual").is_some();
            continue;
        }
        let license = field(item, "license").or_else(|| item["license"].get(0)?.as_str());
        out.lock(eco, name, version, license);
    }
    ok
}

fn cargo(doc: &Value, out: &mut Inventory) -> bool {
    let mut ok = true;
    for key in [
        "dependencies",
        "dev-dependencies",
        "build-dependencies",
        "dev_dependencies",
        "build_dependencies",
    ] {
        ok &= map(doc.get(key), |alias, spec| {
            if ["git", "path", "registry", "registry-index"]
                .iter()
                .any(|key| spec.get(*key).is_some())
            {
                return false;
            }
            let name = field(spec, "package").unwrap_or(alias);
            if spec["workspace"] == true {
                // Inherited aliases can point at a different crate or a local path.
                return false;
            }
            let Some(req) = spec.as_str().or_else(|| field(spec, "version")) else {
                return false;
            };
            out.declare(CARGO, name, req);
            true
        });
    }
    ok
}

fn requirement(line: &str, out: &mut Inventory) -> bool {
    static SPEC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([A-Za-z0-9](?:[A-Za-z0-9._-]*[A-Za-z0-9])?)\s*(?:\[[\w., -]+\])?\s*(.*)$")
            .unwrap()
    });
    static VERSION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:===|==|~=|!=|>=|<=|>|<)\s*[a-zA-Z0-9*][a-zA-Z0-9.*+!_-]*$").unwrap()
    });
    let Some(caps) = SPEC.captures(line.split(';').next().unwrap_or("").trim()) else {
        return false;
    };
    let req = caps[2].trim();
    let req = req
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(req)
        .trim();
    if !req.is_empty() && !req.split(',').all(|s| VERSION.is_match(s.trim())) {
        return false;
    }
    out.declare(PY, &caps[1], if req.is_empty() { "*" } else { req });
    true
}

fn requirements(text: &str, out: &mut Inventory) -> bool {
    let mut ok = true;
    let mut pending = String::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if let Some(prefix) = line.strip_suffix('\\') {
            pending.push_str(prefix);
            continue;
        }
        pending.push_str(line);
        let spec = pending.split("--hash=").next().unwrap_or("").trim();
        if !spec.is_empty() {
            ok &= requirement(spec, out);
        }
        pending.clear();
    }
    ok && pending.is_empty()
}

fn pygroup(items: &Value, out: &mut Inventory) -> bool {
    let Some(items) = items.as_array() else {
        return false;
    };
    items.iter().fold(true, |ok, item| {
        ok & (field(item, "include-group").is_some()
            || item.as_str().is_some_and(|s| requirement(s, out)))
    })
}

fn poetry(group: &Value, out: &mut Inventory) -> bool {
    if !group.is_object() {
        return false;
    }
    let mut ok = true;
    for key in ["dependencies", "dev-dependencies"] {
        ok &= map(group.get(key), |name, spec| {
            if name.eq_ignore_ascii_case("python") {
                return true;
            }
            let specs = spec
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_else(|| std::slice::from_ref(spec));
            let mut valid = !specs.is_empty();
            for spec in specs {
                if let Some(req) = spec.as_str().or_else(|| field(spec, "version")) {
                    out.declare(PY, name, req);
                } else {
                    valid = false;
                }
            }
            valid
        });
    }
    ok
}

fn pyproject(doc: &Value, out: &mut Inventory) -> bool {
    let mut ok = true;
    if let Some(project) = doc.get("project") {
        ok &= project.is_object();
        if let Some(deps) = project.get("dependencies") {
            ok &= pygroup(deps, out)
        }
        ok &= map(project.get("optional-dependencies"), |_, items| {
            pygroup(items, out)
        });
    }
    ok &= map(doc.get("dependency-groups"), |_, items| pygroup(items, out));
    if let Some(tool) = doc.get("tool") {
        if let Some(p) = tool.get("poetry") {
            ok &= poetry(p, out);
            ok &= map(p.get("group"), |_, g| poetry(g, out));
        }
        if let Some(dev) = tool["uv"].get("dev-dependencies") {
            ok &= pygroup(dev, out);
        }
    }
    if let Some(build) = doc["build-system"].get("requires") {
        ok &= pygroup(build, out)
    }
    ok
}

fn pipfile(doc: &Value, out: &mut Inventory) -> bool {
    let mut found = false;
    let ok = map(Some(doc), |group, entries| {
        if group == "_meta" {
            return true;
        }
        found = true;
        map(Some(entries), |name, spec| {
            let Some(version) = field(spec, "version").and_then(|s| s.strip_prefix("==")) else {
                return false;
            };
            if version.is_empty() || version.contains(['*', ',', '=']) {
                return false;
            }
            out.lock(PY, name, version, field(spec, "license"));
            true
        })
    });
    ok && found
}

fn url(raw: &str) -> Option<&str> {
    let raw = raw.trim_end_matches('/');
    let raw = raw.strip_suffix(".git").unwrap_or(raw);
    let (host, path) = raw.strip_prefix("https://")?.split_once('/')?;
    (!host.is_empty()
        && !path.is_empty()
        && !raw.contains(['@', '?', '#', '\\'])
        && !raw.chars().any(char::is_whitespace))
    .then_some(raw)
}

fn resolved(doc: &Value, out: &mut Inventory) -> bool {
    let Some(pins) = doc
        .get("pins")
        .or_else(|| doc["object"].get("pins"))
        .and_then(Value::as_array)
    else {
        return false;
    };
    let mut ok = true;
    for pin in pins {
        let repo = field(pin, "location")
            .or_else(|| field(pin, "repositoryURL"))
            .and_then(url);
        if let (Some(repo), Some(version)) = (repo, field(&pin["state"], "version")) {
            out.lock(SWIFT, repo, version, None);
        } else {
            ok = false
        }
    }
    ok
}

fn swift(text: &str, out: &mut Inventory) -> bool {
    // Tokenize strings and comments first: never treat their contents as calls.
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\])*"|\bPackage\s*\(|\.package\s*\("#)
            .unwrap()
    });
    static ARGS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r#"^\s*(?:name\s*:\s*"[^"]*"\s*,\s*)?url\s*:\s*"([^"]+)"\s*,\s*(?:(from|exact)\s*:\s*|\.(exact|upToNextMajor|upToNextMinor)\s*\(\s*(?:from\s*:\s*)?)"([0-9][0-9A-Za-z.+-]*)"\s*\)"#
    ).unwrap()
    });
    let mut package = false;
    let mut ok = true;
    for token in TOKEN.find_iter(text) {
        if token.as_str().starts_with("Package") {
            package = true
        }
        if !token.as_str().starts_with(".package") {
            continue;
        }
        let Some(args) = ARGS.captures(&text[token.end()..]) else {
            ok = false;
            continue;
        };
        let Some(repo) = url(&args[1]) else {
            ok = false;
            continue;
        };
        let kind = args.get(2).or_else(|| args.get(3)).unwrap().as_str();
        let prefix = match kind {
            "exact" => "=",
            "upToNextMinor" => "~",
            _ => "^",
        };
        out.declare(SWIFT, repo, &format!("{prefix}{}", &args[4]));
    }
    package && ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unused_workspace_catalog_does_not_declare_a_dependency() {
        let mut out = Inventory::default();
        assert!(parse(
            "Cargo.toml",
            "[workspace.dependencies]\nunused = '1'",
            &mut out
        ));
        assert!(!parse(
            "Cargo.toml",
            "[dependencies]\nalias = { workspace = true }",
            &mut out
        ));
        assert!(out.finish().is_empty());
    }

    #[test]
    fn cargo_alias_and_multiple_resolutions() {
        let mut out = Inventory::default();
        assert!(parse(
            "Cargo.toml",
            r#"
            [target.'cfg(unix)'.build-dependencies]
            renamed = { package = "widgets", version = "^1" }
        "#,
            &mut out
        ));
        assert!(parse(
            "Cargo.lock",
            r#"
            [[package]]
            name = "app"
            version = "0.1.0"
            [[package]]
            name = "widgets"
            version = "1.2.3"
            source = "registry+https://github.com/rust-lang/crates.io-index"
            [[package]]
            name = "widgets"
            version = "2.0.0"
            source = "registry+https://github.com/rust-lang/crates.io-index"
        "#,
            &mut out
        ));
        let items = out.finish();
        assert_eq!(items.len(), 2);
        assert!(items.iter().any(|c| c.name == "widgets"
            && c.direct
            && c.requirement.as_deref() == Some("^1")
            && c.version.as_deref() == Some("1.2.3")));
        assert!(items.iter().any(|c| c.version.as_deref() == Some("2.0.0")));
    }

    #[test]
    fn composer_platform_and_dev_license() {
        let mut out = Inventory::default();
        assert!(parse(
            "composer.json",
            r#"{"require":{"php":"^8","ext-json":"*"},"require-dev":{"org/lib":"^2"}}"#,
            &mut out
        ));
        assert!(parse(
            "composer.lock",
            r#"{"packages":[],"packages-dev":[{"name":"org/lib","version":"2.1.0","license":["MIT"]}]}"#,
            &mut out
        ));
        let items = out.finish();
        assert_eq!(items.len(), 1);
        assert!(items[0].direct);
        assert_eq!(items[0].license.as_deref(), Some("MIT"));
    }

    #[test]
    fn python_groups_and_locks() {
        let mut out = Inventory::default();
        assert!(parse(
            "requirements.txt",
            "httpx[http2]==0.27.0 ; python_version >= '3.8' # pinned\n",
            &mut out
        ));
        assert!(parse(
            "pyproject.toml",
            r#"
            [project.optional-dependencies]
            test = ["pytest>=7"]
            [tool.poetry.group.dev.dependencies]
            ruff = { version = "^0.8" }
            [dependency-groups]
            docs = ["sphinx"]
        "#,
            &mut out
        ));
        assert!(parse(
            "poetry.lock",
            "[[package]]\nname='ruff'\nversion='0.8.1'",
            &mut out
        ));
        assert!(parse("uv.lock","[[package]]\nname='pytest'\nversion='8.1.0'\nsource={ registry='https://pypi.org/simple' }",&mut out));
        assert!(parse(
            "Pipfile.lock",
            r#"{"_meta":{},"develop":{"sphinx":{"version":"==7.2.6"}}}"#,
            &mut out
        ));
        let items = out.finish();
        assert_eq!(items.len(), 4);
        for (name, version) in [
            ("httpx", "0.27.0"),
            ("ruff", "0.8.1"),
            ("pytest", "8.1.0"),
            ("sphinx", "7.2.6"),
        ] {
            assert!(items
                .iter()
                .any(|c| c.name == name && c.direct && c.version.as_deref() == Some(version)));
        }
    }

    #[test]
    fn swift_alias_comments_and_pin_formats() {
        for lock in [
            r#"{"object":{"pins":[{"repositoryURL":"https://example.org/org/lib.git","state":{"version":"1.2.0"}}]}}"#,
            r#"{"pins":[{"location":"https://example.org/org/lib","state":{"version":"1.2.0"}}]}"#,
        ] {
            let mut out = Inventory::default();
            assert!(parse(
                "Package.swift",
                r#"
                // .package(path: "ignore")
                let package = Package(name: "Example", dependencies: [
                    .package(name: "Alias", url: "https://example.org/org/lib.git", from: "1.0.0")
                ])
            "#,
                &mut out
            ));
            assert!(parse("Package.resolved", lock, &mut out));
            let items = out.finish();
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].name, "https://example.org/org/lib");
            assert!(items[0].direct);
            assert_eq!(items[0].version.as_deref(), Some("1.2.0"));
        }
    }

    #[test]
    fn bad_input_and_indirections_are_incomplete() {
        for (name, text) in [
            ("Cargo.toml", "[dependencies"),
            ("composer.lock", r#"{"packages":[{}]}"#),
            ("requirements.txt", "-r other.txt\n-e ."),
            ("pyproject.toml", "[project]\ndependencies = 1"),
            ("Pipfile.lock", "[]"),
            (
                "Package.resolved",
                r#"{"pins":[{"location":"https://user:secret@example.org/lib","state":{"version":"1.0.0"}}]}"#,
            ),
            (
                "Package.swift",
                "let p = Package(dependencies: [.package(path: \"local\")])",
            ),
        ] {
            let mut out = Inventory::default();
            assert!(!parse(name, text, &mut out), "{name}");
            assert!(out.finish().is_empty());
        }
    }
}
