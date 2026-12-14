use super::*;
use crate::{audit::Report, secrets};
use ring::{hmac, rand::SystemRandom};

pub(super) struct Pass {
    key: hmac::Key,
    findings: Vec<Finding>,
    hidden_paths: std::collections::HashSet<String>,
    limited: bool,
    files: u64,
}

impl Pass {
    // La clave se descarta al finalizar el motor: ni siquiera las contraseñas
    // de poca entropía admiten verificación por diccionario desde SQLite.
    fn record(&mut self, path: &str, mut finding: Finding, value: &str) {
        let mut mac = hmac::Context::with_key(&self.key);
        mac.update(finding.id.as_bytes());
        mac.update(&[0]);
        if value.is_empty() {
            mac.update(path.as_bytes());
            mac.update(&finding.line.to_le_bytes());
        } else {
            mac.update(value.as_bytes());
        }
        let tag = mac.sign();
        let token = u128::from_be_bytes(tag.as_ref()[..16].try_into().unwrap());
        finding.id.push_str(&format!(":{token:032x}"));
        if !value.is_empty() && path.contains(value) && self.hidden_paths.len() < MAX_FINDINGS {
            self.hidden_paths.insert(path.into());
        }
        finding.file = path.into();
        if let Some(old) = self.findings.iter_mut().find(|f| f.id == finding.id) {
            let rank = |f: &Finding| match f.confidence.as_str() {
                "high" => 2,
                "medium" => 1,
                _ => 0,
            };
            if rank(&finding) > rank(old) {
                *old = finding;
            }
        } else if self.findings.len() < MAX_FINDINGS {
            self.findings.push(finding);
        } else {
            self.limited = true;
        }
    }

    pub(super) fn file(&mut self, path: &str, text: &str, _meta: &Metadata, cancel: &AtomicBool) {
        self.files += 1;
        #[cfg(unix)]
        {
            use cap_std::fs::PermissionsExt;
            let mode = _meta.permissions().mode();
            let name = path.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
            let env = name == ".env"
                || (name.starts_with(".env.")
                    && !matches!(
                        name.rsplit('.').next(),
                        Some("example" | "sample" | "template" | "dist")
                    ));
            if mode & 0o002 != 0
                || (mode & 0o077 != 0
                    && (env
                        || name.ends_with(".key")
                        || name == "id_rsa"
                        || text.contains("PRIVATE KEY-----")))
            {
                self.record(path, Finding {
                    id: "secrets.permissions".into(), review: None,
                    description: "Permisos de archivo excesivos".into(),
                    technologies: vec!["Unix".into()], severity: "high".into(),
                    confidence: "high".into(), cwe: Some("CWE-732".into()),
                    recommendation: "Limita el acceso al propietario (0600 para secretos), revisa copias y rota cualquier clave expuesta.".into(),
                    file: String::new(), line: 1,
                    evidence: "Escritura pública o acceso de terceros a un archivo sensible.".into(),
                    cause: "Otros usuarios locales podrían acceder al archivo o modificarlo.".into(),
                    confirmed: false,
                }, "");
            }
        }
        secrets::inspect(path, text, false, cancel, |f, v| self.record(path, f, v));
    }
}

pub(crate) fn scan_secrets(
    root: &Scope,
    exclusions: &[String],
    cancel: &AtomicBool,
    history: bool,
) -> Result<Report, String> {
    let mut pass = Pass {
        key: hmac::Key::generate(hmac::HMAC_SHA256, &SystemRandom::new())
            .map_err(|_| ROOT_ERROR)?,
        findings: vec![],
        hidden_paths: Default::default(),
        limited: false,
        files: 0,
    };
    let user = filters(exclusions, cancel)?;
    let git_limited = !user.matched(".git", true).is_ignore()
        && git::scan(root, history, cancel, |path, text| {
            if history != text.is_some()
                || path.len() > 1024
                || path.starts_with('/')
                || path.split('/').any(|s| !valid_name(s) || excluded(s))
                || user.matched_path_or_any_parents(path, false).is_ignore()
            {
                return;
            }
            pass.files += u64::from(history);
            secrets::inspect(path, text.unwrap_or_default(), true, cancel, |f, v| {
                pass.record(path, f, v)
            });
        });
    if !history {
        let scan = traverse(
            root,
            exclusions,
            cancel,
            &HashMap::new(),
            None,
            Some(&mut pass),
            None,
        )?;
        pass.limited |= scan.limited;
    }
    check(cancel)?;
    pass.limited |= git_limited;
    for finding in &mut pass.findings {
        if pass.hidden_paths.len() == MAX_FINDINGS
            || pass.hidden_paths.contains(&finding.file)
            || finding.file.contains(['=', '@', ':'])
            || finding
                .file
                .split('/')
                .any(|part| part.len() >= 20 && part.contains(|c: char| c.is_ascii_digit()))
        {
            finding.file = "[…]".into();
        }
    }
    pass.findings
        .sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
    Ok(Report {
        partial: pass.limited || pass.files == 0,
        metrics: std::collections::BTreeMap::from([
            ("files".into(), pass.files),
            ("findings".into(), pass.findings.len() as u64),
            ("limited".into(), pass.limited as u64),
        ]),
        findings: pass.findings,
        ..Report::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::ZlibEncoder, Compression};
    use std::{fs, io::Write};

    #[test]
    fn history_is_explicit_filtered_and_redacted() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let scope = Scope::open(&root).unwrap();
        let cancel = AtomicBool::new(false);
        let synthetic = "Fictitious-98xy_Z!88";
        let blob = format!("password='{synthetic}'");
        let tree = [b"100644 old.ini\0".as_slice(), &[3; 20]].concat();
        let commit = format!("tree {}\n\nfixture", "02".repeat(20));
        for (byte, kind, body) in [
            (1, "commit", commit.as_bytes()),
            (2, "tree", tree.as_slice()),
            (3, "blob", blob.as_bytes()),
        ] {
            let hex = format!("{byte:02x}");
            let dir = root.join(".git/objects").join(&hex);
            fs::create_dir_all(&dir).unwrap();
            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
            write!(encoder, "{kind} {}\0", body.len()).unwrap();
            encoder.write_all(body).unwrap();
            fs::write(dir.join(hex.repeat(19)), encoder.finish().unwrap()).unwrap();
        }
        assert!(scan_secrets(&scope, &[], &cancel, false)
            .unwrap()
            .findings
            .is_empty());
        assert!(scan_secrets(&scope, &["old.ini".into()], &cancel, true)
            .unwrap()
            .findings
            .is_empty());
        let report = scan_secrets(&scope, &[], &cancel, true).unwrap();
        assert!(!report.partial);
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].file, "old.ini");
        assert!(!serde_json::to_string(&report.findings)
            .unwrap()
            .contains(synthetic));
        fs::write(root.join(format!("{synthetic}.env")), blob).unwrap();
        let report = scan_secrets(&scope, &[], &cancel, false).unwrap();
        assert!(report.findings.len() >= 2);
        assert!(report.findings.iter().all(|f| f.file == "[…]"));
    }
}
