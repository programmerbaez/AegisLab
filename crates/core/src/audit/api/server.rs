use super::{Endpoint, Field, Fixture};
use serde_json::{json, Map, Value};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Request {
    Read,
    Unsupported,
    Anonymous,
    Forbidden,
    Exception,
    Page(usize),
    Query(u8, u8),
    Frame,
    Close,
    Lower,
    Upper,
    Null,
    Omit,
}

// Estado privado por caso, incluso para cuotas y tramas. Sin despacho por URL.
pub(super) struct Server<'a> {
    endpoint: &'a Endpoint,
    broken: bool,
    count: u8,
    closed: bool,
}

impl<'a> Server<'a> {
    pub(super) fn new(endpoint: &'a Endpoint, fixture: Fixture) -> Self {
        Self {
            endpoint,
            broken: fixture == Fixture::Incorrect,
            count: 0,
            closed: false,
        }
    }

    pub(super) fn handle(&mut self, request: Request) -> (u16, Value) {
        use Request::*;
        self.count += 1;
        let e = self.endpoint;
        if !self.broken {
            if self.closed {
                return (1006, Value::Null);
            }
            if self.count > 3 {
                return (429, Value::Null);
            }
            match request {
                Unsupported => return (405, Value::Null),
                Anonymous if e.auth => return (401, Value::Null),
                Forbidden if e.auth => return (403, Value::Null),
                Query(depth, cost) if depth > 4 || cost > 20 => return (400, Value::Null),
                _ => {}
            }
        }
        match request {
            Close => {
                self.closed = true;
                return (1000, Value::Null);
            }
            Frame => return (101, json!("eco")),
            Exception => {
                return (
                    500,
                    if self.broken {
                        json!({"trace":"synthetic"})
                    } else {
                        json!({"error":"internal"})
                    },
                )
            }
            Page(index) => {
                let offset = if self.broken { 0 } else { index * 2 };
                return (
                    e.status,
                    json!([1, 2, 3]
                        .into_iter()
                        .skip(offset)
                        .take(2)
                        .collect::<Vec<_>>()),
                );
            }
            _ => {}
        }
        let mut row = Map::new();
        for f in &e.fields {
            if request == Omit && (!f.required || self.broken) {
                continue;
            }
            let value = if request == Null && (f.nullable || self.broken) {
                Value::Null
            } else if self.broken && request == Read {
                if f.kind == "boolean" {
                    json!(0)
                } else {
                    json!(false)
                }
            } else {
                sample(f, request, self.broken)
            };
            row.insert(f.name.clone(), value);
        }
        if self.broken {
            row.insert("internal.debug".into(), json!(self.count));
        }
        let body = if e.method == "HEAD" || matches!(e.status, 204 | 304) {
            Value::Null
        } else if e.array {
            json!([row])
        } else {
            Value::Object(row)
        };
        (
            if self.broken && request == Read && self.count == 1 && e.status != 502 {
                502
            } else if self.broken && request == Read && self.count == 1 {
                500
            } else {
                e.status
            },
            body,
        )
    }
}

fn sample(field: &Field, request: Request, broken: bool) -> Value {
    let delta = i64::from(broken);
    let n = match (request, field.min, field.max) {
        (Request::Lower, Some(m), _) => i64::from(m) - delta,
        (Request::Upper, _, Some(m)) => i64::from(m) + delta,
        (_, min, max) => i64::from(min.or(max).unwrap_or(1)),
    };
    match field.kind.as_str() {
        "string" => json!("x".repeat(n.max(0) as usize)),
        "integer" | "number" => json!(n),
        "array" => json!([]),
        "object" => json!({}),
        _ => json!(true),
    }
}
