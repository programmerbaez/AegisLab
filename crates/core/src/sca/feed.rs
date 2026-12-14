use super::{
    advisory::{evaluate, newer, normalized},
    transport::{advisory_source, valid_package, Client},
    Component,
};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) struct Feed {
    client: Client,
}

impl Feed {
    pub(super) fn new() -> Self {
        Self {
            client: Client::new(),
        }
    }

    pub(super) fn refresh(&mut self, row: &mut Component, cancel: &AtomicBool) -> bool {
        if cancel.load(Ordering::Relaxed) || !valid_package(&row.ecosystem, &row.name) {
            return false;
        }
        // OSV includes RustSec for crates.io. Requirements, versions and source
        // paths stay local; only the public package identifier enters the query.
        let records = row
            .version
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .and_then(|_| self.client.osv(&row.ecosystem, &row.name, cancel));
        let complete = update(row, records.as_deref(), |kind, id| {
            self.client.get(kind, id, cancel)
        });
        complete && !cancel.load(Ordering::Relaxed)
    }
}

fn update(
    row: &mut Component,
    records: Option<&[Value]>,
    mut get: impl FnMut(&str, &str) -> Option<Value>,
) -> bool {
    if let Some(data) = get(&row.ecosystem, &row.name) {
        registry(row, &data);
    }
    let (Some(records), Some(version)) = (records, row.version.as_deref()) else {
        return false;
    };
    let (hits, incomplete) = evaluate(&row.ecosystem, &row.name, version, records);
    if !incomplete {
        row.advisories.clear();
    }
    let by_id: HashMap<_, _> = records
        .iter()
        .filter_map(|r| Some((r["id"].as_str()?, r)))
        .collect();
    let mut positions: HashMap<_, _> = row
        .advisories
        .iter()
        .enumerate()
        .map(|(i, a)| (a.id.clone(), i))
        .collect();
    for mut hit in hits {
        if hit.severity.is_none() {
            if let Some(record) = by_id.get(hit.id.as_str()) {
                let ids = std::iter::once(hit.id.as_str()).chain(
                    record["aliases"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str),
                );
                for kind in ["GHSA", "CVE"] {
                    if let Some(id) = ids.clone().find(|id| advisory_source(id) == Some(kind)) {
                        hit.severity = get(kind, id).and_then(|data| severity(kind, id, &data));
                        if hit.severity.is_some() {
                            break;
                        }
                    }
                }
            }
        }
        if let Some(&i) = positions.get(&hit.id) {
            row.advisories[i] = hit;
        } else {
            positions.insert(hit.id.clone(), row.advisories.len());
            row.advisories.push(hit);
        }
    }
    !incomplete
}

fn severity(kind: &str, id: &str, data: &Value) -> Option<String> {
    let level = |value: &Value| {
        let s = value.as_str()?.to_ascii_uppercase();
        matches!(
            s.as_str(),
            "LOW" | "MEDIUM" | "MODERATE" | "HIGH" | "CRITICAL" | "NONE"
        )
        .then_some(s)
    };
    if kind == "GHSA" {
        if data["ghsa_id"] != id || !data["withdrawn_at"].is_null() {
            return None;
        }
        return level(&data["severity"]);
    }
    let cve = data["vulnerabilities"]
        .as_array()?
        .iter()
        .map(|v| &v["cve"])
        .find(|c| c["id"] == id && c["vulnStatus"] != "Rejected")?;
    [
        "cvssMetricV40",
        "cvssMetricV31",
        "cvssMetricV30",
        "cvssMetricV2",
    ]
    .iter()
    .find_map(|key| {
        cve["metrics"][*key].as_array()?.iter().find_map(|m| {
            level(&m["cvssData"]["baseSeverity"]).or_else(|| level(&m["baseSeverity"]))
        })
    })
}

fn text(v: &Value) -> Option<&str> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 200 && !s.chars().any(char::is_control))
}

fn registry(row: &mut Component, data: &Value) {
    let eco = row.ecosystem.as_str();
    let installed = row.version.as_deref();
    let matches_name = |value: &Value| {
        text(value).is_some_and(|name| normalized(eco, name) == normalized(eco, &row.name))
    };
    let (latest, license) = match eco {
        "npm" if matches_name(&data["name"]) => {
            let v = text(&data["version"]);
            (
                v,
                (installed == v)
                    .then(|| text(&data["license"]))
                    .flatten()
                    .map(str::to_owned),
            )
        }
        "PyPI" if matches_name(&data["info"]["name"]) => {
            let info = &data["info"];
            let v = text(&info["version"]);
            let license = (installed == v)
                .then(|| text(&info["license_expression"]).or_else(|| text(&info["license"])))
                .flatten();
            (v, license.map(str::to_owned))
        }
        "crates.io" if matches_name(&data["crate"]["name"]) => {
            let license = data["versions"].as_array().and_then(|versions| {
                versions
                    .iter()
                    .find(|r| text(&r["num"]) == installed)
                    .and_then(|r| text(&r["license"]))
            });
            (
                text(&data["crate"]["max_stable_version"]),
                license.map(str::to_owned),
            )
        }
        "Packagist" => {
            let Some(versions) = data["packages"][&row.name].as_array() else {
                return;
            };
            let mut latest = None;
            let mut license = None;
            for release in versions {
                let Some(v) = text(&release["version"]) else {
                    continue;
                };
                if release.get("name").is_some() && !matches_name(&release["name"]) {
                    continue;
                }
                if installed == Some(v) {
                    if let Some(items) = release["license"].as_array() {
                        license = items
                            .iter()
                            .map(text)
                            .collect::<Option<Vec<_>>>()
                            .filter(|l| !l.is_empty())
                            .map(|l| l.join(" OR "));
                    }
                }
                if newer(eco, "0", v) && latest.is_none_or(|old| newer(eco, old, v)) {
                    latest = Some(v);
                }
            }
            (latest, license)
        }
        _ => return,
    };
    if installed.is_some() {
        if let Some(s) = license.filter(|s| !s.eq_ignore_ascii_case("UNKNOWN")) {
            row.license = Some(s);
        }
    }
    if let Some(v) = latest.filter(|v| {
        v.starts_with(|c: char| c.is_ascii_digit() || c == 'v')
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-+_!".contains(&b))
    }) {
        row.latest = Some(v.into());
        row.outdated = installed.is_some_and(|i| newer(eco, i, v));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture(eco: &str, name: &str) -> Component {
        Component {
            ecosystem: eco.into(),
            name: name.into(),
            version: Some("1.0.0".into()),
            ..Default::default()
        }
    }

    #[test]
    fn rustsec_with_validated_aliases_and_optional_sources() {
        let mut row = fixture("crates.io", "fixture");
        let records = [
            json!({"id":"RUSTSEC-2026-0001","aliases":["GHSA-../bad","CVE-1234","GHSA-xxxx-qqqq-cccc","CVE-2026-1234"],
            "affected":[{"package":{"ecosystem":"crates.io","name":"fixture"},"versions":["1.0.0"]}]}),
        ];
        let mut calls = Vec::new();
        assert!(update(&mut row, Some(&records), |kind, id| {
            calls.push(id.to_owned());
            Some(match kind {
                "crates.io" => {
                    json!({"crate":{"name":id,"max_stable_version":"1.2.0"},"versions":[{"num":"1.0.0","license":"MIT"}]})
                }
                "GHSA" => json!({"ghsa_id":"other","severity":"low"}),
                "CVE" => {
                    json!({"vulnerabilities":[{"cve":{"id":id,"metrics":{"cvssMetricV31":[{"cvssData":{"baseSeverity":"HIGH"}}]}}}]})
                }
                _ => unreachable!(),
            })
        }));
        assert_eq!(calls, ["fixture", "GHSA-xxxx-qqqq-cccc", "CVE-2026-1234"]);
        assert_eq!(row.advisories[0].severity.as_deref(), Some("HIGH"));
        assert_eq!(row.license.as_deref(), Some("MIT"));
        assert!(row.outdated);
        assert!(!update(&mut row, None, |_, _| None));
        assert_eq!(row.advisories.len(), 1);
        assert!(update(&mut row, Some(&records), |kind, id| {
            if kind == "crates.io" {
                return None;
            }
            assert_eq!(kind, "GHSA");
            Some(json!({"ghsa_id":id,"severity":"moderate"}))
        }));
        assert_eq!(row.advisories[0].severity.as_deref(), Some("MODERATE"));
        assert!(update(&mut row, Some(&[]), |_, _| None));
        assert!(row.advisories.is_empty());
    }

    #[test]
    fn registry_identity_and_installed_license() {
        let mut npm = fixture("npm", "pkg");
        registry(&mut npm, &json!({"name":"other","version":"2.0.0"}));
        assert!(npm.latest.is_none());
        registry(
            &mut npm,
            &json!({"name":"pkg","version":"2.0.0","license":"MIT"}),
        );
        assert!(npm.outdated && npm.license.is_none());
        let mut py = fixture("PyPI", "demo_pkg");
        registry(
            &mut py,
            &json!({"info":{"name":"demo-pkg","version":"1.0.0","license_expression":"BSD-3-Clause"}}),
        );
        assert_eq!(py.license.as_deref(), Some("BSD-3-Clause"));
        let mut php = fixture("Packagist", "vendor/pkg");
        registry(
            &mut php,
            &json!({"packages":{"vendor/pkg":[{"version":"1.0.0","license":["MIT"]},{"version":"v1.10.0"},{"version":"v1.9.0"},{"version":"dev-main"}]}}),
        );
        assert_eq!(php.latest.as_deref(), Some("v1.10.0"));
        assert_eq!(php.license.as_deref(), Some("MIT"));
    }
}
