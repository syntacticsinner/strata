//! `strata explain` / `strata explain-debt`: finding explanation
//! surfaces over a fact store (capability catalog X27 + X35 —
//! `docs/planning/capability-extensions.md`).
//!
//! - `strata explain <facts.db> [--type T]... [--function F]
//!   [--subject S] [--json]` renders the provenance/evidence envelope
//!   of matching finding facts — the derivation endpoint: producer,
//!   source, certainty, configuration, assumptions, variant, and any
//!   recorded `derived_from` links.
//! - `strata explain-debt <facts.db> [--json]` reports per-fact-family
//!   provenance-field population (`core::explain::provenance_debt`) so
//!   families that cannot be explained/audited are visible.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use strata_core::error::ErrorClass;
use strata_core::fact_store::FactStore;
use strata_core::findings::{finding_key, FindingKey, FINDING_FACT_TYPES};
use strata_core::result::ResultEnvelope;
use strata_core::variant::Variant;

use crate::cli_error;

/// Parsed `strata explain` options.
#[derive(Debug, Default)]
pub struct ExplainOptions {
    /// Restrict to these fact types (empty = all finding types).
    pub types: Vec<String>,
    /// Restrict to findings in this function.
    pub function: Option<String>,
    /// Restrict to findings with this subject (variable/block/edge).
    pub subject: Option<String>,
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
}

/// One explained finding: its identity plus the stored provenance.
struct Explained {
    key: FindingKey,
    variant: String,
    provenance: strata_core::fact_store::Provenance,
}

/// Collect explained findings matching the filters.
fn collect_explained(store: &FactStore, opts: &ExplainOptions) -> Result<Vec<Explained>, String> {
    let agnostic = Variant::agnostic().to_canonical_string();
    let types: Vec<&str> = if opts.types.is_empty() {
        FINDING_FACT_TYPES.to_vec()
    } else {
        opts.types
            .iter()
            .map(|t| {
                if FINDING_FACT_TYPES.contains(&t.as_str()) {
                    Ok(t.as_str())
                } else {
                    Err(format!(
                        "error: {t} is not a finding fact type (expected one of: {})",
                        FINDING_FACT_TYPES.join(", ")
                    ))
                }
            })
            .collect::<Result<_, _>>()?
    };
    let mut out = Vec::new();
    for t in types {
        for (fact, variant) in store
            .query_by_type_with_variants(t)
            .map_err(|e| e.to_string())?
        {
            let Some(k) = finding_key(&fact, t) else {
                continue;
            };
            if opts.function.as_deref().is_some_and(|f| k.function != f) {
                continue;
            }
            if opts.subject.as_deref().is_some_and(|s| k.subject != s) {
                continue;
            }
            out.push(Explained {
                key: k,
                variant: variant.unwrap_or_else(|| agnostic.clone()),
                provenance: fact.provenance().clone(),
            });
        }
    }
    out.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(out)
}

fn key_line(k: &FindingKey) -> String {
    let mut s = format!("{} {} {}", k.fact_type, k.function, k.subject);
    if !k.qualifier.is_empty() {
        s.push_str(&format!(" ({})", k.qualifier));
    }
    s
}

/// Run `strata explain <facts.db>`.
pub fn run(db_path: &str, opts: &ExplainOptions, out: &mut dyn Write) -> ExitCode {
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
    let explained = match collect_explained(&store, opts) {
        Ok(e) => e,
        Err(e) => return cli_error(opts.json, "usage", ErrorClass::Usage, e),
    };
    let request = serde_json::json!({
        "db": db_path,
        "types": opts.types,
        "function": opts.function,
        "subject": opts.subject,
    });
    if opts.json {
        let findings: Vec<serde_json::Value> = explained
            .iter()
            .map(|e| {
                serde_json::json!({
                    "key": e.key,
                    "variant": e.variant,
                    "provenance": e.provenance,
                })
            })
            .collect();
        let env = ResultEnvelope::new(
            "explain",
            request,
            serde_json::json!({"count": explained.len(), "findings": findings}),
        );
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(out, "{} finding(s) in {db_path}:", explained.len());
        for e in &explained {
            let p = &e.provenance;
            let _ = writeln!(out, "{}", key_line(&e.key));
            let _ = writeln!(out, "  variant: {}", e.variant);
            let _ = writeln!(
                out,
                "  producer: {}{}",
                p.producer,
                p.producer_version
                    .as_deref()
                    .map(|v| format!(" v{v}"))
                    .unwrap_or_default()
            );
            let _ = writeln!(out, "  source: {}", p.source);
            let _ = writeln!(out, "  certainty: {}", p.certainty.as_str());
            if let Some(c) = &p.configuration {
                let _ = writeln!(out, "  configuration: {c}");
            }
            if let Some(sk) = &p.source_kind {
                let _ = writeln!(out, "  source_kind: {}", sk.as_str());
            }
            if let Some(r) = &p.revision {
                let _ = writeln!(out, "  revision: {r}");
            }
            if !p.assumptions.is_empty() {
                let _ = writeln!(out, "  assumptions:");
                for a in &p.assumptions {
                    let _ = writeln!(out, "    - {a}");
                }
            }
            if p.derived_from.is_empty() {
                let _ = writeln!(out, "  derived_from: none recorded");
            } else {
                let _ = writeln!(out, "  derived_from: {}", p.derived_from.join(", "));
            }
        }
    }
    ExitCode::SUCCESS
}

/// Parsed `strata explain-debt` options.
#[derive(Debug, Default)]
pub struct ExplainDebtOptions {
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
}

/// Run `strata explain-debt <facts.db>` (X35).
pub fn run_debt(db_path: &str, opts: &ExplainDebtOptions, out: &mut dyn Write) -> ExitCode {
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
    let debt = match strata_core::explain::provenance_debt(&store) {
        Ok(d) => d,
        Err(e) => {
            return cli_error(
                opts.json,
                "store_error",
                ErrorClass::Internal,
                format!("error computing provenance debt: {e}"),
            );
        }
    };
    let request = serde_json::json!({"db": db_path});
    if opts.json {
        let env = ResultEnvelope::new(
            "explain-debt",
            request,
            serde_json::json!({"families": debt}),
        );
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let fields = strata_core::explain::DEBT_FIELDS;
        let _ = writeln!(out, "provenance coverage by fact family in {db_path}:");
        let _ = writeln!(
            out,
            "  {:<24} {:>6} {}",
            "fact_type",
            "facts",
            fields.join(" ")
        );
        for d in &debt {
            let cells: Vec<String> = fields
                .iter()
                .map(|f| format!("{:.0}%", d.coverage(f) * 100.0))
                .collect();
            let _ = writeln!(
                out,
                "  {:<24} {:>6} {}",
                d.fact_type,
                d.facts,
                cells.join(" ")
            );
        }
        let _ = writeln!(out, "\nfields (coverage order): {}", fields.join(", "));
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use strata_core::fact_store::{Certainty, Fact, Provenance};

    fn temp_store(tag: &str) -> (std::path::PathBuf, FactStore) {
        let dir =
            std::env::temp_dir().join(format!("strata-explain-cli-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        (dir, store)
    }

    fn dead_store(f: &str, v: &str) -> Fact {
        Fact::DeadStore {
            analysis: "dead-stores".into(),
            function: f.into(),
            variable: v.into(),
            row: 1,
            col: 1,
            provenance: Provenance {
                source: "src/a.rs".into(),
                producer: "dataflow.dead-stores".into(),
                certainty: Certainty::Certain,
                assumptions: vec!["test".into()],
                ..Provenance::default()
            },
        }
    }

    #[test]
    fn explain_lists_provenance_for_matching_findings() {
        let (dir, store) = temp_store("run");
        store.insert(&dead_store("f", "x")).unwrap();
        store.insert(&dead_store("g", "y")).unwrap();
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(
            &db_s,
            &ExplainOptions {
                function: Some("f".into()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("dead_store f x"), "{text}");
        assert!(!text.contains("dead_store g y"), "{text}");
        assert!(text.contains("certain"), "{text}");
        assert!(text.contains("derived_from: none recorded"), "{text}");

        // --subject filter.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &ExplainOptions {
                subject: Some("y".into()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("dead_store g y"), "{text}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn explain_debt_reports_family_coverage() {
        let (dir, store) = temp_store("debt");
        store.insert(&dead_store("f", "x")).unwrap();
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run_debt(&db_s, &ExplainDebtOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("dead_store"), "{text}");
        assert!(
            text.contains("assessed_certainty") || text.contains('%'),
            "{text}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn explain_rejects_unknown_type() {
        let (dir, _store) = temp_store("bad");
        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &ExplainOptions {
                types: vec!["file".into()],
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::FAILURE);
        let _ = fs::remove_dir_all(&dir);
    }
}
