use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

#[derive(Default, Clone, Debug)]
pub(super) struct Facts {
    pub languages: Vec<String>,
    pub confirmed: Vec<String>,
    pub probable: Vec<String>,
    pub managers: Vec<String>,
    pub databases: Vec<String>,
    pub services: Vec<String>,
    pub manifest: bool,
    pub lockfile: bool,
    pub config: bool,
    pub test: bool,
    pub workspace: bool,
    pub limited: bool,
}

fn add(list: &mut Vec<String>, label: &str) {
    if !list.iter().any(|item| item == label) {
        list.push(label.into());
    }
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}

fn compose(name: &str) -> bool {
    matches!(
        name,
        "compose.yaml"
            | "compose.yml"
            | "docker-compose.yaml"
            | "docker-compose.yml"
            | "compose.override.yaml"
            | "compose.override.yml"
            | "docker-compose.override.yaml"
            | "docker-compose.override.yml"
    )
}

fn dockerfile_name(name: &str) -> bool {
    (name == "Dockerfile" || name.starts_with("Dockerfile.") || name.ends_with(".Dockerfile"))
        && !name.ends_with(".dockerignore")
        && !name.to_ascii_lowercase().starts_with(".env")
}

fn requirements(name: &str) -> bool {
    matches!(
        name,
        "requirements.txt" | "requirements-dev.txt" | "requirements-test.txt"
    )
}

pub(super) fn needs_content(path: &str) -> bool {
    let name = basename(path);
    matches!(
        name,
        "package.json"
            | "composer.json"
            | "Cargo.toml"
            | "pyproject.toml"
            | "Pipfile"
            | "angular.json"
            | "tauri.conf.json"
            | "tauri.conf.json5"
            | "Tauri.toml"
    ) || compose(name)
        || dockerfile_name(name)
        || requirements(name)
}

pub(super) fn classify(path: &str, text: Option<&str>) -> Facts {
    let name = basename(path);
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let mut f = Facts::default();
    let language = match ext {
        "rs" => "Rust",
        "swift" => "Swift",
        "php" | "phtml" => "PHP",
        "js" | "jsx" | "mjs" | "cjs" => "JavaScript",
        "ts" | "tsx" | "mts" | "cts" => "TypeScript",
        "py" | "pyi" => "Python",
        "java" => "Java",
        "c" => "C",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" | "C" => "C++",
        "htm" | "html" => "HTML",
        "css" => "CSS",
        "scss" => "SCSS",
        "sql" => "SQL",
        _ => "",
    };
    if !language.is_empty() {
        add(&mut f.languages, language);
    }
    // Se enumera como configuración, pero su contenido nunca se lee.
    if name.starts_with(".env") {
        f.config = true;
    }
    if !language.is_empty() || ext == "vue" {
        f.test = path
            .split('/')
            .any(|part| matches!(part, "test" | "tests" | "Tests" | "__tests__" | "spec"))
            || stem.ends_with(".test")
            || stem.ends_with(".spec")
            || stem.ends_with("_test")
            || stem.starts_with("test_")
            || matches!(stem, "test" | "tests")
            || (matches!(ext, "swift" | "java" | "php")
                && (stem.ends_with("Test") || stem.ends_with("Tests")));
    }
    if matches!(ext, "jsx" | "tsx") {
        add(&mut f.probable, "React");
    } else if ext == "vue" {
        add(&mut f.probable, "Vue");
    }
    if matches!(ext, "js" | "ts" | "mjs" | "mts" | "cjs" | "cts") {
        match stem {
            "vite.config" => {
                f.config = true;
                add(&mut f.probable, "Vite");
            }
            "vitest.config" | "jest.config" | "playwright.config" | "cypress.config" => {
                f.config = true;
                f.test = true;
            }
            "webpack.config" | "eslint.config" | "tailwind.config" | "postcss.config" => {
                f.config = true
            }
            _ => {}
        }
    }

    let lock = match name {
        "Cargo.lock" => "Cargo",
        "Package.resolved" => "Swift Package Manager",
        "package-lock.json" | "npm-shrinkwrap.json" => "npm",
        "pnpm-lock.yaml" => "pnpm",
        "yarn.lock" => "Yarn",
        "bun.lock" | "bun.lockb" => "Bun",
        "composer.lock" => "Composer",
        "poetry.lock" => "Poetry",
        "Pipfile.lock" => "Pipenv",
        "uv.lock" => "uv",
        "pdm.lock" => "PDM",
        "gradle.lockfile" => "Gradle",
        _ => "",
    };
    if !lock.is_empty() {
        f.lockfile = true;
        add(&mut f.managers, lock);
    }
    let (lang, manager) = match name {
        "Cargo.toml" => ("Rust", "Cargo"),
        "Package.swift" => ("Swift", "Swift Package Manager"),
        "composer.json" => ("PHP", "Composer"),
        "package.json" => ("", ""),
        "pyproject.toml" => ("Python", ""),
        "Pipfile" => ("Python", "Pipenv"),
        "setup.py" | "setup.cfg" => ("Python", "setuptools"),
        "pom.xml" => ("", "Maven"),
        "build.gradle" | "build.gradle.kts" => ("", "Gradle"),
        "CMakeLists.txt" => ("", "CMake"),
        "Makefile" => ("", "Make"),
        "vcpkg.json" => ("", "vcpkg"),
        "conanfile.txt" | "conanfile.py" => ("", "Conan"),
        _ if requirements(name) => ("Python", "pip"),
        _ => {
            if !f.config {
                configuration(name, text, &mut f);
            }
            return f;
        }
    };
    f.manifest = true;
    if !lang.is_empty() {
        add(&mut f.languages, lang);
    }
    if !manager.is_empty() {
        add(&mut f.managers, manager);
    }
    if matches!(manager, "Maven" | "Gradle") {
        add(&mut f.probable, "Java");
    }
    let Some(text) = text else { return f };
    match name {
        "package.json" | "composer.json" => {
            if let Ok(doc) = serde_json::from_str::<Value>(text) {
                json_manifest(&doc, name == "package.json", &mut f);
            }
        }
        "Cargo.toml" | "pyproject.toml" | "Pipfile" => {
            if let Ok(doc) = text.parse::<toml::Table>() {
                toml_manifest(&doc, name, &mut f);
            }
        }
        _ if requirements(name) => {
            for line in text.lines() {
                python_requirement(line, &mut f);
            }
        }
        _ => {}
    }
    f
}

fn configuration(name: &str, text: Option<&str>, f: &mut Facts) {
    f.config = true;
    let signal = |f: &mut Facts, label, strong| {
        add(
            if strong {
                &mut f.confirmed
            } else {
                &mut f.probable
            },
            label,
        );
    };
    match name {
        "tauri.conf.json" | "tauri.conf.json5" | "Tauri.toml" | "angular.json" => {
            // Sin analizador JSON5, solo se acepta el subconjunto JSON estricto.
            let doc = text.and_then(|text| match name {
                "Tauri.toml" => serde_json::to_value(text.parse::<toml::Table>().ok()?).ok(),
                _ => serde_json::from_str::<Value>(text).ok(),
            });
            if name == "angular.json" {
                let strong = doc.is_some_and(|d| {
                    d["version"] == 1
                        && d["projects"].as_object().is_some_and(|projects| {
                            projects.values().any(|p| {
                                matches!(p["projectType"].as_str(), Some("application" | "library"))
                            })
                        })
                });
                signal(f, "Angular", strong);
            } else {
                let strong = doc.is_some_and(|d| {
                    (d["identifier"].as_str().is_some_and(|id| !id.is_empty())
                        && (d["app"].is_object() || d["build"].is_object()))
                        || (d["tauri"].is_object()
                            && d["package"]["productName"]
                                .as_str()
                                .is_some_and(|name| !name.trim().is_empty()))
                });
                signal(f, "Tauri", strong);
            }
        }
        "vue.config.js" | "vue.config.cjs" => add(&mut f.probable, "Vue"),
        "pnpm-workspace.yaml" => {
            f.workspace = true;
            add(&mut f.managers, "pnpm");
        }
        "lerna.json" | "nx.json" | "turbo.json" => f.workspace = true,
        "settings.gradle" | "settings.gradle.kts" => add(&mut f.managers, "Gradle"),
        "phpunit.xml" | "phpunit.xml.dist" | "pytest.ini" | "tox.ini" => f.test = true,
        "tsconfig.json"
        | "jsconfig.json"
        | "rust-toolchain.toml"
        | "rustfmt.toml"
        | ".dockerignore"
        | "schema.prisma"
        | "gradle.properties" => {}
        _ if compose(name) => {
            let strong = text.is_some_and(|text| compose_services(text, f));
            signal(f, "Docker", strong);
        }
        _ if dockerfile_name(name) => {
            signal(f, "Docker", text.is_some_and(dockerfile));
        }
        _ => {
            f.config = false;
            match name {
                "artisan" => add(&mut f.probable, "Laravel"),
                "manage.py" => add(&mut f.probable, "Django"),
                _ => {}
            }
        }
    }
}

fn json_manifest(doc: &Value, js: bool, f: &mut Facts) {
    let sections: &[&str] = if js {
        f.workspace = doc["workspaces"].is_array() || doc["workspaces"]["packages"].is_array();
        if let Some(spec) = doc["packageManager"].as_str() {
            match spec.split('@').next() {
                Some("npm") => add(&mut f.managers, "npm"),
                Some("pnpm") => add(&mut f.managers, "pnpm"),
                Some("yarn") => add(&mut f.managers, "Yarn"),
                Some("bun") => add(&mut f.managers, "Bun"),
                _ => {}
            }
        }
        if doc["engines"]["node"].is_string() {
            add(&mut f.confirmed, "Node.js");
        }
        &[
            "dependencies",
            "devDependencies",
            "peerDependencies",
            "optionalDependencies",
        ]
    } else {
        &["require", "require-dev"]
    };
    for section in sections {
        if let Some(deps) = doc[*section].as_object() {
            for (key, spec) in deps {
                if !spec.is_string() {
                    continue;
                }
                match (js, key.as_str()) {
                    (true, "react") => add(&mut f.confirmed, "React"),
                    (true, "vite") => add(&mut f.confirmed, "Vite"),
                    (true, "vue") => add(&mut f.confirmed, "Vue"),
                    (true, "@angular/core") => add(&mut f.confirmed, "Angular"),
                    (true, "@tauri-apps/api" | "@tauri-apps/cli") => add(&mut f.confirmed, "Tauri"),
                    (true, "express") => {
                        add(&mut f.confirmed, "Express");
                        add(&mut f.confirmed, "Node.js");
                    }
                    (false, "laravel/framework") => add(&mut f.confirmed, "Laravel"),
                    (true, "pg" | "postgres") | (false, "ext-pgsql" | "ext-pdo_pgsql") => {
                        add(&mut f.databases, "PostgreSQL")
                    }
                    (true, "mysql" | "mysql2") | (false, "ext-mysqli" | "ext-pdo_mysql") => {
                        add(&mut f.databases, "MySQL")
                    }
                    (true, "sqlite3" | "better-sqlite3")
                    | (false, "ext-sqlite3" | "ext-pdo_sqlite") => add(&mut f.databases, "SQLite"),
                    (true, "mongodb" | "mongoose") | (false, "mongodb/mongodb") => {
                        add(&mut f.databases, "MongoDB")
                    }
                    (true, "redis" | "ioredis") | (false, "predis/predis") => {
                        add(&mut f.databases, "Redis")
                    }
                    _ => {}
                }
            }
        }
    }
    if js && doc.is_object() && !f.confirmed.iter().any(|v| v == "Node.js") {
        add(&mut f.probable, "Node.js");
    }
}

fn toml_manifest(doc: &toml::Table, name: &str, f: &mut Facts) {
    if name == "Cargo.toml" {
        cargo_dependencies(doc, f);
        if let Some(workspace) = doc.get("workspace").and_then(toml::Value::as_table) {
            f.workspace = true;
            cargo_dependencies(workspace, f);
        }
        if let Some(targets) = doc.get("target").and_then(toml::Value::as_table) {
            for target in targets.values().filter_map(toml::Value::as_table) {
                cargo_dependencies(target, f);
            }
        }
        return;
    }
    if name == "Pipfile" {
        python_tables(doc, &["packages", "dev-packages"], f);
        return;
    }
    if let Some(tool) = doc.get("tool").and_then(toml::Value::as_table) {
        if let Some(poetry) = tool.get("poetry").and_then(toml::Value::as_table) {
            add(&mut f.managers, "Poetry");
            python_tables(poetry, &["dependencies", "dev-dependencies"], f);
        }
        if let Some(uv) = tool.get("uv").and_then(toml::Value::as_table) {
            add(&mut f.managers, "uv");
            f.workspace = uv.get("workspace").is_some_and(toml::Value::is_table);
        }
        f.test = tool.contains_key("pytest");
    }
    if let Some(deps) = doc
        .get("project")
        .and_then(|p| p.get("dependencies"))
        .and_then(toml::Value::as_array)
    {
        for dep in deps.iter().filter_map(toml::Value::as_str) {
            python_requirement(dep, f);
        }
    }
}

fn cargo_dependencies(table: &toml::Table, f: &mut Facts) {
    for section in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(deps) = table.get(section).and_then(toml::Value::as_table) {
            for (key, spec) in deps {
                if !spec.is_str() && !spec.is_table() {
                    continue;
                }
                match spec
                    .get("package")
                    .and_then(toml::Value::as_str)
                    .unwrap_or(key)
                {
                    "tauri" | "tauri-build" => add(&mut f.confirmed, "Tauri"),
                    "rusqlite" | "sqlite" => add(&mut f.databases, "SQLite"),
                    "postgres" | "tokio-postgres" => add(&mut f.databases, "PostgreSQL"),
                    "mysql" | "mysql_async" => add(&mut f.databases, "MySQL"),
                    "mongodb" => add(&mut f.databases, "MongoDB"),
                    "redis" => add(&mut f.databases, "Redis"),
                    "sqlx" | "diesel" => {
                        if let Some(features) = spec.get("features").and_then(toml::Value::as_array)
                        {
                            for feature in features.iter().filter_map(toml::Value::as_str) {
                                match feature {
                                    "sqlite" => add(&mut f.databases, "SQLite"),
                                    "postgres" => add(&mut f.databases, "PostgreSQL"),
                                    "mysql" => add(&mut f.databases, "MySQL"),
                                    _ => {}
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn python_tables(table: &toml::Table, sections: &[&str], f: &mut Facts) {
    for section in sections {
        if let Some(deps) = table.get(*section).and_then(toml::Value::as_table) {
            for key in deps.keys() {
                python_package(key, f);
            }
        }
    }
}

fn python_requirement(line: &str, f: &mut Facts) {
    static REQUIREMENT: OnceLock<Regex> = OnceLock::new();
    let re = REQUIREMENT.get_or_init(|| {
        Regex::new(r"^[ \t]*([A-Za-z0-9_.-]{1,64})[ \t]*(?:$|#|\[|[=<>!~;(@])").unwrap()
    });
    if let Some(captures) = re.captures(line) {
        python_package(&captures[1], f);
    }
}

fn python_package(key: &str, f: &mut Facts) {
    if key.len() > 64 {
        return;
    }
    match key.to_ascii_lowercase().as_str() {
        "django" => add(&mut f.confirmed, "Django"),
        "flask" => add(&mut f.confirmed, "Flask"),
        "psycopg" | "psycopg2" | "psycopg2-binary" | "asyncpg" => {
            add(&mut f.databases, "PostgreSQL")
        }
        "pymysql" | "mysqlclient" | "mysql-connector-python" => add(&mut f.databases, "MySQL"),
        "aiosqlite" => add(&mut f.databases, "SQLite"),
        "pymongo" => add(&mut f.databases, "MongoDB"),
        "redis" => add(&mut f.databases, "Redis"),
        _ => {}
    }
}

fn dockerfile(text: &str) -> bool {
    static FROM: OnceLock<Regex> = OnceLock::new();
    let from = FROM.get_or_init(|| {
        Regex::new(r"(?i)^FROM\s+(?:--platform=\S+\s+)?[a-z0-9_$][a-z0-9_./:@${}-]*(?:\s+AS\s+[a-z0-9_.-]+)?$").unwrap()
    });
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') || line.starts_with("ARG ") {
            continue;
        }
        return from.is_match(line);
    }
    false
}

// Only block mappings directly under top-level services; never expand YAML or variables.
fn compose_services(text: &str, f: &mut Facts) -> bool {
    let mut strong = false;
    let mut in_services = false;
    let mut service_indent = None;
    let mut property_indent = None;
    let mut active = false;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default().trim_end();
        if line.is_empty() {
            continue;
        }
        let key = line.trim_start_matches(' ');
        let indent = line.len() - key.len();
        if indent == 0 {
            in_services = key == "services:";
            service_indent = None;
            continue;
        }
        if !in_services {
            continue;
        }
        let level = *service_indent.get_or_insert(indent);
        if indent < level {
            break;
        }
        if indent == level {
            active = false;
            property_indent = None;
            if let Some(name) = key.strip_suffix(':') {
                let name = unquote(name.trim_end());
                if (1..=64).contains(&name.len())
                    && name.starts_with(|ch: char| ch.is_ascii_alphanumeric())
                    && name
                        .bytes()
                        .all(|ch| ch.is_ascii_alphanumeric() || b"_.-".contains(&ch))
                {
                    if f.services.len() == 128 {
                        f.limited = true;
                        break;
                    }
                    add(&mut f.services, name);
                    active = true;
                }
            }
        } else if active && indent == *property_indent.get_or_insert(indent) {
            if let Some(value) = key.strip_prefix("build: ") {
                strong |= !unquote(value.trim()).is_empty();
            }
            if let Some(value) = key.strip_prefix("image: ") {
                let image = unquote(value.trim())
                    .split([':', '@'])
                    .next()
                    .unwrap_or_default();
                strong |= !image.is_empty() && !image.contains(char::is_whitespace);
                match image.strip_prefix("docker.io/library/").unwrap_or(image) {
                    "postgres" => add(&mut f.databases, "PostgreSQL"),
                    "mysql" => add(&mut f.databases, "MySQL"),
                    "mariadb" => add(&mut f.databases, "MariaDB"),
                    "mongo" => add(&mut f.databases, "MongoDB"),
                    "redis" => add(&mut f.databases, "Redis"),
                    _ => {}
                }
            }
        }
    }
    strong
}

fn unquote(s: &str) -> &str {
    for quote in ['\'', '"'] {
        if let Some(inner) = s.strip_prefix(quote).and_then(|v| v.strip_suffix(quote)) {
            return inner;
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_names_and_tests_need_no_content() {
        for (file, lang) in [
            ("src/main.rs", "Rust"),
            ("App.swift", "Swift"),
            ("View.blade.php", "PHP"),
            ("app.js", "JavaScript"),
            ("app.tsx", "TypeScript"),
            ("app.py", "Python"),
            ("Main.java", "Java"),
            ("main.c", "C"),
            ("main.cpp", "C++"),
            ("view.html", "HTML"),
            ("theme.css", "CSS"),
            ("tables.sql", "SQL"),
        ] {
            assert!(!needs_content(file));
            let f = classify(file, None);
            assert_eq!(f.languages, [lang]);
            assert!(!f.test);
        }
        for file in [
            "tests/lib.rs",
            "test_app.py",
            "UserTest.java",
            "Tests/App.swift",
            "App.spec.ts",
            "app.test.jsx",
            "phpunit.xml",
            "pytest.ini",
            "vitest.config.ts",
        ] {
            assert!(classify(file, None).test, "{file}");
        }
        for file in [
            "tests/icon.png",
            "contest.js",
            "tests.md",
            "specification.py",
        ] {
            assert!(!classify(file, None).test, "{file}");
        }
        for file in [
            ".env",
            ".env.production",
            "credentials.json",
            "id_rsa",
            "bun.lockb",
            ".dockerignore",
            "Dockerfile.dockerignore",
            "Dockerfile.dev.dockerignore",
            ".env.Dockerfile",
            ".ENV.local.Dockerfile",
            "package.json.bak",
            "Cargo.lock",
            "package-lock.json",
            "lib.so",
        ] {
            assert!(!needs_content(file), "{file}");
        }
    }

    #[test]
    fn manifests_and_locks() {
        for (file, manager) in [
            ("Package.swift", "Swift Package Manager"),
            ("pom.xml", "Maven"),
            ("build.gradle.kts", "Gradle"),
            ("CMakeLists.txt", "CMake"),
            ("Makefile", "Make"),
            ("vcpkg.json", "vcpkg"),
            ("conanfile.py", "Conan"),
            ("setup.cfg", "setuptools"),
            ("requirements.txt", "pip"),
        ] {
            let f = classify(file, None);
            assert!(f.manifest && !f.lockfile);
            assert_eq!(f.managers, [manager]);
        }
        for (file, manager) in [
            ("Cargo.lock", "Cargo"),
            ("Package.resolved", "Swift Package Manager"),
            ("package-lock.json", "npm"),
            ("pnpm-lock.yaml", "pnpm"),
            ("yarn.lock", "Yarn"),
            ("bun.lockb", "Bun"),
            ("composer.lock", "Composer"),
            ("poetry.lock", "Poetry"),
            ("Pipfile.lock", "Pipenv"),
            ("uv.lock", "uv"),
            ("pdm.lock", "PDM"),
            ("gradle.lockfile", "Gradle"),
        ] {
            let f = classify(file, None);
            assert!(f.lockfile && !f.manifest);
            assert_eq!(f.managers, [manager]);
        }
        assert!(classify("pnpm-workspace.yaml", None).workspace);
        assert!(!classify("random.lock", None).lockfile);
    }

    #[test]
    fn configuration_and_weak_evidence() {
        for (file, tech, positive, negative) in [
            (
                "tauri.conf.json",
                "Tauri",
                r#"{"identifier":"org.example.app","app":{}}"#,
                r#"{"identifier":"org.example.app"}"#,
            ),
            (
                "tauri.conf.json5",
                "Tauri",
                r#"{"package":{"productName":"Example"},"tauri":{}}"#,
                r#"{"package":{},"tauri":{}}"#,
            ),
            (
                "Tauri.toml",
                "Tauri",
                "identifier='org.example.app'\n[build]",
                "[build]",
            ),
            (
                "Dockerfile.dev",
                "Docker",
                "# base\nFROM node:22 AS build",
                "# FROM node",
            ),
            ("Dockerfile", "Docker", "FROM scratch", "FROM this is prose"),
            ("Dockerfile.env", "Docker", "FROM scratch", "# FROM scratch"),
            ("api.Dockerfile", "Docker", "FROM scratch", "# FROM scratch"),
            (
                "compose.yaml",
                "Docker",
                "services:\n  api:\n    build: .",
                "services:\n  api:\n    environment:\n      image: redis",
            ),
            (
                "angular.json",
                "Angular",
                r#"{"version":1,"projects":{"ui":{"projectType":"application"}}}"#,
                r#"{"version":1,"projects":{}}"#,
            ),
        ] {
            assert!(needs_content(file));
            for weak in [None, Some(""), Some("{}"), Some(negative)] {
                let f = classify(file, weak);
                assert!(f.config && f.confirmed.is_empty(), "{file}");
                assert_eq!(f.probable, [tech]);
            }
            let f = classify(file, Some(positive));
            assert!(f.config);
            assert_eq!(f.confirmed, [tech]);
            assert!(f.probable.is_empty());
        }
        for (file, tech) in [
            ("App.jsx", "React"),
            ("App.vue", "Vue"),
            ("vite.config.mts", "Vite"),
            ("manage.py", "Django"),
            ("artisan", "Laravel"),
            ("pom.xml", "Java"),
        ] {
            let f = classify(file, None);
            assert!(f.confirmed.is_empty());
            assert_eq!(f.probable, [tech]);
        }
        assert!(classify("vite.config.ts", None).config);
        assert!(!classify("vite.config.ts.old", None).config);
        let env = classify(".env.production", None);
        assert!(env.config && !needs_content(".env.production"));
    }

    #[test]
    fn exact_js_dependencies_only() {
        let f = classify(
            "web/package.json",
            Some(
                r#"{
            "workspaces":{"packages":["web/*"]},"packageManager":"pnpm@9",
            "dependencies":{"express":"4","react":"18","vue":"3","@angular/core":"18","pg":"8"},
            "devDependencies":{"vite":"5","@tauri-apps/cli":"2"}
        }"#,
            ),
        );
        assert!(f.workspace && f.manifest);
        assert_eq!(f.managers, ["pnpm"]);
        assert_eq!(f.databases, ["PostgreSQL"]);
        for tech in [
            "Node.js", "Express", "React", "Vue", "Angular", "Vite", "Tauri",
        ] {
            assert!(f.confirmed.iter().any(|s| s == tech), "{tech}");
        }
        let f = classify(
            "package.json",
            Some(
                r#"{
            "scripts":{"test":"vite react express"},"description":"vue",
            "dependencies":{"reactive":"1","express-session":"2","pg-extra":"3","vue":false}
        }"#,
            ),
        );
        assert!(f.confirmed.is_empty() && f.databases.is_empty() && !f.test);
        assert_eq!(f.probable, ["Node.js"]);
        assert!(classify("package.json", Some("// react"))
            .confirmed
            .is_empty());
    }

    #[test]
    fn php_and_rust() {
        let f = classify(
            "composer.json",
            Some(r#"{"require":{"laravel/framework":"11","ext-pdo_mysql":"*","react":"1"}}"#),
        );
        assert_eq!(f.confirmed, ["Laravel"]);
        assert_eq!(f.databases, ["MySQL"]);
        assert_eq!(f.languages, ["PHP"]);
        let f = classify("Cargo.toml", Some("[workspace.dependencies]\ndesktop={package='tauri',version='2'}\nsqlx={features=['sqlite']}\n# redis='1'"));
        assert!(f.workspace);
        assert_eq!(f.confirmed, ["Tauri"]);
        assert_eq!(f.databases, ["SQLite"]);
        let f = classify(
            "Cargo.toml",
            Some("[dependencies]\ntauri={package='other'}\ntauri-helper='1'\n# tauri-build='1'"),
        );
        assert!(f.confirmed.is_empty());
    }

    #[test]
    fn python_dependency_formats() {
        let f = classify("requirements.txt", Some("# Django\nDjango-helper\nflask-login\nFlask[async]>=3\npsycopg2-binary==2\n-r django.txt"));
        assert_eq!(f.confirmed, ["Flask"]);
        assert_eq!(f.databases, ["PostgreSQL"]);
        let f = classify("pyproject.toml", Some("[project]\ndependencies=['Django>=5','redis']\n[tool.uv.workspace]\nmembers=['app']\n[project.scripts]\nflask='x:y'"));
        assert_eq!(f.confirmed, ["Django"]);
        assert!(f.workspace);
        assert_eq!(f.managers, ["uv"]);
        assert_eq!(f.databases, ["Redis"]);
        let f = classify(
            "pyproject.toml",
            Some("[tool.poetry.dependencies]\nflask='3'"),
        );
        assert_eq!(f.managers, ["Poetry"]);
        assert_eq!(f.confirmed, ["Flask"]);
        assert_eq!(
            classify("Pipfile", Some("[packages]\ndjango='*'")).confirmed,
            ["Django"]
        );
    }

    #[test]
    fn compose_limit_only_when_interrupted() {
        let mut text = String::from("services:\n");
        for i in 0..128 {
            text.push_str(&format!("  app{i}:\n    image: alpine\n"));
        }
        let f = classify("compose.yaml", Some(&text));
        assert_eq!(f.services.len(), 128);
        assert!(!f.limited);
        text.push_str("  extra:\n    image: redis\n");
        let f = classify("compose.yaml", Some(&text));
        assert!(f.limited);
        assert_eq!(f.services.len(), 128);
        assert!(f.databases.is_empty());
    }

    #[test]
    fn compose_only_direct_keys_and_images() {
        let f = classify(
            "docker-compose.yml",
            Some(
                r#"
services:
  api:
    environment:
      image: redis
    command: |
      image: mysql
  'db-1': # fixture
    image: "postgres:16"
  # ignored:
  ${NAME}:
    image: mongo
volumes:
  data:
    image: mariadb
"#,
            ),
        );
        assert_eq!(f.services, ["api", "db-1"]);
        assert_eq!(f.databases, ["PostgreSQL"]);
        assert_eq!(f.confirmed, ["Docker"]);
        let long = "x".repeat(65);
        assert!(
            classify("compose.yaml", Some(&format!("services:\n  {long}:")))
                .services
                .is_empty()
        );
    }
}
