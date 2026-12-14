use super::{Endpoint, Field};
use serde_json::Value;

const INVALID: &str = "Documento de API no válido o no compatible.";
const LIMIT: &str = "El documento de API supera los límites de importación.";
const DEPTH: usize = 8;
type Parsed<T> = Result<T, &'static str>;

pub(super) fn parse(raw: &str) -> Result<Vec<super::Endpoint>, &'static str> {
    if raw.len() > 256 * 1024 {
        return Err(LIMIT);
    }
    let doc: Value = serde_json::from_str(raw).map_err(|_| INVALID)?;
    let mut endpoints = Vec::new();
    if doc["openapi"].as_str().is_some_and(|v| v.starts_with("3.")) {
        openapi(&doc, false, &mut endpoints)?;
    } else if doc["swagger"] == "2.0" {
        openapi(&doc, true, &mut endpoints)?;
    } else if doc["info"]["schema"].as_str().is_some_and(|s| {
        s.ends_with("/v2.0.0/collection.json") || s.ends_with("/v2.1.0/collection.json")
    }) {
        postman(&doc, false, 0, &mut endpoints)?;
    } else {
        return Err(INVALID);
    }
    if endpoints.is_empty() {
        return Err(INVALID);
    }
    Ok(endpoints)
}

fn endpoint(path: &str, method: &str, status: Option<u16>, auth: bool) -> Parsed<Endpoint> {
    let method = method.to_ascii_uppercase();
    if !matches!(
        method.as_str(),
        "GET" | "HEAD" | "OPTIONS" | "POST" | "PUT" | "PATCH" | "DELETE"
    ) || !path.starts_with('/')
        || path.starts_with("//")
    {
        return Err(INVALID);
    }
    Ok(Endpoint {
        path: path.split(['?', '#']).next().unwrap_or_default().to_owned(),
        method,
        status: status.unwrap_or(200),
        auth,
        array: false,
        fields: Vec::new(),
        incomplete: true,
    })
}

fn openapi(doc: &Value, swagger: bool, out: &mut Vec<Endpoint>) -> Parsed<()> {
    for (path, item) in doc["paths"].as_object().ok_or(INVALID)? {
        if path.starts_with("x-") {
            continue;
        }
        for (method, op) in item.as_object().ok_or(INVALID)? {
            if method.starts_with("x-")
                || matches!(
                    method.as_str(),
                    "parameters" | "servers" | "summary" | "description"
                )
            {
                continue;
            }
            if out.len() >= 16 {
                return Err(LIMIT);
            }
            if !op.is_object() {
                return Err(INVALID);
            }
            let security = op.get("security").unwrap_or(&doc["security"]);
            let auth = security.as_array().is_some_and(|rules| {
                !rules.is_empty()
                    && rules
                        .iter()
                        .all(|r| r.as_object().is_some_and(|o| !o.is_empty()))
            });
            let success = op["responses"].as_object().and_then(|responses| {
                responses.iter().find_map(|(key, response)| {
                    let code = key.parse::<u16>().ok()?;
                    (200..300).contains(&code).then_some((code, response))
                })
            });
            let mut ep = endpoint(path, method, success.map(|s| s.0), auth)?;
            if let Some((_, response)) = success {
                let schema = if swagger {
                    &response["schema"]
                } else {
                    &response["content"]["application/json"]["schema"]
                };
                read_schema(doc, schema, &mut ep)?;
            }
            out.push(ep);
        }
    }
    Ok(())
}

// Solo punteros a esquemas del mismo documento; un ciclo agota el límite.
fn resolve<'a>(
    doc: &'a Value,
    mut node: &'a Value,
    incomplete: &mut bool,
) -> Parsed<Option<&'a Value>> {
    for depth in 0..=DEPTH {
        let Some(reference) = node.get("$ref") else {
            return Ok(Some(node));
        };
        if depth == DEPTH {
            return Err(LIMIT);
        }
        *incomplete |= node.as_object().is_some_and(|o| o.len() != 1);
        let Some(next) = reference
            .as_str()
            .and_then(|s| s.strip_prefix('#'))
            .filter(|s| s.starts_with("/components/schemas/") || s.starts_with("/definitions/"))
            .and_then(|s| doc.pointer(s))
        else {
            *incomplete = true;
            return Ok(None);
        };
        node = next;
    }
    Err(LIMIT)
}

fn unsupported(node: &Value, allowed: &[&str]) -> bool {
    node.as_object().is_none_or(|obj| {
        obj.keys().any(|key| {
            !matches!(
                key.as_str(),
                "type" | "title" | "description" | "example" | "examples" | "default"
            ) && !allowed.contains(&key.as_str())
        })
    })
}

fn read_schema(doc: &Value, schema: &Value, ep: &mut Endpoint) -> Parsed<()> {
    ep.incomplete = false;
    let Some(mut root) = resolve(doc, schema, &mut ep.incomplete)? else {
        return Ok(());
    };
    if root["type"] == "array" {
        ep.array = true;
        ep.incomplete |= unsupported(root, &["items"]);
        let Some(items) = resolve(doc, &root["items"], &mut ep.incomplete)? else {
            return Ok(());
        };
        root = items;
    }
    let Some(props) = root["properties"].as_object() else {
        ep.incomplete = true;
        return Ok(());
    };
    if props.len() > 16 {
        return Err(LIMIT);
    }
    ep.incomplete |= root["type"] != "object" || unsupported(root, &["properties", "required"]);
    let required = root["required"].as_array();
    ep.incomplete |= root.get("required").is_some() && required.is_none();
    if let Some(names) = required {
        ep.incomplete |= names
            .iter()
            .any(|n| !n.as_str().is_some_and(|s| props.contains_key(s)));
    }
    for (name, prop) in props {
        let Some(prop) = resolve(doc, prop, &mut ep.incomplete)? else {
            continue;
        };
        let kind = prop["type"].as_str().unwrap_or_default();
        let bounds = match kind {
            "string" => Some(("minLength", "maxLength")),
            "integer" | "number" => Some(("minimum", "maximum")),
            "boolean" | "object" | "array" => None,
            _ => {
                ep.incomplete = true;
                continue;
            }
        };
        let mut allowed = vec!["nullable", "x-nullable"];
        if let Some((lo, hi)) = bounds {
            allowed.extend([lo, hi]);
        }
        ep.incomplete |= unsupported(prop, &allowed);
        let mut bound = |key: &str| {
            let value = prop.get(key)?;
            let n = value
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .filter(|n| kind != "string" || *n >= 0);
            ep.incomplete |= n.is_none();
            n
        };
        let min = bounds.and_then(|(lo, _)| bound(lo));
        let max = bounds.and_then(|(_, hi)| bound(hi));
        if matches!((min, max), (Some(a), Some(b)) if a > b) {
            return Err(INVALID);
        }
        let nullable = prop.get("nullable").or_else(|| prop.get("x-nullable"));
        ep.incomplete |= nullable.is_some_and(|n| !n.is_boolean());
        ep.fields.push(Field {
            name: name.clone(),
            kind: kind.to_owned(),
            required: required
                .is_some_and(|names| names.iter().any(|n| n.as_str() == Some(name.as_str()))),
            nullable: nullable == Some(&Value::Bool(true)),
            min,
            max,
        });
    }
    Ok(())
}

fn postman_auth(node: &Value, inherited: bool) -> bool {
    node["auth"]["type"]
        .as_str()
        .map_or(inherited, |kind| !matches!(kind, "" | "noauth"))
}

fn postman(folder: &Value, inherited: bool, depth: usize, out: &mut Vec<Endpoint>) -> Parsed<()> {
    if depth > DEPTH {
        return Err(LIMIT);
    }
    let auth = postman_auth(folder, inherited);
    for item in folder["item"].as_array().ok_or(INVALID)? {
        if item.get("item").is_some() {
            postman(item, auth, depth + 1, out)?;
            continue;
        }
        if out.len() >= 16 {
            return Err(LIMIT);
        }
        let req = &item["request"];
        let path = postman_path(req.get("url").unwrap_or(req))?;
        let method = if req.is_string() {
            "GET"
        } else {
            req["method"].as_str().ok_or(INVALID)?
        };
        let success = item["response"].as_array().and_then(|responses| {
            responses.iter().find_map(|r| {
                let code = r["code"].as_u64()?;
                (200..300).contains(&code).then_some((code as u16, r))
            })
        });
        let mut ep = endpoint(&path, method, success.map(|s| s.0), postman_auth(req, auth))?;
        if let Some((_, response)) = success {
            if let Some(body) = response["body"]
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
            {
                example(&body, &mut ep)?;
            }
        }
        out.push(ep);
    }
    Ok(())
}

fn postman_path(url: &Value) -> Parsed<String> {
    if let Some(parts) = url["path"].as_array() {
        let parts = parts
            .iter()
            .map(Value::as_str)
            .collect::<Option<Vec<_>>>()
            .ok_or(INVALID)?;
        return Ok(format!("/{}", parts.join("/")));
    }
    if let Some(path) = url["path"].as_str() {
        return Ok(format!("/{}", path.trim_start_matches('/')));
    }
    let raw = url
        .as_str()
        .or_else(|| url["raw"].as_str())
        .ok_or(INVALID)?;
    let raw = raw.split(['?', '#']).next().ok_or(INVALID)?;
    if raw.starts_with('/') {
        return Ok(raw.to_owned());
    }
    let authority = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))
        .or_else(|| {
            raw.strip_prefix("{{")
                .and_then(|s| s.split_once("}}").map(|(_, tail)| tail))
        })
        .ok_or(INVALID)?;
    Ok(authority
        .find('/')
        .map_or("/", |i| &authority[i..])
        .to_owned())
}

// Un ejemplo no demuestra obligatoriedad, límites ni cobertura completa.
fn example(body: &Value, ep: &mut Endpoint) -> Parsed<()> {
    ep.array = body.is_array();
    let root = if ep.array { &body[0] } else { body };
    let Some(props) = root.as_object() else {
        return Ok(());
    };
    if props.len() > 16 {
        return Err(LIMIT);
    }
    for (name, value) in props {
        let kind = match value {
            Value::Null => continue,
            Value::String(_) => "string",
            Value::Number(n) if n.is_f64() => "number",
            Value::Number(_) => "integer",
            Value::Bool(_) => "boolean",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        };
        ep.fields.push(Field {
            name: name.clone(),
            kind: kind.to_owned(),
            required: false,
            nullable: false,
            min: None,
            max: None,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn openapi_local_array_and_security_override() {
        let doc = json!({
            "openapi": "3.0.3", "security": [{"key": []}],
            "paths": {"/pets": {
                "get": {"responses": {"404": {}, "201": {"content": {"application/json": {
                    "schema": {"type":"array","items":{"$ref":"#/components/schemas/Pet"}}
                }}}}},
                "head": {"security": [], "responses": {"204": {}}}
            }},
            "components": {"schemas": {"Pet": {
                "type":"object", "required":["name"], "properties": {
                    "name":{"type":"string","nullable":true,"minLength":1,"maxLength":20}
                }
            }}}
        });
        let eps = parse(&doc.to_string()).unwrap();
        let get = eps.iter().find(|e| e.method == "GET").unwrap();
        assert!(get.auth && get.array && !get.incomplete);
        assert_eq!(get.status, 201);
        let field = &get.fields[0];
        assert!(field.required && field.nullable);
        assert_eq!((field.min, field.max), (Some(1), Some(20)));
        let head = eps.iter().find(|e| e.method == "HEAD").unwrap();
        assert!(!head.auth && head.incomplete);
    }

    fn swagger(schema: Value) -> Value {
        json!({"swagger":"2.0","paths":{"/x":{"post":{"responses":{"200":{"schema":schema}}}}}})
    }

    #[test]
    fn swagger_numeric_bounds_and_unsupported_constraints() {
        let mut doc = swagger(json!({"$ref":"#/definitions/X"}));
        doc["definitions"] = json!({"X":{"type":"object","properties":{
            "id":{"type":"integer","minimum":-1,"maximum":8,"enum":[0,1]},
            "remote":{"$ref":"https://invalid.example/schema"}
        }}});
        let eps = parse(&doc.to_string()).unwrap();
        assert!(eps[0].incomplete);
        assert_eq!(eps[0].fields.len(), 1);
        let f = &eps[0].fields[0];
        assert_eq!((f.min, f.max), (Some(-1), Some(8)));
    }

    fn collection(items: Value) -> Value {
        json!({
            "info":{"schema":"https://schema.getpostman.com/json/collection/v2.1.0/collection.json"},
            "auth":{"type":"bearer"}, "item":items
        })
    }

    #[test]
    fn postman_keeps_only_path_and_response_shape() {
        let doc = collection(json!([{"item":[
            {"request":{"method":"GET","url":"https://user:secret@example.org/a?key=secret#secret"},
             "response":[{"code":400},{"code":202,"body":"[{\"name\":\"secret\"}]"}]},
            {"request":{"method":"PATCH","auth":{"type":"noauth"},
                "url":{"host":["secret"],"path":["b","c"],"query":[{"key":"secret"}]}}}
        ]}]));
        let eps = parse(&doc.to_string()).unwrap();
        assert_eq!(eps[0].path, "/a");
        assert_eq!(eps[0].status, 202);
        assert!(eps[0].auth && eps[0].array && eps[0].incomplete);
        assert_eq!(eps[0].fields[0].name, "name");
        assert_eq!(eps[0].fields[0].kind, "string");
        assert_eq!(eps[1].path, "/b/c");
        assert!(!eps[1].auth && eps[1].incomplete);
    }

    #[test]
    fn rejects_invalid_documents_and_overflow() {
        assert!(parse("{}").is_err());
        assert!(parse("not json").is_err());
        assert_eq!(parse(&" ".repeat(256 * 1024 + 1)).err(), Some(LIMIT));
        let mut doc = swagger(json!({"$ref":"#/definitions/X"}));
        doc["definitions"] = json!({"X":{"$ref":"#/definitions/X"}});
        assert_eq!(parse(&doc.to_string()).err(), Some(LIMIT));
        let mut props = json!({});
        for i in 0..17 {
            props[format!("p{i}")] = json!({"type":"string"});
        }
        let doc = swagger(json!({"type":"object","properties":props}));
        assert_eq!(parse(&doc.to_string()).err(), Some(LIMIT));
        let req = json!({"request":{"method":"GET","url":"{{base}}/x"}});
        let doc = collection(Value::Array(vec![req.clone(); 17]));
        assert_eq!(parse(&doc.to_string()).err(), Some(LIMIT));
        let mut nested = req;
        for _ in 0..=DEPTH {
            nested = json!({"item":[nested]});
        }
        assert_eq!(
            parse(&collection(json!([nested])).to_string()).err(),
            Some(LIMIT)
        );
    }
}
