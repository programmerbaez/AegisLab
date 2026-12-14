//! Regresiones del servidor sintético integrado. No hay transporte de red,
//! URL de entrada, descubrimiento de rutas ni ejecución del proyecto.
mod server;

use super::{Context, Engine, Inventory, Profile, Report, Scanner};
use serde::{Deserialize, Serialize};
use server::{Response, Server};
use std::time::{Duration, Instant};

pub(super) struct Lab;
const TIMEOUT_MS: u64 = 2_000;
const MAX_REQUESTS: usize = 19;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CheckStatus {
    Passed,
    Failed,
    Blocked,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebCheck {
    pub name: String,
    pub expected: String,
    pub observed: String,
    pub evidence: String,
    pub confidence: String,
    pub status: CheckStatus,
    pub reference: String,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Case {
    Headers,
    Cookie,
    Login,
    Logout,
    Session,
    Cors,
    Tls,
    Methods,
    Debug,
    Error,
    Redirect,
    Form,
    Upload,
    Sql,
    Xss,
    Csrf,
    Ssrf,
    Path,
    Access,
    Input,
}

use Case::*;

// El orden de la sesión es parte del contrato. Ninguna respuesta genera otra petición.
const CASES: [Case; 20] = [
    Headers, Cookie, Login, Logout, Session, Cors, Tls, Methods, Debug, Error, Redirect, Form,
    Upload, Sql, Xss, Csrf, Ssrf, Path, Access, Input,
];

impl Case {
    fn contract(self) -> (&'static str, u16, &'static str, &'static str) {
        match self {
            Headers => (
                "Encabezados HTTP",
                200,
                "CSP restrictiva y nosniff",
                "ASVS 4.0.3 V14.4",
            ),
            Cookie => (
                "Cookie de sesión",
                200,
                "Secure, HttpOnly y SameSite=Strict",
                "WSTG-SESS-02",
            ),
            Login => (
                "Inicio de sesión sintética",
                204,
                "Aceptar la sesión de prueba",
                "ASVS 4.0.3 V3",
            ),
            Logout => (
                "Cierre de sesión",
                204,
                "Cerrar la sesión de prueba",
                "WSTG-SESS-06",
            ),
            Session => (
                "Sesión tras el cierre",
                401,
                "Denegar el recurso tras cerrar sesión",
                "CWE-613",
            ),
            Cors => (
                "CORS",
                200,
                "No autorizar el origen desconocido",
                "WSTG-CLNT-07",
            ),
            Tls => (
                "TLS local",
                0,
                "Verificar identidad, confianza y versión negociada",
                "WSTG-CRYP-01",
            ),
            Methods => (
                "Métodos HTTP",
                204,
                "Anunciar solo GET y HEAD",
                "WSTG-CONF-06",
            ),
            Debug => (
                "Depuración",
                200,
                "Solo el mensaje público previsto",
                "CWE-215",
            ),
            Error => (
                "Manejo de errores",
                500,
                "Error genérico sin detalles internos",
                "WSTG-ERRH-01",
            ),
            Redirect => (
                "Redirección",
                303,
                "Location exactamente /done; no seguir",
                "CWE-601",
            ),
            Form => (
                "Formulario",
                422,
                "Rechazar el campo obligatorio ausente",
                "ASVS 4.0.3 V5.1",
            ),
            Upload => (
                "Carga de archivos",
                415,
                "Rechazar el tipo de medio no admitido",
                "WSTG-BUSL-08",
            ),
            Sql => (
                "Consulta parametrizada",
                200,
                "Una coincidencia literal para el nombre con apóstrofo",
                "CWE-89",
            ),
            Xss => (
                "Codificación de texto HTML",
                200,
                "Codificar el ampersand como entidad",
                "CWE-79",
            ),
            Csrf => ("CSRF", 403, "Rechazar envío sin token", "WSTG-SESS-05"),
            Ssrf => (
                "SSRF",
                403,
                "Rechazar identificador de destino no autorizado",
                "OWASP Top 10 A10:2021",
            ),
            Path => (
                "Catálogo de archivos",
                404,
                "No resolver identificadores ajenos al catálogo",
                "CWE-22",
            ),
            Access => (
                "Control de acceso",
                401,
                "Denegar acceso anónimo",
                "OWASP Top 10 A01:2021",
            ),
            Input => (
                "Validación de entradas",
                422,
                "Rechazar cantidad no numérica",
                "CWE-20",
            ),
        }
    }
}

fn evaluate(case: Case, response: Option<&Response>) -> WebCheck {
    let (name, code, expected, reference) = case.contract();
    let mut check = WebCheck {
        name: name.into(),
        reference: reference.into(),
        expected: expected.into(),
        observed: "No evaluado".into(),
        evidence: "Sin transporte TLS en el laboratorio en memoria".into(),
        confidence: "No aplicable".into(),
        status: CheckStatus::Blocked,
    };
    if case == Tls {
        return check;
    }
    check.expected = format!("HTTP {code} · {expected}");
    let Some(r) = response else {
        check.evidence = "Sin respuesta sintética".into();
        return check;
    };
    let values = |key: &str| {
        r.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| *v)
            .collect::<Vec<_>>()
    };
    let (matches, field) = match case {
        Headers => (
            values("Content-Security-Policy") == ["default-src 'none'"]
                && values("X-Content-Type-Options") == ["nosniff"],
            "CSP y X-Content-Type-Options",
        ),
        Cookie => (
            matches!(values("Set-Cookie").as_slice(), [cookie] if
            ["Secure","HttpOnly","SameSite=Strict"].iter().all(|flag|
                cookie.split(';').skip(1).any(|attr| attr.trim().eq_ignore_ascii_case(flag)))),
            "Atributos de Set-Cookie",
        ),
        Cors => (
            values("Access-Control-Allow-Origin").is_empty(),
            "Ausencia de permiso CORS",
        ),
        Methods => (values("Allow") == ["GET, HEAD"], "Lista Allow"),
        Debug => (r.body == "ok", "Mensaje público"),
        Error => (r.body == "error", "Mensaje genérico"),
        Redirect => (
            values("Location") == ["/done"],
            "Destino fijo sin seguimiento",
        ),
        Sql => (r.body == "1", "Recuento de coincidencias"),
        Xss => (r.body == "A &amp; B", "Texto HTML codificado"),
        _ => (r.status == code, "Código de estado"),
    };
    // Solo registrar resultados de comparación, nunca el cuerpo, cookie ni destino.
    check.observed = format!("HTTP {}", r.status);
    check.evidence = format!(
        "{field}: {}",
        if !matches { "no coincide" } else { "coincide" }
    );
    check.status = if r.status == code && matches {
        CheckStatus::Passed
    } else {
        CheckStatus::Failed
    };
    check.confidence = "Alta para este caso sintético".into();
    check
}

#[test]
fn negative_controls_and_redaction() {
    let mut server = Server::default();
    for case in CASES {
        if case == Tls {
            assert_eq!(evaluate(case, None).status, CheckStatus::Blocked);
            continue;
        }
        let mut response = server.handle(case);
        assert_eq!(
            evaluate(case, Some(&response)).status,
            CheckStatus::Passed,
            "{case:?}"
        );
        let code = response.status;
        response.status = 503;
        assert_eq!(evaluate(case, Some(&response)).status, CheckStatus::Failed);
        response.status = code;
        response.headers = vec![
            ("Location", "private-marker"),
            ("Access-Control-Allow-Origin", "*"),
            ("Set-Cookie", "sid=private-marker"),
        ];
        response.body = "private-marker".into();
        let check = evaluate(case, Some(&response));
        if matches!(
            case,
            Headers | Cookie | Cors | Methods | Debug | Error | Redirect | Sql | Xss
        ) {
            assert_eq!(check.status, CheckStatus::Failed, "{case:?}");
        }
        assert!(!serde_json::to_string(&check)
            .unwrap()
            .contains("private-marker"));
    }
}

impl Scanner for Lab {
    fn descriptor(&self) -> Engine {
        Engine {
            id: "webLab".into(),
            capabilities: vec!["webLab".into()],
            parameters: vec![],
            timeout_ms: TIMEOUT_MS,
            ..Inventory.descriptor()
        }
    }

    fn run(&self, ctx: Context<'_>) -> Result<Report, &'static str> {
        if ctx.plan.profile != Profile::Custom
            || ctx.plan.concurrency != 1
            || !ctx
                .plan
                .engines
                .iter()
                .any(|engine| engine.skip.is_none() && *engine == self.descriptor())
        {
            return Err("scope");
        }
        let start = Instant::now();
        let mut server = Server::default();
        let mut requests = 0;
        let mut report = Report::default();
        for case in CASES {
            crate::budget::checkpoint(ctx.cancel).map_err(|_| "resources")?;
            if start.elapsed() >= Duration::from_millis(TIMEOUT_MS) {
                return Err("resources");
            }
            let response = if case == Tls {
                None
            } else {
                if requests >= MAX_REQUESTS {
                    return Err("resources");
                }
                requests += 1;
                Some(server.handle(case))
            };
            report.checks.push(evaluate(case, response.as_ref()));
            ctx.progress((report.checks.len() * 100 / CASES.len()) as u8);
        }
        let count = |status| {
            report
                .checks
                .iter()
                .filter(|item| item.status == status)
                .count() as u64
        };
        report.partial = count(CheckStatus::Blocked) != 0;
        report.metrics = [
            ("requests".into(), requests as u64),
            ("matched".into(), count(CheckStatus::Passed)),
            ("failed".into(), count(CheckStatus::Failed)),
            ("blocked".into(), count(CheckStatus::Blocked)),
        ]
        .into();
        Ok(report)
    }
}
