//! Indicios locales. Solo el consumidor de la huella recibe el valor original.
use crate::{budget::checkpoint, quality::Finding};
use regex::Regex;
use std::sync::{atomic::AtomicBool, LazyLock};

#[derive(Clone, Copy)]
enum Rule {
    Api,
    Token,
    Password,
    Private,
    Database,
    Jwt,
    Cloud,
    Env,
    Certificate,
    Git,
    Production,
    Permissions,
    Cors,
    Tauri,
}

impl Rule {
    fn finding(self, line: usize, example: bool, strong: bool) -> Finding {
        let (id, severity, cwe, description, cause, recommendation) = match self {
            Self::Api => ("secrets.api_key", "high", "CWE-798", "Posible clave de API incrustada",
                "La clave podría distribuirse con el código.", "Revocar la clave, limitar su sustituta y guardarla en un gestor de secretos."),
            Self::Token => ("secrets.token", "high", "CWE-798", "Posible token de acceso incrustado",
                "El valor podría permitir acceso sin autenticación adicional.", "Revocar el token y emitir otro de corta duración fuera del código."),
            Self::Password => ("secrets.password", "high", "CWE-259", "Posible contraseña literal",
                "Una contraseña compartida puede quedar en copias del proyecto.", "Rotar la contraseña y obtenerla de un almacén de credenciales."),
            Self::Private => ("secrets.private_key", "high", "CWE-321", "Posible clave privada en el proyecto",
                "La copia de una clave privada puede permitir suplantaciones.", "Rotar la clave, revocar los certificados asociados y usar un almacén de claves."),
            Self::Database => ("secrets.database", "high", "CWE-798", "Credenciales en una conexión de base de datos",
                "La configuración incluye autenticación literal.", "Rotar la credencial de base de datos e inyectarla desde un gestor de secretos."),
            Self::Jwt => ("secrets.jwt", "high", "CWE-798", "Posible token JWT o secreto de firma incrustado",
                "El material podría permitir acceso a sesiones.", "Invalidar las sesiones afectadas y rotar cualquier clave de firma expuesta."),
            Self::Cloud => ("secrets.cloud", "high", "CWE-798", "Posible credencial de nube",
                "El proyecto contiene material de acceso a servicios de nube.", "Verificar y revocar la credencial expuesta; preferir identidades temporales."),
            Self::Env => ("secrets.env", "medium", "CWE-538", "Archivo de entorno potencialmente expuesto",
                "La configuración local puede incluirse en entregas.", "Excluir los archivos de entorno del repositorio y de artefactos públicos."),
            Self::Certificate => ("secrets.certificate", "medium", "CWE-922", "Certificado o almacén de claves en el proyecto",
                "El archivo podría incluir material de autenticación no público.", "Comprobar si solo contiene certificados públicos y mover las claves al almacén del sistema."),
            Self::Git => ("secrets.git", "high", "CWE-540", "Archivo potencialmente sensible versionado",
                "Git puede conservar material sensible incluso tras eliminar el archivo.", "Rotar los secretos expuestos, retirar el archivo del índice y revisar el historial."),
            Self::Production => ("secrets.production", "high", "CWE-489", "Configuración insegura en producción",
                "La depuración o la desactivación de verificaciones puede exponer datos.", "Desactivar la depuración y exigir validación TLS en producción."),
            Self::Permissions => ("secrets.declared_permissions", "medium", "CWE-250", "Permisos declarativos amplios",
                "La política concede acceso sin delimitar operaciones o recursos.", "Enumerar solo las operaciones y recursos necesarios para cada identidad."),
            Self::Cors => ("secrets.cors", "medium", "CWE-942", "Política CORS abierta",
                "La configuración permite orígenes arbitrarios.", "Limitar CORS a los orígenes autorizados explícitamente."),
            Self::Tauri => ("secrets.tauri", "high", "CWE-693", "Protecciones de Tauri debilitadas",
                "La configuración relaja el aislamiento de la vista web.", "Definir una CSP restrictiva y limitar las capacidades por ventana y origen."),
        };
        Finding {
            id: id.into(),
            description: description.into(),
            technologies: vec![],
            severity: if example { "info" } else { severity }.into(),
            confidence: if example {
                "low"
            } else if strong {
                "high"
            } else {
                "medium"
            }
            .into(),
            cwe: Some(cwe.into()),
            recommendation: recommendation.into(),
            file: String::new(),
            line,
            evidence: if example {
                "Indicio en documentación o ejemplo."
            } else {
                "Coincidencia estática; contenido omitido."
            }
            .into(),
            cause: cause.into(),
            confirmed: false,
            review: None,
        }
    }
}

fn placeholder(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.starts_with(['$', '<', '{', '%'])
        || lower
            .bytes()
            .all(|b| matches!(b, b'x' | b'*' | b'.' | b'-' | b'_'))
        || [
            "example",
            "placeholder",
            "changeme",
            "change_me",
            "replace_me",
            "redacted",
            "your_",
            "your-",
            "dummy",
            "process.env",
            "import.meta.env",
            "os.environ",
            "getenv",
            "env(",
        ]
        .iter()
        .any(|s| lower.starts_with(s))
        || matches!(
            lower.as_str(),
            "null" | "none" | "undefined" | "false" | "true"
        )
}

fn entropy(value: &str) -> f64 {
    let mut counts = [0_usize; 256];
    for b in value.bytes() {
        counts[b as usize] += 1;
    }
    counts
        .iter()
        .filter(|&&n| n != 0)
        .map(|&n| {
            let p = n as f64 / value.len() as f64;
            -p * p.log2()
        })
        .sum()
}

static SIGNATURE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"\b(?:(?:AKIA|ASIA)[A-Z0-9]{16}|AIza[\w-]{35}|sk-(?:live-|proj-)?[A-Za-z0-9_-]{16,}|(?:sk|rk)_live_[A-Za-z0-9]{12,}|gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|xox[baprs]-[A-Za-z0-9-]{12,}|eyJ[\w-]{5,}\.[\w-]{5,}\.[\w-]{6,})"
).unwrap()
});
static ASSIGN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r#"(?i)\b([\w.-]*(?:api[_-]?key|token|secret(?:[_-]?key)?|pass(?:word|wd)?|pwd|private[_-]?key|access[_-]?key(?:[_-]?id)?|authorization))["']?\s*[:=]\s*(["'`]?)(?:bearer\s+)?([^"'`\s,;)}\]]{4,})"#
).unwrap()
});
static DATABASE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r#"(?i)\b(?:postgres(?:ql)?|mysql|mariadb|mongodb(?:\+srv)?|rediss?|mssql|amqp)://[^:/@\s]*:([^@\s/"']+)@[^/\s"']+"#
).unwrap()
});
static PEM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----").unwrap());
static PROD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b(?:node_env|app_env|environment|env)["']?\s*[:=]\s*["']?prod(?:uction)?\b"#)
        .unwrap()
});
static UNSAFE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r#"(?i)\b(?:\w*debug["']?\s*[:=]\s*["']?(?:true|1|on)|(?:verify_ssl|rejectUnauthorized|node_tls_reject_unauthorized|ssl_verify)["']?\s*[:=]\s*["']?(?:false|0|off))\b"#
).unwrap()
});
static CORS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r#"(?i)(?:access-control-allow-origin|(?:cors[_-]?)?(?:allowed[_-]?)?origins?)["']?\s*[:,=]\s*\[?\s*["']?\*|\bcors_allow_all_origins\s*=\s*true\b|\.allowAnyOrigin\(\)"#
).unwrap()
});
static BROAD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r#"(?i)\b(?:permissions?|actions?|resources?|verbs|scope)["']?\s*[:=]\s*(?:\[\s*)?["']?(?:\*|write-all\b|<all_urls>)"#
).unwrap()
});
static TAURI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r#"(?i)\b(?:csp["']?\s*[:=]\s*(?:null|false|["'](?:default-src\s+\*|["']))|(?:dangerousDisableAssetCspModification|withGlobalTauri|all)["']?\s*[:=]\s*true|dangerousRemoteDomainIpcAccess["']?\s*:\s*\[\s*\{)"#
).unwrap()
});

pub(crate) fn inspect(
    path: &str,
    text: &str,
    tracked: bool,
    cancel: &AtomicBool,
    mut emit: impl FnMut(Finding, &str),
) {
    if checkpoint(cancel).is_err() {
        return;
    }
    let path = path.to_ascii_lowercase();
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    let ext = name.rsplit('.').next().unwrap_or_default();
    let example = matches!(
        ext,
        "md" | "mdx" | "rst" | "example" | "sample" | "template" | "dist"
    ) || path
        .split(['/', '\\'])
        .any(|p| matches!(p, "docs" | "examples" | "samples"));
    let env = name == ".env" || name.starts_with(".env.") || name.ends_with(".env");
    let private = matches!(name, "id_rsa" | "id_dsa" | "id_ed25519" | "id_ecdsa") || ext == "key";
    let cert = matches!(
        ext,
        "p12" | "pfx" | "pem" | "crt" | "cer" | "jks" | "keystore"
    );
    if !example {
        if env {
            emit(Rule::Env.finding(1, false, false), "");
        }
        if tracked
            && (env
                || private
                || cert
                || matches!(
                    name,
                    ".npmrc"
                        | ".netrc"
                        | "credentials"
                        | "credentials.json"
                        | "secrets.json"
                        | "service-account.json"
                ))
        {
            emit(Rule::Git.finding(1, false, true), "");
        }
    }
    let tauri = name.contains("tauri.conf")
        || name == "tauri.toml"
        || path.contains("src-tauri/capabilities/");
    let production = name
        .split(['.', '-', '_'])
        .any(|p| matches!(p, "production" | "prod"))
        || PROD.is_match(text);
    let mut found_private = false;
    let mut offset = 0;
    for (index, segment) in text.split_inclusive('\n').enumerate() {
        if checkpoint(cancel).is_err() {
            return;
        }
        let raw = segment.trim_end();
        let line = index + 1;
        let doc = example
            || ["#", "//", "/*"]
                .iter()
                .any(|s| raw.trim_start().starts_with(s));
        let mut report =
            |rule: Rule, strong, candidate: &str| emit(rule.finding(line, doc, strong), candidate);
        if let Some(header) = PEM.find(raw) {
            found_private = true;
            let tail = &text[offset + header.end()..];
            let bounded = &tail[..tail.floor_char_boundary(tail.len().min(32768))];
            let body = bounded
                .split_once("-----END ")
                .map_or("", |(body, _)| body.trim());
            report(Rule::Private, true, body);
        }
        offset += segment.len();
        for cap in DATABASE.captures_iter(raw) {
            if !placeholder(&cap[1]) {
                report(Rule::Database, true, &cap[1]);
            }
        }
        for m in SIGNATURE.find_iter(raw) {
            let value = m.as_str();
            if !doc && (value.ends_with("EXAMPLE") || placeholder(value)) {
                continue;
            }
            let rule = if value.starts_with("eyJ") {
                Rule::Jwt
            } else if value.starts_with("AKIA") || value.starts_with("ASIA") {
                Rule::Cloud
            } else if value.starts_with("sk")
                || value.starts_with("rk")
                || value.starts_with("AIza")
            {
                Rule::Api
            } else {
                Rule::Token
            };
            report(rule, entropy(value) >= 3.0, value);
        }
        for cap in ASSIGN.captures_iter(raw) {
            let key = cap[1].to_ascii_lowercase();
            let value = &cap[3];
            if (!doc && placeholder(value))
                || SIGNATURE.is_match(value)
                || value.contains("://")
                || value.contains("-----BEGIN")
            {
                continue;
            }
            let strong = value.len() >= 16 && entropy(value) >= 3.4;
            let rule = if key.contains("jwt") {
                Rule::Jwt
            } else if ["db_", "database", "mysql", "postgres", "mongodb", "redis"]
                .iter()
                .any(|prefix| key.starts_with(prefix))
            {
                Rule::Database
            } else if key.starts_with("aws") || key.starts_with("azure") || key.starts_with("gcp") {
                Rule::Cloud
            } else if key.contains("pass") || key.ends_with("pwd") {
                Rule::Password
            } else if key.contains("private") {
                Rule::Private
            } else if key.contains("api") {
                Rule::Api
            } else {
                Rule::Token
            };
            if !strong
                && cap[2].is_empty()
                && !env
                && !doc
                && !matches!(ext, "ini" | "yaml" | "yml" | "properties" | "conf")
            {
                continue;
            }
            report(rule, strong, value);
        }
        if production && UNSAFE.is_match(raw) {
            report(Rule::Production, false, "");
        }
        if BROAD.is_match(raw) {
            report(Rule::Permissions, false, "");
        }
        if CORS.is_match(raw) {
            report(Rule::Cors, false, "");
        }
        if tauri && TAURI.is_match(raw) {
            report(Rule::Tauri, false, "");
        }
    }
    if !found_private && (private || cert) {
        let rule = if private {
            Rule::Private
        } else {
            Rule::Certificate
        };
        emit(rule.finding(1, example, false), "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(path: &str, text: &str, tracked: bool) -> Vec<(String, usize, String)> {
        let mut rows = vec![];
        inspect(path, text, tracked, &AtomicBool::new(false), |f, value| {
            assert!(f.file.is_empty() && f.review.is_none());
            if !value.is_empty() {
                assert!(!format!("{f:?}").contains(value));
            }
            rows.push((f.id, f.line, f.confidence));
        });
        rows
    }

    #[test]
    fn candidates_stay_out_of_findings() {
        let text = "api_key='Q7aHn3BfD9wZ6kU2'\npassword='fake-pass'\ntoken='synthetic-value'\npostgres://user:not-real@localhost/db\nAKIA1234567890ABCDEF\neyJmYWtlMQ.QUJDREVGRw.U1lOVEhFVElD\n-----BEGIN PRIVATE KEY-----\nU1lOVEhFVElD\n-----END PRIVATE KEY-----";
        let rows = scan("local.py", text, false);
        let expected = [
            "api_key",
            "password",
            "token",
            "database",
            "cloud",
            "jwt",
            "private_key",
        ];
        assert_eq!(rows.len(), expected.len());
        for (i, kind) in expected.iter().enumerate() {
            assert_eq!(rows[i].0, format!("secrets.{kind}"));
            assert_eq!(rows[i].1, i + 1);
        }
        assert_eq!(rows[0].2, "high");
    }

    #[test]
    fn passes_only_the_borrowed_candidate() {
        let text = "DB_PASSWORD='fake-local-password'\nJWT_SECRET=\"fake-signing-material\"";
        let mut expected = ["fake-local-password", "fake-signing-material"].into_iter();
        inspect(
            "app.py",
            text,
            false,
            &AtomicBool::new(false),
            |_, value| {
                assert_eq!(Some(value), expected.next());
                assert!(text.as_bytes().as_ptr_range().contains(&value.as_ptr()));
            },
        );
        assert!(expected.next().is_none());
    }

    #[test]
    fn distinguishes_examples_and_references() {
        let examples = scan(".env.example", "PASSWORD=changeme\nAPI_KEY=your_key", true);
        assert_eq!(examples.len(), 2);
        assert!(examples.iter().all(|row| row.2 == "low"));
        let docs = scan(
            "docs/setup.md",
            "JWT_SECRET=<placeholder>\nDB_PASSWORD=changeme",
            false,
        );
        assert_eq!(docs[0], ("secrets.jwt".into(), 1, "low".into()));
        assert_eq!(docs[1], ("secrets.database".into(), 2, "low".into()));
        let live = scan(
            "local.ini",
            "JWT_SECRET=fake-signing-material\nDB_PASSWORD=fake-password",
            false,
        );
        assert_eq!(live[0].0, "secrets.jwt");
        assert_eq!(live[1].0, "secrets.database");
        assert_eq!(
            scan("docs/setup.md", "password='fake-pass'", false)[0].2,
            "low"
        );
        assert!(scan("app.ts", "const apiKey = process.env.API_KEY;", false).is_empty());
    }

    #[test]
    fn metadata_and_configuration_need_no_secret() {
        for (path, text, kind) in [
            (".env.local", "", "env"),
            ("id_ed25519", "", "git"),
            ("client.pfx", "", "certificate"),
            ("app.env", "APP_ENV=production\nDEBUG=true", "production"),
            ("policy.json", r#"{"Action":"*"}"#, "declared_permissions"),
            ("server.js", "cors({origin: '*'})", "cors"),
            ("tauri.conf.json", r#"{"csp":null}"#, "tauri"),
        ] {
            let mut seen = false;
            inspect(path, text, true, &AtomicBool::new(false), |f, value| {
                assert!(value.is_empty());
                seen |= f.id == format!("secrets.{kind}");
            });
            assert!(seen, "{kind}");
        }
        inspect(".env", "", true, &AtomicBool::new(true), |_, _| panic!());
    }
}
