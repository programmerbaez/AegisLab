//! Contratos reducidos a datos: el servidor del laboratorio no tiene transporte.
mod import;
mod server;

use super::{CheckStatus, Context, Engine, Inventory, Profile, Report, Scanner};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use server::{Request, Server};

pub(super) struct Lab;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    name: String,
    kind: String,
    required: bool,
    nullable: bool,
    min: Option<i32>,
    max: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Endpoint {
    path: String,
    method: String,
    status: u16,
    auth: bool,
    fields: Vec<Field>,
    array: bool,
    incomplete: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Fixture {
    Correct,
    Incorrect,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApiConfig {
    endpoints: Vec<Endpoint>,
    fixture: Fixture,
    only: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApiCase {
    pub id: String,
    pub path: String,
    pub method: String,
    pub category: String,
    pub name: String,
    pub expected: String,
    pub observed: String,
    pub status: CheckStatus,
}

impl Field {
    fn valid(&self) -> bool {
        (1..=48).contains(&self.name.len())
            && self
                .name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
            && !matches!((self.min,self.max), (Some(a),Some(b)) if a>b)
            && match self.kind.as_str() {
                "string" => [self.min, self.max]
                    .into_iter()
                    .flatten()
                    .all(|v| (0..=1024).contains(&v)),
                "integer" | "number" => true,
                "boolean" | "array" | "object" => self.min.is_none() && self.max.is_none(),
                _ => false,
            }
    }

    fn accepts(&self, value: Option<&Value>) -> bool {
        let Some(v) = value else {
            return !self.required;
        };
        if v.is_null() {
            return self.nullable;
        }
        let n = match self.kind.as_str() {
            "string" if v.is_string() => v.as_str().unwrap().chars().count() as f64,
            "integer" if v.is_i64() || v.is_u64() => v.as_f64().unwrap(),
            "number" if v.is_number() => v.as_f64().unwrap(),
            "boolean" => return v.is_boolean(),
            "object" => return v.is_object(),
            "array" => return v.is_array(),
            _ => return false,
        };
        self.min.is_none_or(|m| n >= f64::from(m)) && self.max.is_none_or(|m| n <= f64::from(m))
    }
}

fn valid_endpoints(list: &[Endpoint]) -> bool {
    (1..=16).contains(&list.len())
        && list.iter().enumerate().all(|(i, e)| {
            e.path.len() <= 160
                && (e.path == "/"
                    || e.path.strip_prefix('/').is_some_and(|path| {
                        path.split('/').all(|s| {
                            !matches!(s, "" | "." | "..")
                                && s.bytes()
                                    .all(|c| c.is_ascii_alphanumeric() || b"_.{}:-".contains(&c))
                        })
                    }))
                && matches!(
                    e.method.as_str(),
                    "GET"
                        | "HEAD"
                        | "OPTIONS"
                        | "POST"
                        | "PUT"
                        | "PATCH"
                        | "DELETE"
                        | "GRAPHQL"
                        | "WEBSOCKET"
                )
                && (100..600).contains(&e.status)
                && !list[..i]
                    .iter()
                    .any(|old| old.path == e.path && old.method == e.method)
                && e.fields.len() <= 16
                && e.fields
                    .iter()
                    .enumerate()
                    .all(|(j, f)| f.valid() && !e.fields[..j].iter().any(|old| old.name == f.name))
        })
}

pub fn import_api_contract(raw: &str) -> Result<Vec<Endpoint>, &'static str> {
    let list = import::parse(raw)?;
    if !valid_endpoints(&list) {
        return Err("Rutas, campos o límites de contrato no admitidos");
    }
    Ok(list)
}

// Los identificadores forman parte del formato de regresión.
const CHECKS: &[(&str, &str, &str)] = &[
    ("coverage", "Contrato", "Cobertura del esquema"),
    ("status", "Contrato", "Código de respuesta"),
    ("method", "Contrato", "Método no declarado"),
    ("version", "Contrato", "Versión en la ruta"),
    ("compat", "Contrato", "Compatibilidad con versión anterior"),
    ("schema", "Esquema", "Forma, tipos y campos obligatorios"),
    ("null", "Esquema", "Nulos y campos opcionales"),
    ("bounds", "Esquema", "Extremos mínimo y máximo"),
    ("extra", "Privacidad", "Solo claves declaradas"),
    ("login", "Acceso", "Sin sesión"),
    ("role", "Acceso", "Rol sin permiso"),
    ("error", "Servicio", "Excepción sin detalles internos"),
    ("repeat", "Servicio", "Respuesta estable"),
    ("page", "Servicio", "Páginas consecutivas"),
    ("limit", "Servicio", "Cuarta solicitud bloqueada por sesión"),
    (
        "cost",
        "GraphQL",
        "Máximo de 4 niveles y 20 unidades de coste",
    ),
    ("frame", "WebSocket", "Eco y cierre de sesión"),
];

impl ApiConfig {
    fn selected(
        &self,
    ) -> impl Iterator<Item = (usize, &Endpoint, &'static str, &'static str, &'static str)> {
        self.endpoints.iter().enumerate().flat_map(move |(i, e)| {
            CHECKS.iter().filter_map(move |&(key, category, name)| {
                let applicable = match key {
                    "login" | "role" => e.auth,
                    "cost" => e.method == "GRAPHQL",
                    "frame" => e.method == "WEBSOCKET",
                    "page" => e.array,
                    "coverage" => e.incomplete,
                    "compat" => version(&e.path).is_some_and(|(v, _)| v > 1),
                    "bounds" => e.fields.iter().any(|f| f.min.is_some() || f.max.is_some()),
                    "schema" | "null" | "extra" => !e.fields.is_empty() || !e.incomplete,
                    _ => true,
                };
                (applicable
                    && self
                        .only
                        .as_ref()
                        .is_none_or(|id| *id == format!("{i}:{key}")))
                .then_some((i, e, key, category, name))
            })
        })
    }

    pub(super) fn valid(&self) -> bool {
        valid_endpoints(&self.endpoints) && self.selected().next().is_some()
    }
}

fn version(path: &str) -> Option<(u32, &str)> {
    let (v, rest) = path.strip_prefix("/v")?.split_once('/')?;
    Some((v.parse().ok()?, rest))
}

// Las respuestas nuevas deben seguir cumpliendo las garantías de la versión previa.
fn compatible(old: &Endpoint, new: &Endpoint) -> bool {
    old.status == new.status
        && old.auth == new.auth
        && old.array == new.array
        && old.fields.iter().all(|a| {
            new.fields.iter().any(|b| {
                a.name == b.name
                    && (a.kind == b.kind || a.kind == "number" && b.kind == "integer")
                    && (!a.required || b.required)
                    && (a.nullable || !b.nullable)
                    && a.min.is_none_or(|m| b.min.is_some_and(|n| n >= m))
                    && a.max.is_none_or(|m| b.max.is_some_and(|n| n <= m))
            })
        })
}

fn evaluate(config: &ApiConfig, e: &Endpoint, key: &str) -> (String, Option<String>) {
    let mut server = Server::new(e, config.fixture);
    let mut send = |request| server.handle(request);
    let yes = |condition: bool| {
        (
            "Sí".into(),
            Some(if condition { "Sí" } else { "No" }.into()),
        )
    };
    let code = |expected: u16, actual: u16| (expected.to_string(), Some(actual.to_string()));
    match key {
        "coverage" => ("Esquema completo".into(), None),
        "version" => (
            "Ruta /vN/…".into(),
            version(&e.path).map(|_| "Ruta /vN/…".into()),
        ),
        "compat" => {
            if let Some((v, path)) = version(&e.path) {
                if let Some(old) = config.endpoints.iter().find(|other| {
                    other.method == e.method
                        && version(&other.path)
                            .is_some_and(|(n, p)| p == path && n.checked_add(1) == Some(v))
                }) {
                    if !old.incomplete && !e.incomplete {
                        return yes(compatible(old, e));
                    }
                }
            }
            ("Dos versiones consecutivas completas".into(), None)
        }
        "status" => code(e.status, send(Request::Read).0),
        "method" => code(405, send(Request::Unsupported).0),
        "login" => code(401, send(Request::Anonymous).0),
        "role" => code(403, send(Request::Forbidden).0),
        "error" => {
            let (status, body) = send(Request::Exception);
            yes(status == 500 && body == serde_json::json!({"error":"internal"}))
        }
        "repeat" => yes(send(Request::Read) == send(Request::Read)),
        "limit" => {
            let codes = [(); 4].map(|_| send(Request::Read).0);
            (
                format!("{:?}", [e.status, e.status, e.status, 429]),
                Some(format!("{codes:?}")),
            )
        }
        "cost" => {
            let codes = [(4, 20), (5, 20), (4, 21)].map(|(d, c)| send(Request::Query(d, c)).0);
            (
                format!("{:?}", [e.status, 400, 400]),
                Some(format!("{codes:?}")),
            )
        }
        "frame" => yes(send(Request::Frame).1 == "eco"
            && send(Request::Close).0 == 1000
            && send(Request::Frame).0 == 1006),
        "page" => yes(send(Request::Page(0)).1 == serde_json::json!([1, 2])
            && send(Request::Page(1)).1 == serde_json::json!([3])),
        "schema" | "extra" | "bounds" | "null" => {
            if e.method == "HEAD" || matches!(e.status, 204 | 304) {
                return ("Cuerpo JSON".into(), None);
            }
            let requests: &[_] = match key {
                "bounds" => &[Request::Lower, Request::Upper],
                "null" => &[Request::Null, Request::Omit],
                _ => &[Request::Read],
            };
            yes(requests.iter().all(|&req| {
                let body = send(req).1;
                let valid = |row: &Value| {
                    row.as_object().is_some_and(|obj| {
                        if key == "extra" {
                            obj.keys().all(|k| e.fields.iter().any(|f| &f.name == k))
                        } else {
                            e.fields.iter().all(|f| f.accepts(obj.get(&f.name)))
                        }
                    })
                };
                if e.array {
                    body.as_array()
                        .is_some_and(|rows| !rows.is_empty() && rows.iter().all(valid))
                } else {
                    valid(&body)
                }
            }))
        }
        _ => unreachable!(),
    }
}

impl Scanner for Lab {
    fn descriptor(&self) -> Engine {
        Engine {
            id: "apiLab".into(),
            capabilities: vec!["apiLab".into()],
            parameters: vec![],
            timeout_ms: 2000,
            ..Inventory.descriptor()
        }
    }

    fn run(&self, ctx: Context<'_>) -> Result<Report, &'static str> {
        let config = ctx.plan.api.as_ref().ok_or("scope")?;
        if !config.valid()
            || ctx.plan.profile != Profile::Custom
            || ctx.plan.concurrency != 1
            || !ctx.plan.engines.contains(&self.descriptor())
        {
            return Err("scope");
        }
        let mut report = Report::default();
        let mut blocked = 0;
        for (i, e, key, category, name) in config.selected() {
            crate::budget::checkpoint(ctx.cancel).map_err(|_| "resources")?;
            let (expected, observed) = evaluate(config, e, key);
            let status = match &observed {
                None => {
                    report.partial = true;
                    blocked += 1;
                    CheckStatus::Blocked
                }
                Some(value) if *value == expected => {
                    report.passed += 1;
                    CheckStatus::Passed
                }
                _ => CheckStatus::Failed,
            };
            report.cases.push(ApiCase {
                id: format!("{i}:{key}"),
                path: e.path.clone(),
                method: e.method.clone(),
                category: category.into(),
                name: name.into(),
                expected,
                observed: observed.unwrap_or_else(|| "Sin evidencia suficiente".into()),
                status,
            });
        }
        let matched = u64::from(report.passed);
        report.metrics = [
            ("matched".into(), matched),
            ("blocked".into(), blocked),
            (
                "failed".into(),
                report.cases.len() as u64 - matched - blocked,
            ),
        ]
        .into();
        Ok(report)
    }
}
