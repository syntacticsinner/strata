//! `strata dead-code`: project-level dead-code detection over stored
//! call facts (capability X2 first slice —
//! `docs/planning/capability-extensions.md`, entry-point model per
//! `docs/decisions/dead-code-entry-points.md`).
//!
//! Reports function entities with no resolved call path from the
//! entry-point roots (`main`, test-attributed entities) as
//! `possibly unreachable` warnings. Dry-run listing by default;
//! `--store` persists them as `strata-dead-code` diagnostic facts
//! with replace-on-rerun (the `strata oracles` precedent), so they
//! flow through `strata diagnostics`/`--sarif`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use strata_core::deadcode::{
    dead_code_provenance, dead_functions, DeadCodeFinding, DEAD_CODE_PRODUCER,
};
use strata_core::error::ErrorClass;
use strata_core::fact_store::{Fact, FactStore};
use strata_core::result::ResultEnvelope;

use crate::cli_error;

/// Parsed `strata dead-code` options.
#[derive(Debug, Default)]
pub struct DeadCodeOptions {
    /// Persist findings as `diagnostic` facts (replace prior
    /// `strata-dead-code` output for this store).
    pub store: bool,
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
}

/// Store dead-code diagnostics as `diagnostic` facts, replacing prior
/// dead-code output for this store (producer + source scoped). Each
/// stored fact's `derived_from` carries the entity's `symbol` anchor.
fn store_diagnostics(
    store: &FactStore,
    source: &str,
    findings: &[DeadCodeFinding],
) -> Result<usize, String> {
    store
        .delete_for_source(DEAD_CODE_PRODUCER, source)
        .map_err(|e| e.to_string())?;
    let mut stored = 0usize;
    for f in findings {
        let mut provenance = dead_code_provenance(source);
        provenance.derived_from = f.derived_from.clone();
        store
            .insert(&Fact::Diagnostic {
                diagnostic: f.diagnostic.clone(),
                provenance,
            })
            .map_err(|e| e.to_string())?;
        stored += 1;
    }
    Ok(stored)
}

fn format_finding(f: &DeadCodeFinding) -> String {
    format!(
        "{}:{}: {}",
        f.diagnostic.file, f.diagnostic.row, f.diagnostic.message
    )
}

/// Run `strata dead-code <facts.db>`.
pub fn run(db_path: &str, opts: &DeadCodeOptions, out: &mut dyn Write) -> ExitCode {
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
    let findings = match dead_functions(&store) {
        Ok(f) => f,
        Err(e) => {
            return cli_error(
                opts.json,
                "analysis_failed",
                ErrorClass::AnalysisFailed,
                format!("error analyzing fact store {db_path}: {e}"),
            );
        }
    };

    let mut stored = 0usize;
    if opts.store {
        let source = std::fs::canonicalize(db_path)
            .map(|p: PathBuf| p.display().to_string())
            .unwrap_or_else(|_| db_path.to_string());
        match store_diagnostics(&store, &source, &findings) {
            Ok(n) => stored = n,
            Err(e) => {
                return cli_error(
                    opts.json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error storing dead-code diagnostics: {e}"),
                );
            }
        }
    }

    let request = serde_json::json!({"db": db_path, "store": opts.store});
    let results = serde_json::json!({
        "unreachable": findings.len(),
        "stored": stored,
    });
    if opts.json {
        let env = ResultEnvelope::new("dead-code", request, results);
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(
            out,
            "{} possibly-unreachable function(s) in {db_path}:",
            findings.len()
        );
        for f in &findings {
            let _ = writeln!(out, "  {}", format_finding(f));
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
    use std::fs;
    use strata_core::fact_store::{Certainty, Provenance};

    fn temp_store(tag: &str) -> (std::path::PathBuf, FactStore) {
        let dir =
            std::env::temp_dir().join(format!("strata-deadcode-cli-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        (dir, store)
    }

    fn symbol(id: &str) -> Fact {
        Fact::Symbol {
            id: id.into(),
            name: id.rsplit("::").next().unwrap_or(id).into(),
            kind: "function".into(),
            file_path: "src/lib.rs".into(),
            provenance: Provenance::default(),
        }
    }

    fn edge(caller: &str, callee: &str) -> Fact {
        Fact::CallEdge {
            caller: caller.into(),
            callee_text: callee.rsplit("::").next().unwrap_or(callee).into(),
            callee: Some(callee.into()),
            row: 0,
            col: 0,
            provenance: Provenance::default(),
        }
    }

    #[test]
    fn dead_code_lists_and_stores_findings() {
        let (dir, store) = temp_store("run");
        store.insert(&symbol("function:src/main.rs::main")).unwrap();
        store.insert(&symbol("function:src/lib.rs::live")).unwrap();
        store
            .insert(&symbol("function:src/lib.rs::orphan"))
            .unwrap();
        store
            .insert(&edge(
                "function:src/main.rs::main",
                "function:src/lib.rs::live",
            ))
            .unwrap();
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(
            &db_s,
            &DeadCodeOptions {
                store: true,
                json: false,
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("1 possibly-unreachable"), "{text}");
        assert!(text.contains("::orphan"), "{text}");
        assert!(!text.contains("::live"), "{text}");
        assert!(text.contains("1 diagnostic fact(s) stored"), "{text}");

        // Stored diagnostics carry producer + derived_from anchor.
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        let diags = store.query_by_type("diagnostic").unwrap();
        assert_eq!(diags.len(), 1);
        match &diags[0] {
            Fact::Diagnostic {
                diagnostic,
                provenance,
            } => {
                assert_eq!(diagnostic.producer, DEAD_CODE_PRODUCER);
                assert_eq!(provenance.certainty, Certainty::Likely);
                assert_eq!(
                    provenance.derived_from,
                    vec!["fact:symbol:function:src/lib.rs::orphan".to_string()]
                );
            }
            other => panic!("expected diagnostic, got {other:?}"),
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_store_reports_zero() {
        let (dir, _store) = temp_store("empty");
        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(&db_s, &DeadCodeOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("0 possibly-unreachable"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }
}
