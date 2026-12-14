use semver::{Version, VersionReq};
use serde_json::Value;

use super::Advisory;

pub(super) fn normalized(eco: &str, name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    match eco {
        "PyPI" => lower
            .split(['.', '_', '-'])
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-"),
        "SwiftURL" => lower.trim_end_matches('/').trim_end_matches(".git").into(),
        _ => lower,
    }
}

// Numeric releases only for ecosystems whose prerelease ordering differs
// from SemVer. Never fall back to lexical ordering for unsupported versions.
fn release(eco: &str, raw: &str) -> Option<(Version, u64)> {
    let raw = raw.trim();
    match eco {
        "PyPI" | "Packagist" => {
            let mut parts = [0; 4];
            for (i, part) in raw
                .strip_prefix(['v', 'V'])
                .unwrap_or(raw)
                .split('.')
                .enumerate()
            {
                if !part.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                *parts.get_mut(i)? = part.parse().ok()?;
            }
            Some((Version::new(parts[0], parts[1], parts[2]), parts[3]))
        }
        "crates.io" | "npm" | "SwiftURL" => {
            let mut v = Version::parse(raw.strip_prefix('v').unwrap_or(raw)).ok()?;
            v.build = semver::BuildMetadata::EMPTY;
            Some((v, 0))
        }
        _ => None,
    }
}

pub(super) fn newer(eco: &str, installed: &str, latest: &str) -> bool {
    matches!((release(eco, installed), release(eco, latest)), (Some(a), Some(b)) if b > a)
}

pub(super) fn satisfies(eco: &str, version: &str, requirement: &str) -> Option<bool> {
    let current = release(eco, version)?;
    let req = requirement.trim();
    if eco == "crates.io" {
        return Some(VersionReq::parse(req).ok()?.matches(&current.0));
    }
    if req.is_empty() || req == "*" {
        return Some(true);
    }
    let mut any = false;
    for branch in req.split("||") {
        let mut all = true;
        let mut terms = branch
            .split([',', ' '])
            .filter(|s| !s.is_empty())
            .peekable();
        terms.peek()?;
        while let Some(term) = terms.next() {
            let i = term
                .find(|c: char| !"=><!~^".contains(c))
                .unwrap_or(term.len());
            let (op, mut val) = term.split_at(i);
            if val.is_empty() {
                val = terms.next()?;
            }
            if matches!(op, "^" | "~") && matches!(eco, "npm" | "SwiftURL") {
                all &= VersionReq::parse(&format!("{op}{val}"))
                    .ok()?
                    .matches(&current.0);
                continue;
            }
            let bound = release(eco, val)?;
            all &= match op {
                "" | "=" | "==" => current == bound,
                "!=" => current != bound,
                ">=" => current >= bound,
                "<=" => current <= bound,
                ">" => current > bound,
                "<" => current < bound,
                "^" if eco == "Packagist" && bound.1 == 0 => VersionReq::parse(&format!("^{val}"))
                    .ok()?
                    .matches(&current.0),
                "~=" if eco == "PyPI" => {
                    let count = val.split('.').count();
                    current >= bound
                        && match count {
                            2 => current.0.major == bound.0.major,
                            3 => {
                                (current.0.major, current.0.minor) == (bound.0.major, bound.0.minor)
                            }
                            4 => current.0 == bound.0,
                            _ => return None,
                        }
                }
                _ => return None,
            };
        }
        any |= all;
    }
    Some(any)
}

type Hit = (String, Option<String>);

fn interval(eco: &str, version: &str, range: &Value) -> Option<Option<Hit>> {
    if !matches!(range["type"].as_str()?, "SEMVER" | "ECOSYSTEM") {
        return None;
    }
    let current = release(eco, version)?;
    let events = range["events"].as_array()?;
    let mut start = None;
    let mut previous = None;
    let mut hit = None;
    for event in events {
        let fields = event.as_object()?;
        if fields.len() != 1 {
            return None;
        }
        if let Some(raw) = event["introduced"].as_str() {
            if start.is_some() || (raw == "0" && previous.is_some()) {
                return None;
            }
            let included = if raw == "0" {
                true
            } else {
                let lower = release(eco, raw)?;
                if previous.as_ref().is_some_and(|v| v > &lower) {
                    return None;
                }
                current >= lower
            };
            start = Some((raw, included));
        } else {
            let (raw, inclusive) = match event["fixed"].as_str() {
                Some(raw) => (raw, false),
                None => (event["last_affected"].as_str()?, true),
            };
            let upper = release(eco, raw)?;
            let (lower, included) = start.take()?;
            if lower != "0" && release(eco, lower)? > upper {
                return None;
            }
            if included && (current < upper || (inclusive && current == upper)) {
                let prefix = if lower == "0" {
                    String::new()
                } else {
                    format!(">={lower}, ")
                };
                let op = if inclusive { "<=" } else { "<" };
                hit = Some((
                    format!("{prefix}{op}{raw}"),
                    (!inclusive).then(|| raw.into()),
                ));
            }
            previous = Some(upper);
        }
    }
    if let Some((lower, true)) = start {
        hit = Some((
            if lower == "0" {
                "*".into()
            } else {
                format!(">={lower}")
            },
            None,
        ));
    }
    (!events.is_empty()).then_some(hit)
}

pub(super) fn evaluate(
    eco: &str,
    name: &str,
    version: &str,
    records: &[Value],
) -> (Vec<Advisory>, bool) {
    let name = normalized(eco, name);
    let mut results = Vec::new();
    let mut incomplete = false;
    if name.is_empty()
        || version.trim().is_empty()
        || !matches!(eco, "crates.io" | "npm" | "PyPI" | "Packagist" | "SwiftURL")
    {
        return (results, true);
    }
    for record in records {
        if !record["withdrawn"].is_null() {
            incomplete |= !record["withdrawn"].is_string();
            continue;
        }
        let Some(entries) = record["affected"].as_array() else {
            incomplete = true;
            continue;
        };
        incomplete |= entries.is_empty();
        let mut matched = false;
        let mut hit = None;
        for entry in entries {
            let package = &entry["package"];
            let (Some(kind), Some(pkg)) = (package["ecosystem"].as_str(), package["name"].as_str())
            else {
                incomplete = true;
                continue;
            };
            if kind != eco || normalized(eco, pkg) != name {
                continue;
            }
            matched = true;
            let mut evidence = false;
            incomplete |= ["ranges", "versions"]
                .iter()
                .any(|key| entry.get(*key).is_some_and(|v| !v.is_array()));
            if let Some(ranges) = entry["ranges"].as_array() {
                for range in ranges {
                    evidence = true;
                    match interval(eco, version, range) {
                        Some(Some(found)) => hit = Some(found),
                        Some(None) => (),
                        None => incomplete = true,
                    }
                }
            }
            if let Some(versions) = entry["versions"].as_array() {
                for candidate in versions {
                    evidence = true;
                    match candidate.as_str() {
                        Some(v) if v == version => {
                            hit.get_or_insert((v.into(), None));
                        }
                        Some(v) if !v.trim().is_empty() => (),
                        _ => incomplete = true,
                    }
                }
            }
            incomplete |= !evidence;
        }
        incomplete |= !matched;
        let Some((affected, fixed)) = hit else {
            continue;
        };
        let Some(id) = record["id"].as_str().filter(|id| {
            id.len() <= 128
                && id.contains('-')
                && id.starts_with(|c: char| c.is_ascii_alphanumeric())
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
        }) else {
            incomplete = true;
            continue;
        };
        let severity = record["database_specific"]["severity"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned);
        results.push(Advisory {
            id: id.into(),
            affected,
            reference: format!("https://osv.dev/vulnerability/{id}"),
            fixed,
            severity,
        });
    }
    (results, incomplete)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn disjoint_osv_intervals() {
        let records = [json!({"id":"RUSTSEC-2026-0001","affected":[{
            "package":{"ecosystem":"crates.io","name":"fixture"},
            "ranges":[{"type":"SEMVER","events":[{"introduced":"0"},{"fixed":"1.2.0"},
                {"introduced":"1.9.0"},{"last_affected":"1.10.0"}]}]
        }]})];
        let check = |v| evaluate("crates.io", "fixture", v, &records);
        let (hits, incomplete) = check("1.1.9");
        assert!(!incomplete);
        assert_eq!(hits[0].fixed.as_deref(), Some("1.2.0"));
        assert_eq!(
            hits[0].reference,
            "https://osv.dev/vulnerability/RUSTSEC-2026-0001"
        );
        assert!(hits[0].severity.is_none());
        assert!(check("1.2.0").0.is_empty());
        assert_eq!(check("1.10.0").0[0].fixed, None);
        assert!(check("1.10.1").0.is_empty());
    }

    #[test]
    fn explicit_versions_and_untrusted_records() {
        let mut record = json!({"id":"GHSA-xxxx-yyyy-zzzz","database_specific":{"severity":"HIGH"},
            "affected":[{"package":{"ecosystem":"PyPI","name":"Demo__Pkg"},"versions":["2.0rc1"]}]});
        let check = |r: &Value| evaluate("PyPI", "demo.pkg", "2.0rc1", std::slice::from_ref(r));
        let (hits, incomplete) = check(&record);
        assert!(!incomplete);
        assert_eq!(hits[0].severity.as_deref(), Some("HIGH"));
        record["id"] = json!("BAD-../path");
        assert!(check(&record).0.is_empty() && check(&record).1);
        record["withdrawn"] = json!("2026-01-01T00:00:00Z");
        assert!(!check(&record).1);
    }

    #[test]
    fn unsupported_ranges_do_not_hide_known_matches() {
        let records = [json!({"id":"GHSA-xxxx-yyyy-zzzz","affected":[{
            "package":{"ecosystem":"SwiftURL","name":"https://example.org/Example.git"},
            "ranges":[{"type":"GIT","events":[{"introduced":"0"}]},
                      {"type":"SEMVER","events":[{"introduced":"1.0.0"}]}]
        }]})];
        let (hits, incomplete) =
            evaluate("SwiftURL", "https://example.org/example", "1.2.0", &records);
        assert!(incomplete);
        assert_eq!(hits[0].affected, ">=1.0.0");
        assert_eq!(hits[0].fixed, None);
    }

    #[test]
    fn numeric_order_and_requirements() {
        assert!(newer("npm", "1.9.0", "1.10.0"));
        assert!(!newer("npm", "1.0.0+a", "1.0.0+b"));
        assert!(!newer("PyPI", "1.10", "1.9"));
        assert_eq!(satisfies("crates.io", "1.4.0", "1.2"), Some(true));
        assert_eq!(satisfies("npm", "2.0.0", "^1.2.0"), Some(false));
        assert_eq!(satisfies("Packagist", "1.3.0", "^1.2"), Some(true));
        assert_eq!(satisfies("PyPI", "1.4", ">=1.2, <2"), Some(true));
        assert_eq!(satisfies("SwiftURL", "1.0.0", "main"), None);
    }
}
