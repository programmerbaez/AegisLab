//! Pairwise, deterministic comparison of persisted audit jobs.
//!
//! Identity uses engine, finding/rule ID, normalized path, and CWE (or a
//! normalized description fallback). It intentionally ignores line numbers.
//! This is not semantic matching: rule/path moves and duplicate fingerprints
//! can still change classification. Reappearance requires at least three runs.
use super::{Finding, Job, State};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Fingerprint(String, String, String, String);

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FindingChange {
    pub engine: String,
    pub rule_id: String,
    pub path: String,
    pub cwe: Option<String>,
    pub description: String,
    pub before: Option<Finding>,
    pub after: Option<Finding>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueChange {
    pub engine: String,
    pub rule_id: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    pub engine: String,
    pub before: Option<State>,
    pub after: Option<State>,
    pub incomplete: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub added: Vec<FindingChange>,
    /// Findings absent from a complete result only; missing/incomplete engines
    /// never establish resolution.
    pub resolved: Vec<FindingChange>,
    pub severity_changes: Vec<ValueChange>,
    pub confidence_changes: Vec<ValueChange>,
    pub coverage: Vec<Coverage>,
    pub result_changed: bool,
    /// Always false: reappearance cannot be inferred from only two snapshots.
    pub reappeared_available: bool,
}

fn normalize_path(path: &str) -> String {
    path.replace('\\', "/")
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect::<Vec<_>>()
        .join("/")
        .to_ascii_lowercase()
}

fn fingerprint(engine: &str, finding: &Finding) -> Fingerprint {
    Fingerprint(
        engine.trim().to_ascii_lowercase(),
        finding.id.trim().to_ascii_lowercase(),
        normalize_path(&finding.file),
        finding
            .cwe
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_ascii_lowercase)
            .unwrap_or_else(|| {
                finding
                    .description
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_ascii_lowercase()
            }),
    )
}

fn collect(job: &Job) -> BTreeMap<Fingerprint, Finding> {
    job.results
        .iter()
        .flat_map(|result| {
            result
                .findings
                .iter()
                .cloned()
                .map(move |finding| (fingerprint(&result.engine, &finding), finding))
        })
        .collect()
}

fn result_for<'a>(job: &'a Job, engine: &str) -> Option<&'a super::Outcome> {
    job.results
        .iter()
        .find(|result| result.engine.eq_ignore_ascii_case(engine))
}

fn complete(job: &Job, engine: &str) -> bool {
    result_for(job, engine)
        .is_some_and(|result| result.state == State::Completed && result.error.is_none())
}

/// Compare jobs for the same project. Findings from an incomplete run can be
/// reported as added, but absence from that run is never treated as resolved.
pub fn compare(before: &Job, after: &Job) -> Result<Comparison, &'static str> {
    if before.plan.project_id != after.plan.project_id {
        return Err("jobs belong to different projects");
    }
    let old = collect(before);
    let new = collect(after);
    let mut added = Vec::new();
    let mut resolved = Vec::new();
    let mut severity_changes = Vec::new();
    let mut confidence_changes = Vec::new();

    for (key, finding) in &new {
        if let Some(previous) = old.get(key) {
            for (left, right, output) in [
                (&previous.severity, &finding.severity, &mut severity_changes),
                (
                    &previous.confidence,
                    &finding.confidence,
                    &mut confidence_changes,
                ),
            ] {
                if left != right {
                    output.push(ValueChange {
                        engine: key.0.clone(),
                        rule_id: key.1.clone(),
                        before: left.clone(),
                        after: right.clone(),
                    });
                }
            }
        } else {
            added.push(change(key, None, Some(finding.clone())));
        }
    }

    let planned_before: BTreeSet<_> = before
        .plan
        .engines
        .iter()
        .map(|engine| engine.id.to_ascii_lowercase())
        .collect();
    let planned_after: BTreeSet<_> = after
        .plan
        .engines
        .iter()
        .map(|engine| engine.id.to_ascii_lowercase())
        .collect();
    for (key, finding) in &old {
        if !new.contains_key(key)
            && planned_after.contains(key.0.as_str())
            && complete(after, &key.0)
        {
            resolved.push(change(key, Some(finding.clone()), None));
        }
    }

    let engines: BTreeSet<_> = planned_before.union(&planned_after).collect();
    let coverage = engines
        .into_iter()
        .map(|engine| {
            let before_state = result_for(before, engine).map(|result| result.state);
            let after_state = result_for(after, engine).map(|result| result.state);
            let incomplete = !complete(before, engine) || !complete(after, engine);
            Coverage {
                engine: engine.clone(),
                before: before_state,
                after: after_state,
                incomplete,
            }
        })
        .collect();

    Ok(Comparison {
        added,
        resolved,
        severity_changes,
        confidence_changes,
        coverage,
        result_changed: before.state != after.state,
        reappeared_available: false,
    })
}

fn change(key: &Fingerprint, before: Option<Finding>, after: Option<Finding>) -> FindingChange {
    let finding = after.as_ref().or(before.as_ref());
    FindingChange {
        engine: key.0.clone(),
        rule_id: key.1.clone(),
        path: key.2.clone(),
        cwe: finding.and_then(|finding| finding.cwe.clone()),
        description: finding
            .map(|finding| finding.description.clone())
            .unwrap_or_else(|| key.3.clone()),
        before,
        after,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::{Engine, Outcome, Plan, Profile};
    use std::collections::BTreeMap;

    fn job(id: &str, findings: Vec<Finding>, state: State, result_state: State) -> Job {
        let engine = Engine {
            id: "secrets".into(),
            version: "unknown".into(),
            technologies: vec![],
            capabilities: vec![],
            requirements: vec![],
            risk: "low".into(),
            cpu_percent: 1,
            memory_mb: 1,
            timeout_ms: 1000,
            parameters: vec![],
            skip: None,
        };
        Job {
            id: id.into(),
            plan: Plan {
                database: None,
                api: None,
                auth: None,
                id: format!("plan-{id}"),
                project_id: 7,
                project: "project".into(),
                path: "/project".into(),
                profile: Profile::Custom,
                exclusions: vec![],
                engines: vec![engine],
                concurrency: 1,
            },
            state,
            progress: 100,
            elapsed_ms: 10,
            results: vec![Outcome {
                database_checks: vec![],
                cases: vec![],
                matrix: vec![],
                checks: vec![],
                findings,
                engine: "secrets".into(),
                state: result_state,
                passed: 0,
                metrics: BTreeMap::new(),
                error: None,
                elapsed_ms: 10,
            }],
        }
    }

    fn finding(line: usize, severity: &str, confidence: &str) -> Finding {
        Finding {
            review: None,
            id: "secret.rule".into(),
            description: "credential marker".into(),
            technologies: vec![],
            severity: severity.into(),
            confidence: confidence.into(),
            cwe: Some("CWE-798".into()),
            recommendation: "rotate".into(),
            file: "src\\main.rs".into(),
            line,
            evidence: "redacted".into(),
            cause: "test".into(),
            confirmed: false,
        }
    }

    #[test]
    fn line_shifts_match_and_severity_confidence_changes_are_reported() {
        let before = job(
            "before",
            vec![finding(10, "high", "medium")],
            State::Completed,
            State::Completed,
        );
        let after = job(
            "after",
            vec![finding(42, "critical", "high")],
            State::Completed,
            State::Completed,
        );
        let comparison = compare(&before, &after).unwrap();
        assert!(comparison.added.is_empty());
        assert!(comparison.resolved.is_empty());
        assert_eq!(comparison.severity_changes.len(), 1);
        assert_eq!(comparison.confidence_changes.len(), 1);
        assert_eq!(comparison.severity_changes[0].rule_id, "secret.rule");
        assert_eq!(comparison.added.len(), 0);
    }

    #[test]
    fn missing_incomplete_and_error_results_never_confirm_resolution() {
        let before = job(
            "before",
            vec![finding(10, "high", "medium")],
            State::Completed,
            State::Completed,
        );
        let mut after = job("after", vec![], State::Partial, State::Failed);
        after.results[0].error = Some("incomplete".into());
        let comparison = compare(&before, &after).unwrap();
        assert!(comparison.resolved.is_empty());
        assert!(comparison.coverage[0].incomplete);
        assert!(!comparison.reappeared_available);
    }

    #[test]
    fn absent_planned_engine_is_incomplete_and_never_confirms_resolution() {
        let before = job(
            "before",
            vec![finding(10, "high", "medium")],
            State::Completed,
            State::Completed,
        );
        let mut after = job("after", vec![], State::Completed, State::Completed);
        after.results.clear();
        let comparison = compare(&before, &after).unwrap();
        assert!(comparison.resolved.is_empty());
        assert!(comparison.coverage[0].incomplete);
        assert_eq!(comparison.coverage[0].after, None);
    }

    #[test]
    fn only_completed_engine_absence_is_resolved_and_cwe_is_retained() {
        let before = job(
            "before",
            vec![finding(10, "high", "medium")],
            State::Completed,
            State::Completed,
        );
        let after = job("after", vec![], State::Completed, State::Completed);
        let comparison = compare(&before, &after).unwrap();
        assert_eq!(comparison.resolved.len(), 1);
        assert_eq!(comparison.resolved[0].cwe.as_deref(), Some("CWE-798"));
    }

    #[test]
    fn comparison_rejects_different_projects() {
        let before = job("before", vec![], State::Completed, State::Completed);
        let mut after = job("after", vec![], State::Completed, State::Completed);
        after.plan.project_id += 1;
        assert!(compare(&before, &after).is_err());
    }
}
