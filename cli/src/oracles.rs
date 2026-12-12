//! `strata oracles`: run model consistency oracles over a fact store
//! (capability catalog X7 first slice —
//! `docs/planning/capability-extensions.md`; see
//! `docs/decisions/model-consistency-oracles.md`).
//!
//! Oracles detect contradictions between stored fact families
//! (unanchored entity files, dangling call/build endpoints). By
//! default the command is a dry-run listing; `--store` persists the
//! diagnostics as `diagnostic` facts under the `strata-oracles`
//! producer with replace-on-rerun scoped to the store path.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use strata_core::error::ErrorClass;
use strata_core::fact_store::{Certainty, Fact, FactStore, Provenance};
use strata_core::oracles::{run_oracles, OracleFinding, ORACLE_PRODUCER};
use strata_core::result::ResultEnvelope;

use crate::cli_error;
use crate::diagnostics::format_diagnostic;

/// Parsed `strata oracles` options.
#[derive(Debug, Default)]
pub struct OraclesOptions {
    /// Persist oracle diagnostics into the store (`--store`).
    pub store: bool,
    /// Filesystem root for existence checks (`--root`, X7 remainder);
    /// `None` keeps oracles store-internal.
    pub root: Option<String>,
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
}

/// Store oracle diagnostics as `diagnostic` facts, replacing prior
/// oracle output for this store (producer + source scoped). Each
/// stored fact's `derived_from` carries the canonical premise refs
/// the oracle recorded (X27 remainder).
fn store_diagnostics(
    store: &FactStore,
    source: &str,
    findings: &[OracleFinding],
) -> Result<usize, String> {
    store
        .delete_for_source(ORACLE_PRODUCER, source)
        .map_err(|e| e.to_string())?;
    let mut stored = 0usize;
    for f in findings {
        let mut assumptions = vec!["derived from stored-fact consistency checks".to_string()];
        if f.links_truncated {
            assumptions.push(format!(
                "derived_from premise links truncated at {}",
                strata_core::explain::MAX_DERIVED_FROM
            ));
        }
        store
            .insert(&Fact::Diagnostic {
                diagnostic: f.diagnostic.clone(),
                provenance: Provenance {
                    source: source.to_string(),
                    producer: ORACLE_PRODUCER.to_string(),
                    configuration: None,
                    assumptions,
                    source_kind: None,
                    revision: None,
                    certainty: Certainty::Likely,
                    producer_version: None,
                    derived_from: f.derived_from.clone(),
                },
            })
            .map_err(|e| e.to_string())?;
        stored += 1;
    }
    Ok(stored)
}

/// Run `strata oracles <facts.db>`.
pub fn run(db_path: &str, opts: &OraclesOptions, out: &mut dyn Write) -> ExitCode {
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
    let fs_root = opts.root.as_deref().map(Path::new);
    let findings = match run_oracles(&store, fs_root) {
        Ok(d) => d,
        Err(e) => {
            return cli_error(
                opts.json,
                "oracle_error",
                ErrorClass::Internal,
                format!("error running consistency oracles: {e}"),
            );
        }
    };

    let mut stored = 0usize;
    if opts.store {
        // Scope replacement to the canonical store path so rerunning
        // replaces prior oracle output without touching other facts.
        let source = fs::canonicalize(db_path)
            .map(|p: PathBuf| p.display().to_string())
            .unwrap_or_else(|_| db_path.to_string());
        match store_diagnostics(&store, &source, &findings) {
            Ok(n) => stored = n,
            Err(e) => {
                return cli_error(
                    opts.json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error storing oracle diagnostics: {e}"),
                );
            }
        }
    }

    let premise_links: usize = findings.iter().map(|f| f.derived_from.len()).sum();
    let request = serde_json::json!({"db": db_path, "store": opts.store, "root": opts.root});
    let results = serde_json::json!({
        "diagnostics": findings.len(),
        "stored": stored,
        "premise_links": premise_links,
    });
    if opts.json {
        let env = ResultEnvelope::new("oracles", request, results);
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(
            out,
            "{} consistency finding(s) in {db_path}:",
            findings.len()
        );
        for f in &findings {
            let _ = writeln!(out, "  {}", format_diagnostic(&f.diagnostic));
            if !f.derived_from.is_empty() {
                let _ = writeln!(
                    out,
                    "    derived_from: {} premise fact(s){}",
                    f.derived_from.len(),
                    if f.links_truncated {
                        " (truncated)"
                    } else {
                        ""
                    }
                );
            }
        }
        if stored > 0 {
            let _ = writeln!(out, "{stored} diagnostic fact(s) stored");
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::fact_store::Provenance;

    fn temp_store(tag: &str) -> (std::path::PathBuf, FactStore) {
        let dir =
            std::env::temp_dir().join(format!("strata-oracles-cli-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        (dir, store)
    }

    #[test]
    fn oracles_lists_and_stores_findings() {
        let (dir, store) = temp_store("run");
        // A symbol fact for a file with no semantic_entity anchor.
        store
            .insert(&Fact::Symbol {
                id: "function:src/b.rs::g".into(),
                name: "g".into(),
                kind: "function".into(),
                file_path: "src/b.rs".into(),
                provenance: Provenance::default(),
            })
            .unwrap();
        drop(store);

        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &OraclesOptions {
                store: false,
                json: false,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("1 consistency finding"), "{text}");
        assert!(text.contains("src/b.rs"), "{text}");

        // --store persists the diagnostic fact; rerun replaces.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &OraclesOptions {
                store: true,
                json: false,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        let facts = store.query_by_type("diagnostic").unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::Diagnostic { provenance, .. } => {
                assert_eq!(provenance.producer, ORACLE_PRODUCER);
                assert_eq!(provenance.certainty, Certainty::Likely);
                // Oracle diagnostics link back to the facts they
                // checked (X27 remainder).
                assert_eq!(provenance.derived_from.len(), 1);
                assert!(provenance.derived_from[0].starts_with("fact:symbol:"));
            }
            _ => panic!("expected diagnostic fact"),
        }
        // Second --store run still yields exactly one diagnostic fact
        // (the oracle finding itself does not retrigger oracles).
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &OraclesOptions {
                store: true,
                json: false,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let facts = store.query_by_type("diagnostic").unwrap();
        assert_eq!(facts.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_store_fails() {
        let mut out = Vec::new();
        let code = run(
            "/nonexistent/facts.db",
            &OraclesOptions::default(),
            &mut out,
        );
        assert_eq!(code, ExitCode::FAILURE);
    }
}
