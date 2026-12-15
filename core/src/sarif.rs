//! SARIF 2.1.0 export for finding and diagnostic facts
//! (capability catalog X4 first slice —
//! `docs/planning/capability-extensions.md`; see
//! `docs/decisions/sarif-export.md`).
//!
//! The emitter consumes `(fact_type, Fact)` pairs — finding families
//! plus `diagnostic` facts — and produces a SARIF log document:
//!
//! - `ruleId` is the fact-type discriminator for findings
//!   (`dead_store`, `uninitialized_use`, ...) and
//!   `diagnostic.<kind>` for diagnostics, matching the stable
//!   `producer.rule` direction of the proposed diagnostics v2
//!   (`docs/decisions/diagnostics-model.md`) without depending on the
//!   unimplemented `rule_id` field.
//! - `partialFingerprints["strata/finding"]` carries the X3
//!   `FindingKey` rendering so SARIF consumers get the same stable
//!   identity baselines use.
//! - `level` maps certainty/severity: definite `uninitialized_use` and
//!   `Severity::Error` diagnostics → `error`, warnings and possible
//!   findings → `warning`, info → `note`, unknown → `none`.
//! - Facts without source positions (`unreachable_block`,
//!   `dead_branch`) emit results without `region` — valid SARIF.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::diagnostics::Severity;
use crate::fact_store::Fact;
use crate::findings::{finding_key, FindingKey};

/// SARIF schema URL advertised in `$schema`.
pub const SARIF_SCHEMA: &str =
    "https://json.sarifweb.azurewebsites.net/schemas/sarif-log-2.1.0.json";
/// SARIF spec version emitted in `version`.
pub const SARIF_VERSION: &str = "2.1.0";
/// `informationUri` of the tool driver.
pub const STRATA_INFORMATION_URI: &str = "https://github.com/syntacticsinner/strata";

/// One extracted SARIF result before assembly.
struct ResultParts {
    rule_id: String,
    level: &'static str,
    message: String,
    /// Artifact URI (provenance source or diagnostic file).
    uri: Option<String>,
    /// 0-based start position, converted to SARIF's 1-based region.
    row: Option<usize>,
    col: Option<usize>,
    end_row: Option<usize>,
    end_col: Option<usize>,
    /// Stable finding identity for `partialFingerprints`.
    fingerprint: Option<String>,
    /// Producer for `properties.strata.producer`.
    producer: Option<String>,
}

fn finding_message(fact: &Fact) -> Option<(String, String)> {
    // (rule suffix already known via fact_type; return message + subject)
    Some(match fact {
        Fact::DeadStore {
            function, variable, ..
        } => (
            format!("dead store '{variable}'"),
            format!("in function {function}"),
        ),
        Fact::UnusedVariable {
            function, variable, ..
        } => (
            format!("variable '{variable}' is never read"),
            format!("in function {function}"),
        ),
        Fact::UnreachableBlock {
            function, block, ..
        } => (
            format!("basic block {block} is unreachable"),
            format!("in function {function}"),
        ),
        Fact::DeadBranch {
            function,
            from,
            to,
            guard,
            ..
        } => {
            let guard_text = serde_json::to_string(guard).unwrap_or_else(|_| "?".into());
            let guard_text: String = guard_text.chars().take(120).collect();
            (
                format!("branch {from} -> {to} is dead (guard: {guard_text})"),
                format!("in function {function}"),
            )
        }
        Fact::TaintedUse {
            function,
            variable,
            call_context,
            ..
        } => {
            let sink = if call_context.is_empty() {
                String::new()
            } else {
                format!(" (sink: {})", call_context.join(", "))
            };
            (
                format!("variable '{variable}' may carry tainted data{sink}"),
                format!("in function {function}"),
            )
        }
        Fact::NullUse {
            function,
            variable,
            call_context,
            ..
        } => {
            let sink = if call_context.is_empty() {
                String::new()
            } else {
                format!(" (sink: {})", call_context.join(", "))
            };
            (
                format!("variable '{variable}' is provably null at use{sink}"),
                format!("in function {function}"),
            )
        }
        Fact::NoneUse {
            analysis,
            function,
            variable,
            call_context,
            ..
        } => {
            let sink = if call_context.is_empty() {
                String::new()
            } else {
                format!(" (sink: {})", call_context.join(", "))
            };
            let state = if analysis == "maybe-option-none-analysis" {
                "may be `None`"
            } else {
                "is provably `None`"
            };
            (
                format!("variable '{variable}' {state} at use{sink}"),
                format!("in function {function}"),
            )
        }
        Fact::ErrUse {
            analysis,
            function,
            variable,
            call_context,
            ..
        } => {
            let sink = if call_context.is_empty() {
                String::new()
            } else {
                format!(" (sink: {})", call_context.join(", "))
            };
            let state = if analysis == "maybe-result-err-analysis" {
                "may be `Err`"
            } else {
                "is provably `Err`"
            };
            (
                format!("variable '{variable}' {state} at use{sink}"),
                format!("in function {function}"),
            )
        }
        Fact::UninitializedUse {
            function,
            variable,
            definite,
            ..
        } => (
            if *definite {
                format!("variable '{variable}' is used uninitialized")
            } else {
                format!("variable '{variable}' may be used uninitialized")
            },
            format!("in function {function}"),
        ),
        _ => return None,
    })
}

fn severity_level(severity: &Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "note",
        Severity::Unknown => "none",
    }
}

/// Extract SARIF result parts from one fact, or `None` when the fact
/// family is not exported (non-finding, non-diagnostic facts).
fn parts_for(fact_type: &str, fact: &Fact) -> Option<ResultParts> {
    if fact_type == "diagnostic" {
        let Fact::Diagnostic {
            diagnostic,
            provenance,
            ..
        } = fact
        else {
            return None;
        };
        let kind = serde_json::to_value(diagnostic.kind)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "unknown".into());
        let producer = if diagnostic.producer.is_empty() {
            (!provenance.producer.is_empty()).then(|| provenance.producer.clone())
        } else {
            Some(diagnostic.producer.clone())
        };
        return Some(ResultParts {
            rule_id: format!("diagnostic.{kind}"),
            level: severity_level(&diagnostic.severity),
            message: diagnostic.message.clone(),
            uri: Some(diagnostic.file.clone()),
            row: Some(diagnostic.row),
            col: Some(diagnostic.col),
            end_row: diagnostic.end_row,
            end_col: diagnostic.end_col,
            fingerprint: None,
            producer,
        });
    }

    let (message, context) = finding_message(fact)?;
    let (row, col, end_row, end_col) = match fact {
        Fact::DeadStore { row, col, .. } | Fact::UnusedVariable { row, col, .. } => {
            (Some(*row), Some(*col), None, None)
        }
        Fact::TaintedUse {
            use_row, use_col, ..
        }
        | Fact::NullUse {
            use_row, use_col, ..
        }
        | Fact::NoneUse {
            use_row, use_col, ..
        }
        | Fact::ErrUse {
            use_row, use_col, ..
        }
        | Fact::UninitializedUse {
            use_row, use_col, ..
        } => (Some(*use_row), Some(*use_col), None, None),
        _ => (None, None, None, None),
    };
    let level = match fact {
        Fact::UninitializedUse { definite: true, .. } => "error",
        _ => "warning",
    };
    let fingerprint = finding_key(fact, fact_type).map(|k: FindingKey| {
        format!(
            "{}|{}|{}|{}",
            k.fact_type, k.function, k.subject, k.qualifier
        )
    });
    let provenance_source = match fact {
        Fact::DeadStore { provenance, .. }
        | Fact::UnusedVariable { provenance, .. }
        | Fact::UnreachableBlock { provenance, .. }
        | Fact::DeadBranch { provenance, .. }
        | Fact::TaintedUse { provenance, .. }
        | Fact::NullUse { provenance, .. }
        | Fact::NoneUse { provenance, .. }
        | Fact::ErrUse { provenance, .. }
        | Fact::UninitializedUse { provenance, .. } => provenance.source.clone(),
        _ => String::new(),
    };
    Some(ResultParts {
        rule_id: fact_type.to_string(),
        level,
        message: format!("{message} {context}"),
        uri: (!provenance_source.is_empty()).then_some(provenance_source),
        row,
        col,
        end_row,
        end_col,
        fingerprint,
        producer: None,
    })
}

fn region(p: &ResultParts) -> Option<Value> {
    let row = p.row?;
    let mut region = Map::new();
    region.insert("startLine".into(), json!(row + 1));
    if let Some(col) = p.col {
        region.insert("startColumn".into(), json!(col + 1));
    }
    if let Some(er) = p.end_row {
        region.insert("endLine".into(), json!(er + 1));
    }
    if let Some(ec) = p.end_col {
        region.insert("endColumn".into(), json!(ec + 1));
    }
    Some(Value::Object(region))
}

fn result_json(p: &ResultParts) -> Value {
    let mut result = Map::new();
    result.insert("ruleId".into(), json!(p.rule_id));
    result.insert("level".into(), json!(p.level));
    result.insert("message".into(), json!({"text": p.message}));
    if let Some(uri) = &p.uri {
        let mut phys = Map::new();
        phys.insert("artifactLocation".into(), json!({"uri": uri}));
        if let Some(r) = region(p) {
            phys.insert("region".into(), r);
        }
        result.insert(
            "locations".into(),
            json!([{"physicalLocation": Value::Object(phys)}]),
        );
    }
    if let Some(fp) = &p.fingerprint {
        result.insert("partialFingerprints".into(), json!({"strata/finding": fp}));
    }
    if let Some(producer) = &p.producer {
        result.insert(
            "properties".into(),
            json!({"strata": {"producer": producer}}),
        );
    }
    Value::Object(result)
}

fn rule_for(rule_id: &str) -> Value {
    json!({
        "id": rule_id,
        "shortDescription": {"text": rule_id.replace('_', " ")},
    })
}

/// Build a SARIF 2.1.0 log document from `(fact_type, fact)` pairs.
/// Non-finding, non-diagnostic facts are skipped. `tool_version` is the
/// Strata version recorded in `tool.driver.version`.
pub fn sarif_log<'a>(
    facts: impl Iterator<Item = (&'a str, &'a Fact)>,
    tool_version: &str,
) -> Value {
    let mut results = Vec::new();
    let mut rules: BTreeMap<String, ()> = BTreeMap::new();
    for (fact_type, fact) in facts {
        if let Some(p) = parts_for(fact_type, fact) {
            rules.entry(p.rule_id.clone()).or_default();
            results.push(result_json(&p));
        }
    }
    let rules_json: Vec<Value> = rules.keys().map(|id| rule_for(id)).collect();
    json!({
        "$schema": SARIF_SCHEMA,
        "version": SARIF_VERSION,
        "runs": [{
            "tool": {
                "driver": {
                    "name": "strata",
                    "version": tool_version,
                    "informationUri": STRATA_INFORMATION_URI,
                    "rules": rules_json,
                }
            },
            "results": results,
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::{Diagnostic, DiagnosticKind};
    use crate::fact_store::Provenance;

    fn prov(source: &str) -> Provenance {
        Provenance {
            source: source.into(),
            ..Provenance::default()
        }
    }

    fn dead_store() -> Fact {
        Fact::DeadStore {
            analysis: "dead-stores".into(),
            function: "f".into(),
            variable: "x".into(),
            row: 4,
            col: 8,
            provenance: prov("src/main.rs"),
        }
    }

    #[test]
    fn finding_fact_becomes_result_with_region_and_fingerprint() {
        let log = sarif_log(std::iter::once(("dead_store", &dead_store())), "0.1.1");
        assert_eq!(log["version"], "2.1.0");
        let run = &log["runs"][0];
        assert_eq!(run["tool"]["driver"]["name"], "strata");
        let result = &run["results"][0];
        assert_eq!(result["ruleId"], "dead_store");
        assert_eq!(result["level"], "warning");
        assert_eq!(
            result["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
            "src/main.rs"
        );
        // 0-based (4,8) -> SARIF 1-based (5,9)
        assert_eq!(
            result["locations"][0]["physicalLocation"]["region"]["startLine"],
            5
        );
        assert_eq!(
            result["locations"][0]["physicalLocation"]["region"]["startColumn"],
            9
        );
        assert_eq!(
            result["partialFingerprints"]["strata/finding"],
            "dead_store|f|x|"
        );
        assert_eq!(run["tool"]["driver"]["rules"][0]["id"], "dead_store");
    }

    #[test]
    fn definite_uninitialized_is_error_possible_is_warning() {
        let mk = |definite: bool| Fact::UninitializedUse {
            analysis: "uninitialized-uses".into(),
            function: "f".into(),
            variable: "x".into(),
            use_row: 0,
            use_col: 0,
            definite,
            provenance: prov("a.rs"),
        };
        let definite = mk(true);
        let possible = mk(false);
        let log = sarif_log(
            [
                ("uninitialized_use", &definite),
                ("uninitialized_use", &possible),
            ]
            .into_iter(),
            "0.1.1",
        );
        let levels: Vec<&str> = log["runs"][0]["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["level"].as_str().unwrap())
            .collect();
        assert_eq!(levels, ["error", "warning"]);
    }

    #[test]
    fn positionless_facts_emit_no_region() {
        let f = Fact::UnreachableBlock {
            analysis: "unreachable-blocks".into(),
            function: "f".into(),
            block: 3,
            variables: Vec::new(),
            provenance: prov("a.rs"),
        };
        let log = sarif_log(std::iter::once(("unreachable_block", &f)), "0.1.1");
        let loc = &log["runs"][0]["results"][0]["locations"][0]["physicalLocation"];
        assert!(loc.get("region").is_none());
        assert_eq!(loc["artifactLocation"]["uri"], "a.rs");
    }

    #[test]
    fn diagnostic_fact_uses_kind_rule_and_severity() {
        let d = Fact::Diagnostic {
            diagnostic: Diagnostic {
                kind: DiagnosticKind::ParseError,
                severity: Severity::Error,
                message: "unexpected token".into(),
                file: "b.rs".into(),
                row: 2,
                col: 1,
                end_row: Some(2),
                end_col: Some(5),
                snippet: None,
                rule_id: None,
                producer: "rust.parse".into(),
            },
            provenance: Provenance::default(),
        };
        let log = sarif_log(std::iter::once(("diagnostic", &d)), "0.1.1");
        let result = &log["runs"][0]["results"][0];
        assert_eq!(result["ruleId"], "diagnostic.parse_error");
        assert_eq!(result["level"], "error");
        assert_eq!(result["message"]["text"], "unexpected token");
        assert_eq!(result["properties"]["strata"]["producer"], "rust.parse");
        assert_eq!(
            result["locations"][0]["physicalLocation"]["region"]["endColumn"],
            6
        );
    }

    #[test]
    fn non_result_facts_are_skipped() {
        let f = Fact::File {
            path: "a.rs".into(),
            language: "rust".into(),
            provenance: prov("a.rs"),
        };
        let log = sarif_log(std::iter::once(("file", &f)), "0.1.1");
        assert_eq!(log["runs"][0]["results"].as_array().unwrap().len(), 0);
        assert_eq!(
            log["runs"][0]["tool"]["driver"]["rules"]
                .as_array()
                .unwrap()
                .len(),
            0
        );
    }
}
