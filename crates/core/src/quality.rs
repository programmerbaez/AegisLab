//! Lint léxico local. Una coincidencia no demuestra la intención del autor.
use crate::budget::checkpoint;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::{atomic::AtomicBool, LazyLock};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Review {
    FalsePositive,
    Synthetic,
    AcceptedRisk,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finding {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<Review>,
    pub id: String,
    pub description: String,
    pub technologies: Vec<String>,
    pub severity: String,
    pub confidence: String,
    pub cwe: Option<String>,
    pub recommendation: String,
    pub file: String,
    pub line: usize,
    pub evidence: String,
    pub cause: String,
    pub confirmed: bool,
}

fn language(path: &str) -> Option<&'static str> {
    Some(
        match path.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "rs" => "Rust",
            "swift" => "Swift",
            "php" => "PHP",
            "js" | "jsx" | "mjs" | "cjs" => "JavaScript",
            "ts" | "tsx" | "mts" | "cts" => "TypeScript",
            "py" | "pyw" => "Python",
            _ => return None,
        },
    )
}

pub(crate) fn supports(path: &str) -> bool {
    language(path).is_some()
}

struct Rule {
    id: &'static str,
    technologies: &'static [&'static str],
    severity: &'static str,
    confidence: &'static str,
    cwe: Option<&'static str>,
    description: &'static str,
    evidence: &'static str,
    cause: &'static str,
    recommendation: &'static str,
    confirmed: bool,
}

const TODO: Rule = Rule {
    id: "quality.todo",
    technologies: &["Rust", "Swift", "PHP", "JavaScript", "TypeScript", "Python"],
    severity: "info",
    confidence: "high",
    cwe: None,
    description: "Marcador textual de tarea",
    evidence: "Texto TODO o FIXME tras // o #.",
    cause: "El marcador podría señalar trabajo pendiente.",
    recommendation: "Comprueba el estado de la tarea y vincúlala a su seguimiento o retira el marcador obsoleto.",
    confirmed: true,
};
const PLACEHOLDER: Rule = Rule {
    id: "quality.rust.placeholder",
    technologies: &["Rust"],
    severity: "low",
    confidence: "medium",
    cwe: None,
    description: "Posible implementación pendiente",
    evidence: "Patrón de macro todo! o unimplemented!.",
    cause: "La macro puede sustituir la implementación prevista.",
    recommendation: "Implementa la rama o representa explícitamente el caso no soportado.",
    confirmed: false,
};
const DISCARD: Rule = Rule {
    id: "quality.swift.discard",
    technologies: &["Swift"],
    severity: "low",
    confidence: "medium",
    cwe: None,
    description: "Posible error descartado",
    evidence: "Asignación de try? al comodín _.",
    cause: "El resultado opcional no se conserva para distinguir éxito y error.",
    recommendation:
        "Usa do/catch si el error requiere tratamiento o documenta por qué es opcional.",
    confirmed: false,
};
const EMPTY: Rule = Rule {
    id: "quality.empty-catch",
    technologies: &["Swift", "PHP", "JavaScript", "TypeScript"],
    severity: "low",
    confidence: "medium",
    cwe: None,
    description: "Posible omisión del manejo de errores",
    evidence: "Patrón de bloque catch vacío.",
    cause: "El bloque no muestra cómo se trata la excepción.",
    recommendation:
        "Gestiona o propaga el error; si se ignora deliberadamente, documenta el motivo.",
    confirmed: false,
};
const PASS: Rule = Rule {
    id: "quality.python.except-pass",
    technologies: &["Python"],
    evidence: "Patrón de except seguido solo de pass.",
    ..EMPTY
};
const DD: Rule = Rule {
    id: "quality.laravel.dd",
    technologies: &["PHP", "Laravel (posible)"],
    severity: "low",
    confidence: "medium",
    cwe: None,
    description: "Posible depuración pendiente de retirar",
    evidence: "Patrón de llamada a dd en PHP. No confirma la presencia de Laravel.",
    cause: "Si se trata del auxiliar de depuración de Laravel, puede interrumpir el flujo normal.",
    recommendation: "Comprueba si la llamada es temporal y retírala antes de integrar el cambio.",
    confirmed: false,
};
const DEBUGGER: Rule = Rule {
    id: "quality.debugger",
    technologies: &["JavaScript", "TypeScript"],
    severity: "low",
    confidence: "medium",
    cwe: None,
    description: "Posible pausa de depuración olvidada",
    evidence: "Patrón de sentencia debugger.",
    cause: "La sentencia puede pausar el flujo con un depurador conectado.",
    recommendation: "Retira la sentencia si ya no se necesita para depurar.",
    confirmed: false,
};

// Ocultar literales sin unir identificadores ni convertir cuerpos con texto en bloques vacíos.
#[derive(Default)]
struct Lexer {
    end: Option<&'static str>,
}

impl Lexer {
    fn line(&mut self, lang: &str, line: &str, code: &mut String) -> bool {
        static MARKER: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^\s*(?:TODO|FIXME)\b").unwrap());
        code.clear();
        let python = lang == "Python";
        let mut rest = line;
        while !rest.is_empty() {
            if let Some(end) = self.end {
                if let Some(after) = rest.strip_prefix(end) {
                    self.end = None;
                    rest = after;
                } else {
                    if end != "*/" && rest.starts_with('\\') {
                        rest = &rest[1..];
                    }
                    let mut chars = rest.chars();
                    chars.next();
                    rest = chars.as_str();
                }
                continue;
            }
            if !python && rest.starts_with("/*") {
                self.end = Some("*/");
                code.push(' ');
                rest = &rest[2..];
                continue;
            }
            if !python && rest.starts_with("//") {
                return MARKER.is_match(&rest[2..]);
            }
            if (python || lang == "PHP") && rest.starts_with('#') && !rest.starts_with("#[") {
                return MARKER.is_match(&rest[1..]);
            }
            let c = rest.chars().next().unwrap();
            let quote = match c {
                '"' if (python || lang == "Swift") && rest.starts_with("\"\"\"") => "\"\"\"",
                '\'' if python && rest.starts_with("'''") => "'''",
                '"' => "\"",
                '\'' if !matches!(lang, "Rust" | "Swift") => "'",
                '`' if matches!(lang, "JavaScript" | "TypeScript" | "PHP") => "`",
                _ => {
                    code.push(c);
                    rest = &rest[c.len_utf8()..];
                    continue;
                }
            };
            code.push('@');
            self.end = Some(quote);
            rest = &rest[quote.len()..];
        }
        false
    }
}

pub(crate) fn analyze(path: &str, text: &str, cancel: &AtomicBool) -> Result<Vec<Finding>, String> {
    static MACRO: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b(?:todo|unimplemented)!\s*\(").unwrap());
    static TRY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^_\s*=\s*try\?\s+\S").unwrap());
    static CATCH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:^|})\s*catch\s*(?:\([^()]*\)\s*)?\{\s*(}|$)").unwrap());
    static EXCEPT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^except(?:\s+[^:]+)?:\s*(pass)?$").unwrap());
    static DUMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\\?dd\s*\(").unwrap());
    static DEBUG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:^|[;{])\s*debugger\s*(?:;|$|})").unwrap());

    checkpoint(cancel)?;
    let Some(lang) = language(path) else {
        return Ok(Vec::new());
    };
    let mut findings = Vec::new();
    let mut lexer = Lexer::default();
    let mut code = String::new();
    let mut catch = None;
    let mut except = None;
    let mut pass = None;
    let mut emit = |rule: &Rule, line| {
        if findings.len() == 101 {
            return true;
        }
        // De los lenguajes aplicables, informar solo el del archivo y las etiquetas potenciales.
        let technologies = rule
            .technologies
            .iter()
            .copied()
            .filter(|&tech| tech == lang || tech.ends_with(" (posible)"))
            .map(str::to_owned)
            .collect();
        findings.push(Finding {
            review: None,
            id: rule.id.into(),
            description: rule.description.into(),
            technologies,
            severity: rule.severity.into(),
            confidence: rule.confidence.into(),
            cwe: rule.cwe.map(str::to_owned),
            recommendation: rule.recommendation.into(),
            file: path.into(),
            line,
            evidence: rule.evidence.into(),
            cause: rule.cause.into(),
            confirmed: rule.confirmed,
        });
        findings.len() == 101
    };
    for (index, raw) in text.lines().enumerate() {
        checkpoint(cancel)?;
        let line = index + 1;
        let todo = lexer.line(lang, raw, &mut code);
        let s = code.trim();
        if todo && emit(&TODO, line) {
            break;
        }
        if s.is_empty() {
            continue;
        }
        if let Some(start) = catch.take() {
            if s.starts_with('}') && emit(&EMPTY, start) {
                break;
            }
        }
        if matches!(lang, "JavaScript" | "TypeScript" | "Swift" | "PHP") {
            if let Some(m) = CATCH.find(s) {
                if m.as_str().ends_with('}') {
                    if emit(&EMPTY, line) {
                        break;
                    }
                } else {
                    catch = Some(line);
                }
            }
        }
        let rule = match lang {
            "Rust" if MACRO.is_match(s) => &PLACEHOLDER,
            "Swift" if TRY.is_match(s) => &DISCARD,
            "PHP" if DUMP.is_match(s) => &DD,
            "JavaScript" | "TypeScript" if DEBUG.is_match(s) => &DEBUGGER,
            "Python" => {
                let indent = code.len() - code.trim_start().len();
                if let Some((start, depth)) = pass.take() {
                    if indent <= depth && emit(&PASS, start) {
                        break;
                    }
                }
                if let Some((start, depth)) = except.take() {
                    if indent > depth && s == "pass" {
                        pass = Some((start, depth));
                    }
                }
                if EXCEPT.is_match(s) {
                    if s.ends_with("pass") {
                        if emit(&PASS, line) {
                            break;
                        }
                    } else {
                        except = Some((line, indent));
                    }
                }
                continue;
            }
            _ => continue,
        };
        if emit(rule, line) {
            break;
        }
    }
    if let Some((start, _)) = pass {
        emit(&PASS, start);
    }
    checkpoint(cancel)?;
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_pairs() {
        let cancel = AtomicBool::new(false);
        for (path, rule, yes, no) in [
            (
                "a.rs",
                TODO,
                "// TODO: privado",
                "let a = \"// TODO: privado\";",
            ),
            ("a.rs", PLACEHOLDER, "todo!(\"privado\")", "/* todo!() */"),
            (
                "a.swift",
                DISCARD,
                "_ = try? privado()",
                "let value = try? privado()",
            ),
            ("a.swift", EMPTY, "} catch {}", "} catch { report(error) }"),
            (
                "a.php",
                EMPTY,
                "} catch (Throwable $e) {\n}",
                "} catch (Throwable $e) { throw $e; }",
            ),
            ("app/a.php", DD, "dd($privado);", "$obj->dd($privado);"),
            (
                "a.js",
                EMPTY,
                "try {} catch {}",
                "try {} catch { recover(); }",
            ),
            (
                "a.ts",
                EMPTY,
                "} catch (e: unknown) {\n}",
                "promise.catch(() => {});",
            ),
            (
                "a.tsx",
                DEBUGGER,
                "debugger;",
                "const msg = `\ndebugger;\n`;",
            ),
            ("a.jsx", DEBUGGER, "if (x) { debugger; }", "// debugger;"),
            (
                "a.py",
                PASS,
                "except ValueError:\n    pass",
                "except ValueError:\n    pass\n    recover()",
            ),
            (
                "a.py",
                TODO,
                "# FIXME: privado",
                "\"\"\"\n# FIXME: privado\n\"\"\"",
            ),
        ] {
            let result = analyze(path, &format!("\n{yes}"), &cancel).unwrap();
            assert_eq!(result.len(), 1, "{yes}");
            assert_eq!(result[0].id, rule.id);
            assert_eq!(result[0].line, 2);
            assert_eq!(result[0].confirmed, rule.confirmed);
            assert_eq!(result[0].severity, rule.severity);
            assert_eq!(result[0].confidence, rule.confidence);
            assert_eq!(result[0].cwe.as_deref(), rule.cwe);
            assert_eq!(result[0].technologies[0], language(path).unwrap());
            assert!(!result[0].evidence.contains("privado"));
            assert!(analyze(path, no, &cancel).unwrap().is_empty(), "{no}");
        }
    }

    #[test]
    fn limits_and_scope() {
        let cancel = AtomicBool::new(false);
        assert!(supports("src/a.MJS"));
        assert!(!supports("a.txt"));
        assert_eq!(
            analyze("a.rs", &"todo!();\n".repeat(120), &cancel)
                .unwrap()
                .len(),
            101
        );
        assert!(analyze("a.rs", "", &AtomicBool::new(true)).is_err());
    }
}
