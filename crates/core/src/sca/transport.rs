//! Solo metadatos públicos; sin redirecciones ni proxy del entorno.
use crate::budget::checkpoint;
use regex::Regex;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{atomic::AtomicBool, LazyLock},
    time::{Duration, Instant},
};
use ureq::{http::Response, Agent, Body, Error};

const OSV: &str = "https://api.osv.dev/v1/query";
const NVD: &str = "https://services.nvd.nist.gov/rest/json/cves/2.0?cveId=";
const GH: &str = "https://api.github.com/advisories/";
const NPM: &str = "https://registry.npmjs.org/";
const CRATES: &str = "https://crates.io/api/v1/crates/";
const PYPI: &str = "https://pypi.org/pypi/";
const PACKAGIST: &str = "https://repo.packagist.org/p2/";
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const PAGES: usize = 4;

pub(super) fn valid_package(eco: &str, name: &str) -> bool {
    static PATTERNS: LazyLock<[Regex; 5]> = LazyLock::new(|| {
        [
        r"^(?:@[a-z0-9-][a-z0-9._-]*/)?[a-z0-9-][a-z0-9._-]*$",
        r"^[a-zA-Z][a-zA-Z0-9_-]{0,63}$",
        r"^[a-zA-Z0-9](?:[a-zA-Z0-9._-]*[a-zA-Z0-9])?$",
        r"^[a-z0-9](?:[_.-]?[a-z0-9]+)*/[a-z0-9](?:(?:[_.]|--?)?[a-z0-9]+)*$",
        r"^https://github\.com/[a-zA-Z0-9](?:-?[a-zA-Z0-9]){0,38}/[a-zA-Z0-9_-][a-zA-Z0-9._-]{0,99}$",
    ].map(|s| Regex::new(s).unwrap())
    });
    let i = match eco {
        "npm" if !matches!(name, "node_modules" | "favicon.ico") => 0,
        "crates.io" => 1,
        "PyPI" => 2,
        "Packagist" => 3,
        "SwiftURL" => 4,
        _ => return false,
    };
    name.len() <= 214 && PATTERNS[i].is_match(name)
}

pub(super) fn advisory_source(id: &str) -> Option<&'static str> {
    static CVE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^CVE-[0-9]{4}-[0-9]{4,19}$").unwrap());
    static GHSA: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^GHSA(?:-[23456789cfghjmpqrvwx]{4}){3}$").unwrap());
    if CVE.is_match(id) {
        Some("CVE")
    } else if GHSA.is_match(id) {
        Some("GHSA")
    } else {
        None
    }
}

fn endpoint(kind: &str, id: &str) -> Option<(&'static str, String)> {
    if advisory_source(id) == Some(kind) {
        return Some((if kind == "CVE" { NVD } else { GH }, id.into()));
    }
    if !valid_package(kind, id) {
        return None;
    }
    Some(match kind {
        "npm" => (NPM, format!("{}/latest", id.replace('/', "%2F"))),
        "PyPI" => (PYPI, format!("{id}/json")),
        "Packagist" => (PACKAGIST, format!("{id}.json")),
        "crates.io" => (CRATES, id.into()),
        _ => return None,
    })
}

pub(super) struct Client {
    agent: Agent,
    remaining: usize,
    deadline: Instant,
    next: HashMap<&'static str, Instant>,
}

impl Client {
    pub(super) fn new() -> Self {
        let config = Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .proxy(None)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(5)))
            .user_agent("AegisLab/public-metadata")
            .build();
        Self {
            agent: Agent::new_with_config(config),
            remaining: 120,
            deadline: Instant::now() + Duration::from_secs(65),
            next: HashMap::new(),
        }
    }

    pub(super) fn get(&mut self, kind: &str, id: &str, cancel: &AtomicBool) -> Option<Value> {
        let (base, suffix) = endpoint(kind, id)?;
        self.request(base, cancel, |agent| {
            agent.get(format!("{base}{suffix}")).call()
        })
    }

    pub(super) fn osv(
        &mut self,
        ecosystem: &str,
        name: &str,
        cancel: &AtomicBool,
    ) -> Option<Vec<Value>> {
        pages(ecosystem, name, |body| {
            self.request(OSV, cancel, |agent| {
                agent
                    .post(OSV)
                    .header("Content-Type", "application/json")
                    .send(body.as_str())
            })
        })
    }

    fn request(
        &mut self,
        base: &'static str,
        cancel: &AtomicBool,
        send: impl Fn(&Agent) -> Result<Response<Body>, Error>,
    ) -> Option<Value> {
        let spacing = Duration::from_millis(match base {
            NVD => 6100,
            CRATES => 1000,
            _ => 250,
        });
        for attempt in 0..3 {
            let next = self.next.entry(base).or_insert_with(Instant::now);
            if self.remaining == 0 || *next >= self.deadline {
                return None;
            }
            loop {
                checkpoint(cancel).ok()?;
                let now = Instant::now();
                if now >= self.deadline {
                    return None;
                }
                if now >= *next {
                    break;
                }
                std::thread::sleep((*next - now).min(Duration::from_millis(25)));
            }
            self.remaining -= 1;
            *next = Instant::now() + spacing;
            let mut delay = Duration::from_secs(1 << attempt);
            let result = send(&self.agent).and_then(|mut response| {
                let status = response.status();
                if status.as_u16() == 429 || status.is_server_error() {
                    if let Some(header) = response.headers().get("Retry-After") {
                        // Si es una fecha o no se puede interpretar, omitir esta fuente.
                        let seconds = header
                            .to_str()
                            .ok()
                            .and_then(|s| s.trim().parse::<u64>().ok())
                            .unwrap_or(u64::MAX);
                        delay = delay.max(Duration::from_secs(seconds));
                    } else if status.as_u16() == 429 {
                        // Sin ventana publicada, no insistir durante esta actualización.
                        delay = Duration::MAX;
                    }
                    return Ok(None);
                }
                if status.as_u16() != 200 {
                    return Err(Error::StatusCode(status.as_u16()));
                }
                response
                    .body_mut()
                    .with_config()
                    .limit(MAX_BYTES)
                    .read_to_vec()
                    .map(Some)
            });
            checkpoint(cancel).ok()?;
            match result {
                Ok(Some(bytes)) => return serde_json::from_slice(&bytes).ok(),
                Ok(None)
                | Err(
                    Error::Timeout(_)
                    | Error::HostNotFound
                    | Error::ConnectionFailed
                    | Error::Io(_),
                ) => {
                    *next = (*next).max(Instant::now().checked_add(delay).unwrap_or(self.deadline));
                    if delay > Duration::from_secs(3) {
                        return None;
                    }
                }
                Err(_) => return None,
            }
        }
        None
    }
}

fn pages(
    ecosystem: &str,
    name: &str,
    mut post: impl FnMut(String) -> Option<Value>,
) -> Option<Vec<Value>> {
    if !valid_package(ecosystem, name) {
        return None;
    }
    let mut query = json!({"package": {"ecosystem": ecosystem, "name": name}});
    let mut vulns = Vec::new();
    for _ in 0..PAGES {
        let mut page = post(query.to_string())?;
        let obj = page.as_object_mut()?;
        if let Some(items) = obj.remove("vulns") {
            let Value::Array(items) = items else {
                return None;
            };
            for item in items {
                if item["id"].as_str()?.is_empty() {
                    return None;
                }
                vulns.push(item);
            }
        } else if !obj.is_empty() {
            return None;
        }
        let Some(token) = obj.get("next_page_token") else {
            return Some(vulns);
        };
        let token = token.as_str()?;
        if token.is_empty() {
            return Some(vulns);
        }
        if token.len() > 4096 || query["page_token"] == token {
            return None;
        }
        query["page_token"] = json!(token);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_identifiers() {
        for (kind, id, base, suffix) in [
            ("npm", "@scope/name", NPM, "@scope%2Fname/latest"),
            ("npm", "name", NPM, "name/latest"),
            ("PyPI", "pkg-name", PYPI, "pkg-name/json"),
            ("crates.io", "crate_name", CRATES, "crate_name"),
            ("Packagist", "vendor/name", PACKAGIST, "vendor/name.json"),
            ("GHSA", "GHSA-xxxx-qqqq-cccc", GH, "GHSA-xxxx-qqqq-cccc"),
            ("CVE", "CVE-2026-1234", NVD, "CVE-2026-1234"),
        ] {
            assert_eq!(endpoint(kind, id), Some((base, suffix.into())));
        }
        for url in [
            "http://registry.npmjs.org/name/latest",
            "https://registry.npmjs.org.evil/name/latest",
            "https://registry.npmjs.org/../latest",
            "https://registry.npmjs.org/foo%2Fbar/latest",
            "https://services.nvd.nist.gov/rest/json/cves/2.0?cveId=CVE-2026-1234&extra=1",
        ] {
            assert_eq!(endpoint("npm", url), None);
        }
        assert!(endpoint("CVE", "CVE-2026-1234&extra=1").is_none());
        assert!(endpoint("GHSA", "GHSA-invalid").is_none());
        assert!(pages("npm", "https://example.org", |_| unreachable!()).is_none());
    }

    #[test]
    fn complete_package_pages_only() {
        let package = json!({"ecosystem":"npm","name":"@scope/name"});
        let mut count = 0;
        let result = pages("npm", "@scope/name", |text| {
            let body: Value = serde_json::from_str(&text).unwrap();
            count += 1;
            if count == 1 {
                assert_eq!(body, json!({"package":package}));
                Some(json!({"vulns":[{"id":"a"}],"next_page_token":"next"}))
            } else {
                assert_eq!(body, json!({"package":package,"page_token":"next"}));
                Some(json!({"vulns":[{"id":"b"}]}))
            }
        });
        assert_eq!(result.unwrap(), vec![json!({"id":"a"}), json!({"id":"b"})]);
        assert_eq!(pages("npm", "pkg", |_| Some(json!({}))), Some(vec![]));
        let mut n = 0;
        assert!(pages("npm", "pkg", |_| {
            n += 1;
            Some(json!({"vulns":[{"id":"a"}],"next_page_token":n.to_string()}))
        })
        .is_none());
        assert_eq!(n, PAGES);
        assert!(pages("npm", "pkg", |_| Some(json!({"vulns":null}))).is_none());
    }

    #[test]
    fn controlled_http_responses_and_limits() {
        let cancel = AtomicBool::new(false);
        let mut client = Client::new();
        let reply = |status, data: Vec<u8>| {
            Ok(Response::builder()
                .status(status)
                .header("Retry-After", "120")
                .body(Body::builder().data(data))
                .unwrap())
        };
        assert_eq!(
            client.request(GH, &cancel, |_| reply(200, b"{}".to_vec())),
            Some(json!({}))
        );
        assert!(client
            .request(NPM, &cancel, |_| reply(302, b"{}".to_vec()))
            .is_none());
        assert!(client
            .request(PYPI, &cancel, |_| reply(
                200,
                vec![b'0'; MAX_BYTES as usize + 1]
            ))
            .is_none());
        for (base, status) in [(OSV, 429), (NVD, 503)] {
            assert!(client
                .request(base, &cancel, |_| reply(status, vec![]))
                .is_none());
            assert!(client.request(base, &cancel, |_| unreachable!()).is_none());
        }
        assert!(client
            .request(CRATES, &cancel, |_| Ok(Response::builder()
                .status(429)
                .body(Body::builder().data(vec![]))
                .unwrap()))
            .is_none());
        assert!(client
            .request(CRATES, &cancel, |_| unreachable!())
            .is_none());
        assert!(client
            .request(PACKAGIST, &AtomicBool::new(true), |_| unreachable!())
            .is_none());
        client.remaining = 0;
        assert!(client
            .request(PACKAGIST, &cancel, |_| unreachable!())
            .is_none());
        client.remaining = 1;
        client.deadline = Instant::now();
        assert!(client
            .request(PACKAGIST, &cancel, |_| unreachable!())
            .is_none());
    }
}
