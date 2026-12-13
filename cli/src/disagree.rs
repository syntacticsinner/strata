//! `strata disagree`: inter-analyzer agreement report (capability
//! catalog X39 — `docs/planning/capability-extensions.md`).
//!
//! Compares `diagnostic` facts from Strata's own producers against
//! diagnostics ingested from external tools (`rustc`, `ruff`,
//! `eslint`). Reports positional agreement (same file and row, per
//! `core::disagree`) plus semantic rule-family agreement
//! (Strata `{area}.{rule}` ids mapped onto external native ids).

use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use strata_core::disagree::{self, DiagRef};
use strata_core::error::ErrorClass;
use strata_core::fact_store::{Fact, FactStore};
use strata_core::ingest::{ESLINT_PRODUCER, RUFF_PRODUCER, RUSTC_PRODUCER};
use strata_core::result::ResultEnvelope;

use crate::cli_error;

/// Parsed `strata disagree` options.
#[derive(Debug, Default)]
pub struct DisagreeOptions {
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
}

fn serde_label<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|j| j.as_str().map(str::to_string))
        .unwrap_or_else(|| "?".to_string())
}

/// Collect [`DiagRef`]s from every stored `diagnostic` fact.
fn collect(store: &FactStore) -> Result<Vec<DiagRef>, String> {
    let mut out = Vec::new();
    for fact in store
        .query_by_type("diagnostic")
        .map_err(|e| e.to_string())?
    {
        if let Fact::Diagnostic {
            diagnostic,
            provenance,
        } = fact
        {
            out.push(DiagRef {
                producer: provenance.producer,
                file: diagnostic.file,
                row: diagnostic.row,
                col: diagnostic.col,
                kind: serde_label(&diagnostic.kind),
                severity: serde_label(&diagnostic.severity),
                rule_id: diagnostic.rule_id.clone(),
                message: diagnostic.message,
            });
        }
    }
    Ok(out)
}

/// Run `strata disagree <facts.db>`.
pub fn run(db_path: &str, opts: &DisagreeOptions, out: &mut dyn Write) -> ExitCode {
    let store = match FactStore::open(Path::new(db_path)) {
        Ok(s) => s,
        Err(e) => {
            return cli_error(
                opts.json,
                "store_error",
                ErrorClass::Internal,
                format!("error opening fact store {db_path}: {e}"),
            );
        }
    };
    let diags = match collect(&store) {
        Ok(d) => d,
        Err(e) => {
            return cli_error(
                opts.json,
                "store_error",
                ErrorClass::Internal,
                format!("error reading diagnostics: {e}"),
            );
        }
    };
    let external: BTreeSet<String> = [RUSTC_PRODUCER, RUFF_PRODUCER, ESLINT_PRODUCER]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let report = disagree::agreement(&diags, &external);

    let request = serde_json::json!({"db": db_path});
    if opts.json {
        let env = ResultEnvelope::new(
            "disagree",
            request,
            serde_json::json!({
                "strata_total": report.strata_total,
                "strata_matched": report.strata_matched,
                "external_total": report.external_total,
                "external_matched": report.external_matched,
                "strata_only": report.strata_only,
                "external_only": report.external_only,
                "strata_rule_ids": report.strata_rule_ids,
                "external_rule_ids": report.external_rule_ids,
                "semantic": report.semantic,
            }),
        );
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(out, "inter-analyzer agreement in {db_path}:");
        let _ = writeln!(
            out,
            "  strata:   {} diagnostic(s), {} matched to an external diagnostic on the same file+row",
            report.strata_total, report.strata_matched
        );
        let _ = writeln!(
            out,
            "  external: {} diagnostic(s), {} matched to a Strata diagnostic on the same file+row",
            report.external_total, report.external_matched
        );
        if !report.external_rule_ids.is_empty() {
            let rules = report
                .external_rule_ids
                .iter()
                .take(10)
                .map(|(r, n)| format!("{r}×{n}"))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(out, "  external rule ids: {rules}");
        }
        if !report.strata_rule_ids.is_empty() {
            let rules = report
                .strata_rule_ids
                .iter()
                .take(10)
                .map(|(r, n)| format!("{r}×{n}"))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(out, "  strata rule ids:   {rules}");
        }
        if !report.semantic.is_empty() {
            let _ = writeln!(out, "\nsemantic rule families:");
            for s in &report.semantic {
                let _ = writeln!(
                    out,
                    "  {}: strata {} ({} matched), external {} ({} matched), {} file(s) with both",
                    s.family,
                    s.strata_count,
                    s.strata_matched,
                    s.external_count,
                    s.external_matched,
                    s.files_agreeing
                );
            }
        }
        if !report.strata_only.is_empty() {
            let _ = writeln!(out, "\nstrata-only:");
            for d in report.strata_only.iter().take(20) {
                let _ = writeln!(
                    out,
                    "  {}:{}:{} [{}] {} — {}",
                    d.file,
                    d.row + 1,
                    d.col + 1,
                    d.producer,
                    d.kind,
                    d.message
                );
            }
            if report.strata_only.len() > 20 {
                let _ = writeln!(out, "  ... {} more", report.strata_only.len() - 20);
            }
        }
        if !report.external_only.is_empty() {
            let _ = writeln!(out, "\nexternal-only:");
            for d in report.external_only.iter().take(20) {
                let _ = writeln!(
                    out,
                    "  {}:{}:{} [{}] {} — {}",
                    d.file,
                    d.row + 1,
                    d.col + 1,
                    d.producer,
                    d.kind,
                    d.message
                );
            }
            if report.external_only.len() > 20 {
                let _ = writeln!(out, "  ... {} more", report.external_only.len() - 20);
            }
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use strata_core::diagnostics::{Diagnostic, DiagnosticKind, Severity};
    use strata_core::fact_store::Provenance;

    fn temp_store(tag: &str) -> (std::path::PathBuf, FactStore) {
        let dir =
            std::env::temp_dir().join(format!("strata-disagree-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        (dir, store)
    }

    fn diag_fact(producer: &str, file: &str, row: usize, msg: &str) -> Fact {
        Fact::Diagnostic {
            diagnostic: Diagnostic::new(
                DiagnosticKind::AnalysisFinding,
                Severity::Warning,
                msg,
                file,
                row,
                0,
                producer,
            ),
            provenance: Provenance {
                producer: producer.into(),
                ..Provenance::default()
            },
        }
    }

    #[test]
    fn disagree_reports_positional_agreement() {
        let (dir, store) = temp_store("run");
        store
            .insert(&diag_fact("deadcode", "a.rs", 4, "strata dead fn"))
            .unwrap();
        store
            .insert(&diag_fact("rustc", "a.rs", 4, "rustc same line"))
            .unwrap();
        store
            .insert(&diag_fact("eslint", "b.js", 9, "eslint only"))
            .unwrap();
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(&db_s, &DisagreeOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(
            text.contains("strata:   1 diagnostic(s), 1 matched"),
            "{text}"
        );
        assert!(
            text.contains("external: 2 diagnostic(s), 1 matched"),
            "{text}"
        );
        assert!(text.contains("external-only:"), "{text}");
        assert!(text.contains("eslint"), "{text}");

        let _ = fs::remove_dir_all(&dir);
    }
}
