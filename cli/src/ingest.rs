//! `strata ingest`: import external-tool diagnostics as `diagnostic`
//! facts (capability catalog X5 first slice —
//! `docs/planning/capability-extensions.md`; see
//! `docs/decisions/external-finding-ingestion.md`).
//!
//! Supported tools: `rustc` (`--error-format=json` JSONL), `ruff`
//! (`--output-format=json`), and `eslint` (`-f json`) — see
//! `strata_core::ingest::ingest_spec`. Facts are stored under the tool
//! producer with the per-tool certainty from the spec
//! (compiler-grade → `Certain`, linters → `Likely`) and
//! replace-on-rerun scoped to the input file, matching the
//! `delete_for_source` convention used by other producers.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use strata_core::error::ErrorClass;
use strata_core::fact_store::{Fact, FactStore, Provenance};
use strata_core::ingest::{ingest_spec, supported_tools, IngestSpec};
use strata_core::result::ResultEnvelope;

use crate::cli_error;

/// Parsed `strata ingest` options.
#[derive(Debug, Default)]
pub struct IngestOptions {
    /// Optional fact-store path (`--db`); facts are stored when set.
    pub db_path: Option<String>,
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
}

/// Store parsed diagnostics as `diagnostic` facts, replacing any prior
/// facts ingested from the same input file (producer + source scoped).
fn store_diagnostics(
    store: &FactStore,
    spec: &IngestSpec,
    source: &str,
    diagnostics: &[strata_core::diagnostics::Diagnostic],
) -> Result<usize, String> {
    store
        .delete_for_source(spec.producer, source)
        .map_err(|e| e.to_string())?;
    let mut stored = 0usize;
    for d in diagnostics {
        store
            .insert(&Fact::Diagnostic {
                diagnostic: d.clone(),
                provenance: Provenance {
                    source: source.to_string(),
                    producer: spec.producer.to_string(),
                    configuration: None,
                    assumptions: vec![spec.assumption.to_string()],
                    source_kind: None,
                    revision: None,
                    certainty: spec.certainty,
                    producer_version: None,
                    derived_from: Vec::new(),
                },
            })
            .map_err(|e| e.to_string())?;
        stored += 1;
    }
    Ok(stored)
}

/// Run `strata ingest <tool> <file>`.
pub fn run(tool: &str, file: &str, opts: &IngestOptions, out: &mut dyn Write) -> ExitCode {
    let Some(spec) = ingest_spec(tool) else {
        return cli_error(
            opts.json,
            "usage",
            ErrorClass::Usage,
            format!(
                "error: unsupported ingest tool '{tool}' (supported: {})",
                supported_tools()
            ),
        );
    };
    let text = match fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) => {
            return cli_error(
                opts.json,
                "io_error",
                ErrorClass::NotFound,
                format!("error reading {file}: {e}"),
            );
        }
    };
    let (diagnostics, skipped) = match (spec.parse)(&text) {
        Ok(v) => v,
        Err(e) => {
            return cli_error(opts.json, "parse_error", ErrorClass::Usage, e);
        }
    };

    let mut stored = 0usize;
    if let Some(db) = &opts.db_path {
        let store = match FactStore::open(Path::new(db)) {
            Ok(s) => s,
            Err(e) => {
                return cli_error(
                    opts.json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error opening fact store {db}: {e}"),
                );
            }
        };
        // Scope replacement to the canonical input path so rerunning
        // the same capture replaces its facts without touching others.
        let source = fs::canonicalize(file)
            .map(|p: PathBuf| p.display().to_string())
            .unwrap_or_else(|_| file.to_string());
        match store_diagnostics(&store, &spec, &source, &diagnostics) {
            Ok(n) => stored = n,
            Err(e) => {
                return cli_error(
                    opts.json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error storing diagnostics: {e}"),
                );
            }
        }
    }

    let request = serde_json::json!({"tool": tool, "file": file, "db": opts.db_path});
    let results = serde_json::json!({
        "diagnostics": diagnostics.len(),
        "skipped_spanless": skipped,
        "stored": stored,
        "db": opts.db_path,
    });
    if opts.json {
        let env = ResultEnvelope::new("ingest", request, results);
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(
            out,
            "ingested {} diagnostic(s) from {file} ({} spanless skipped)",
            diagnostics.len(),
            skipped
        );
        if stored > 0 {
            let _ = writeln!(
                out,
                "{stored} fact(s) stored in {}",
                opts.db_path.as_deref().unwrap_or("")
            );
        }
        for d in &diagnostics {
            let sev = serde_json::to_value(d.severity)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            let _ = writeln!(
                out,
                "  {} {}:{}:{} {}",
                sev,
                d.file,
                d.row + 1,
                d.col + 1,
                d.message
            );
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"message":"expected one of `!` or `::`, found `x`","level":"error","spans":[{"file_name":"src/lib.rs","line_start":3,"line_end":3,"column_start":9,"column_end":10,"is_primary":true}],"children":[]}
{"message":"unused variable: `y`","level":"warning","spans":[{"file_name":"src/lib.rs","line_start":2,"line_end":2,"column_start":5,"column_end":6,"is_primary":true}],"children":[]}
"#;

    #[test]
    fn ingest_stores_and_replaces_on_rerun() {
        let dir = std::env::temp_dir().join(format!("strata-ingest-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let input = dir.join("rustc.json");
        fs::write(&input, SAMPLE).unwrap();
        let db = dir.join("facts.db");
        let input_s = input.to_string_lossy().to_string();
        let db_s = db.to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(
            "rustc",
            &input_s,
            &IngestOptions {
                db_path: Some(db_s.clone()),
                json: false,
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);

        let store = FactStore::open(&db).unwrap();
        let facts = store.query_by_type("diagnostic").unwrap();
        assert_eq!(facts.len(), 2);
        // Rerun replaces rather than duplicates.
        let mut out = Vec::new();
        let code = run(
            "rustc",
            &input_s,
            &IngestOptions {
                db_path: Some(db_s),
                json: false,
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let facts = store.query_by_type("diagnostic").unwrap();
        assert_eq!(facts.len(), 2);

        // Diagnostics read back through the diagnostics query path.
        let page = store
            .query_page(&strata_core::fact_store::FactQuery {
                fact_type: Some("diagnostic".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(page.0.len(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn eslint_ingest_stores_linter_certainty() {
        let dir = std::env::temp_dir().join(format!("strata-ingest-eslint-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let input = dir.join("eslint.json");
        fs::write(
            &input,
            r#"[{"filePath":"src/a.js","messages":[{"ruleId":"no-unused-vars","severity":2,"message":"'x' unused","line":1,"column":1}],"errorCount":1,"warningCount":0,"fatalErrorCount":0}]"#,
        )
        .unwrap();
        let db = dir.join("facts.db");

        let mut out = Vec::new();
        let code = run(
            "eslint",
            &input.to_string_lossy(),
            &IngestOptions {
                db_path: Some(db.to_string_lossy().to_string()),
                json: false,
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);

        let store = FactStore::open(&db).unwrap();
        let facts = store.query_by_type("diagnostic").unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::Diagnostic { provenance, .. } => {
                assert_eq!(provenance.producer, "eslint");
                assert_eq!(
                    provenance.certainty,
                    strata_core::fact_store::Certainty::Likely
                );
            }
            _ => panic!("expected diagnostic fact"),
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsupported_tool_and_bad_file_fail() {
        let mut out = Vec::new();
        let code = run("pylint", "x.json", &IngestOptions::default(), &mut out);
        assert_eq!(code, ExitCode::FAILURE);
        let code = run(
            "rustc",
            "/nonexistent/file.json",
            &IngestOptions {
                db_path: None,
                json: false,
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::FAILURE);
    }
}
