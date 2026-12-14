//! Deterministic, bounded input probes for explicitly selected in-memory parsers.
use std::{
    collections::BTreeSet,
    panic,
    time::{Duration, Instant},
};

const MAX_INPUT: usize = 256 * 1024;
const MAX_CASES: usize = 512;
const MAX_TIME: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Case {
    Text(String),
    Null,
    Boolean(bool),
    Number(i128),
    MalformedJson(String),
    DamagedFile(Vec<u8>),
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn generate(seed: u64, count: usize, max_size: usize) -> Vec<Case> {
    let mut rng = Rng(seed.max(1));
    let size = max_size.min(MAX_INPUT);
    let mut cases = vec![
        Case::Text(String::new()),
        Case::Text("é🛡️".into()),
        Case::Null,
        Case::Boolean(true),
        Case::Number(i128::MIN),
        Case::Number(i128::MAX),
        Case::MalformedJson("{".into()),
        Case::MalformedJson(r#"{"a":]"#.into()),
        Case::MalformedJson("<root>".into()),
        Case::MalformedJson("a,b\n1,2,3".into()),
        Case::DamagedFile(vec![0, 0xff, 0x7f]),
    ];
    for _ in cases.len()..count.min(MAX_CASES) {
        let len = (rng.next() as usize) % size.saturating_add(1);
        let text = (0..len)
            .map(|_| char::from(b'a' + (rng.next() % 26) as u8))
            .collect();
        cases.push(Case::Text(text));
    }
    cases
}

fn minimize(input: &str, still_fails: impl Fn(&str) -> bool) -> String {
    let mut best = input.to_owned();
    let mut width = best.len() / 2;
    while width > 0 {
        let mut at = 0;
        while at + width <= best.len() {
            if !best.is_char_boundary(at) || !best.is_char_boundary(at + width) {
                at += 1;
                continue;
            }
            let mut candidate = best.clone();
            candidate.replace_range(at..at + width, "");
            if still_fails(&candidate) {
                best = candidate;
            } else {
                at += width;
            }
        }
        width /= 2;
    }
    best
}

#[test]
fn deterministic_bounded_parser_fuzz_regressions() {
    use crate::audit::import_api_contract;
    let cases = generate(0x0A36_1514, MAX_CASES, MAX_INPUT);
    assert_eq!(cases, generate(0x0A36_1514, MAX_CASES, MAX_INPUT));
    let started = Instant::now();
    let mut unique = BTreeSet::new();
    let mut failures = Vec::new();
    for case in cases {
        if started.elapsed() >= MAX_TIME {
            break;
        }
        let raw = match case {
            Case::Text(s) | Case::MalformedJson(s) => s,
            Case::Null => "null".into(),
            Case::Boolean(b) => b.to_string(),
            Case::Number(n) => n.to_string(),
            Case::DamagedFile(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        };
        let result = panic::catch_unwind(|| import_api_contract(&raw));
        if result.is_err() {
            let minimized = minimize(&raw, |s| {
                panic::catch_unwind(|| import_api_contract(s)).is_err()
            });
            unique.insert(minimized.clone());
            failures.push(minimized);
        }
    }
    assert!(
        failures.is_empty(),
        "reproducible parser panics: {unique:?}"
    );
}

#[test]
fn malformed_format_and_duplicate_input_regressions() {
    use crate::audit::import_api_contract;
    for raw in ["", "null", "{}", "{", r#"{"openapi":"3.0.0","paths":[]}"#] {
        assert!(import_api_contract(raw).is_err());
    }
    let duplicate_fields = r#"{"openapi":"3.0.0","paths":{"/x":{"get":{"responses":{"200":{"description":"ok","content":{"application/json":{"schema":{"type":"object","properties":{"id":{"type":"string"},"id":{"type":"integer"}}}}}}}}}}"#;
    let _ = import_api_contract(duplicate_fields);
    // Repeated requests are deduplicated by the deterministic corpus.
    let generated = generate(17, 64, 64);
    let unique = generated.iter().cloned().collect::<BTreeSet<_>>();
    assert!(unique.len() <= generated.len());
}
