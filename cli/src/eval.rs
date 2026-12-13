//! `strata eval`: planted-bug expectation evaluation (capability
//! catalog X36 — `docs/planning/capability-extensions.md`).
//!
//! Loads an expectation manifest (`core::planted`), runs each
//! distinct `(file, analysis)` pair through the same
//! `cli::dataflow::run` pipeline `strata dataflow` uses, and checks
//! whether the expected fact type with the expected payload
//! substring was stored. Reports recall overall and per analysis;
//! `--min-recall` turns the report into a CI gate.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use strata_core::error::ErrorClass;
use strata_core::fact_store::FactStore;
use strata_core::planted::{self, Expectation};
use strata_core::result::ResultEnvelope;
use strata_core::variant::Variant;

use crate::cli_error;
use crate::dataflow::{self, DataflowOptions};

/// Parsed `strata eval` options.
#[derive(Debug, Default)]
pub struct EvalOptions {
    /// Root that `file` entries resolve against; defaults to the
    /// manifest's directory.
    pub root: Option<PathBuf>,
    /// Fail (exit non-zero) when overall recall falls below this
    /// fraction (0.0–1.0).
    pub min_recall: Option<f64>,
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
}

/// Outcome of one expectation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    /// Expected fact found in the store.
    Hit,
    /// Analysis ran but no matching fact was stored.
    Miss,
    /// The analysis run itself failed for this file.
    Error,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Self::Hit => "HIT",
            Self::Miss => "MISS",
            Self::Error => "ERROR",
        }
    }
}

struct EvalRow {
    index: usize,
    expectation: Expectation,
    status: Status,
}

/// Run the expectation manifest at `manifest_path`.
pub fn run(manifest_path: &str, opts: &EvalOptions, out: &mut dyn Write) -> ExitCode {
    let manifest_file = Path::new(manifest_path);
    let manifest = match planted::load(manifest_file) {
        Ok(m) => m,
        Err(e) => {
            return cli_error(opts.json, "manifest_error", ErrorClass::Usage, e);
        }
    };
    let root = opts
        .root
        .clone()
        .or_else(|| manifest_file.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let problems = planted::validate(&manifest, &root);
    if !problems.is_empty() {
        return cli_error(
            opts.json,
            "manifest_invalid",
            ErrorClass::Usage,
            format!("invalid expectation manifest:\n  {}", problems.join("\n  ")),
        );
    }
    if manifest.expect.is_empty() {
        return cli_error(
            opts.json,
            "manifest_empty",
            ErrorClass::Usage,
            "expectation manifest contains no [[expect]] entries",
        );
    }

    // Group expectations by file; each file gets one temp store that
    // every required analysis writes into (replace-on-rerun keeps
    // families distinct).
    let mut by_file: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, e) in manifest.expect.iter().enumerate() {
        by_file.entry(e.file.clone()).or_default().push(i);
    }

    let mut rows: Vec<EvalRow> = Vec::with_capacity(manifest.expect.len());
    let mut tempdirs: Vec<PathBuf> = Vec::new();
    for (file, indices) in &by_file {
        let file_path = root.join(file);
        let analyses: Vec<String> = {
            let mut a: Vec<String> = indices
                .iter()
                .map(|&i| manifest.expect[i].analysis.clone())
                .collect();
            a.sort();
            a.dedup();
            a
        };
        let dir = std::env::temp_dir().join(format!(
            "strata-eval-{}-{}",
            std::process::id(),
            file.replace(['/', '\\'], "_")
        ));
        let _ = std::fs::remove_dir_all(&dir);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return cli_error(
                opts.json,
                "store_error",
                ErrorClass::Internal,
                format!("cannot create temp dir {}: {e}", dir.display()),
            );
        }
        tempdirs.push(dir.clone());
        let db_path = dir.join("facts.db");
        let db_str = db_path.to_string_lossy().to_string();

        // Run each required analysis through the real dataflow
        // pipeline — one parse + CFG lowering shared across the
        // file's analysis set via `run_many` (roadmap 4.1); failures
        // mark every expectation for that pair.
        let mut failed: Vec<String> = Vec::new();
        let mut sink: Vec<u8> = Vec::new();
        let codes = dataflow::run_many(
            &file_path.to_string_lossy(),
            &analyses,
            DataflowOptions {
                db_path: Some(db_str.clone()),
                cache_dir: None,
                analysis: String::new(),
                variant: Variant::agnostic(),
                profile: None,
                entity_base: None,
                json: false,
            },
            None,
            &mut sink,
        );
        match codes {
            Ok(codes) => {
                for (analysis, code) in analyses.iter().zip(codes) {
                    if code != ExitCode::SUCCESS {
                        failed.push(analysis.clone());
                    }
                }
            }
            // Preparation failed: every analysis for this file
            // fails, matching per-analysis `run` behavior.
            Err(_) => failed.extend(analyses.iter().cloned()),
        }

        // Match expectations against stored facts: fact type plus
        // substring over the stored payload JSON, pushed into SQL via
        // `instr` (case-sensitive, like `str::contains`).
        // An unreadable store yields no hits, matching the previous
        // `unwrap_or_default()` export behavior.
        let store = FactStore::open(Path::new(&db_path)).ok();
        for &i in indices {
            let e = &manifest.expect[i];
            let status = if failed.contains(&e.analysis) {
                Status::Error
            } else {
                let hit = store
                    .as_ref()
                    .and_then(|s| s.has_fact_payload_containing(&e.fact, &e.contains).ok())
                    .unwrap_or(false);
                if hit {
                    Status::Hit
                } else {
                    Status::Miss
                }
            };
            rows.push(EvalRow {
                index: i,
                expectation: e.clone(),
                status,
            });
        }
    }
    for dir in &tempdirs {
        let _ = std::fs::remove_dir_all(dir);
    }
    // Restore manifest order for reporting.
    rows.sort_by_key(|r| r.index);

    let hits = rows.iter().filter(|r| r.status == Status::Hit).count();
    let misses = rows.iter().filter(|r| r.status == Status::Miss).count();
    let errors = rows.iter().filter(|r| r.status == Status::Error).count();
    let total = rows.len();
    let recall = if total == 0 {
        0.0
    } else {
        hits as f64 / total as f64
    };

    // Per-analysis recall.
    let mut per_analysis: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for r in &rows {
        let entry = per_analysis
            .entry(r.expectation.analysis.clone())
            .or_default();
        entry.1 += 1;
        if r.status == Status::Hit {
            entry.0 += 1;
        }
    }

    let request = serde_json::json!({"manifest": manifest_path, "root": root});
    if opts.json {
        let env = ResultEnvelope::new(
            "eval",
            request,
            serde_json::json!({
                "expectations": rows.iter().map(|r| serde_json::json!({
                    "file": r.expectation.file,
                    "analysis": r.expectation.analysis,
                    "fact": r.expectation.fact,
                    "contains": r.expectation.contains,
                    "status": r.status.label(),
                })).collect::<Vec<_>>(),
                "hits": hits,
                "misses": misses,
                "errors": errors,
                "recall": recall,
                "per_analysis": per_analysis.iter().map(|(a, (h, t))| {
                    serde_json::json!({"analysis": a, "hits": h, "total": t, "recall": *h as f64 / *t as f64})
                }).collect::<Vec<_>>(),
            }),
        );
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(
            out,
            "planted-bug evaluation of {manifest_path} (root {}):",
            root.display()
        );
        for r in &rows {
            let e = &r.expectation;
            let _ = writeln!(
                out,
                "  {:<4} {:<28} {:<22} {:<16} contains {:?}",
                r.status.label(),
                e.file,
                e.analysis,
                e.fact,
                e.contains
            );
        }
        let _ = writeln!(
            out,
            "\nrecall: {hits}/{total} ({:.1}%) — {misses} miss, {errors} error",
            recall * 100.0
        );
        for (a, (h, t)) in &per_analysis {
            let _ = writeln!(
                out,
                "  {a}: {h}/{t} ({:.0}%)",
                *h as f64 / *t as f64 * 100.0
            );
        }
    }

    if let Some(min) = opts.min_recall {
        if recall < min {
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn eval_reports_hit_for_planted_dead_store() {
        let dir = std::env::temp_dir().join(format!("strata-eval-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(
            dir.join("src/dead.rs"),
            "fn f() {\n    let mut x = 1;\n    x = 2;\n}\n",
        )
        .unwrap();
        fs::write(
            dir.join("expect.toml"),
            r#"
[[expect]]
file = "src/dead.rs"
analysis = "dead-stores"
fact = "dead_store"
contains = "\"x\""
"#,
        )
        .unwrap();
        let manifest = dir.join("expect.toml").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(&manifest, &EvalOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("HIT"), "{text}");
        assert!(text.contains("recall: 1/1"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn eval_miss_fails_min_recall() {
        let dir = std::env::temp_dir().join(format!("strata-eval-miss-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.rs"), "fn f() {}\n").unwrap();
        fs::write(
            dir.join("expect.toml"),
            r#"
[[expect]]
file = "a.rs"
analysis = "dead-stores"
fact = "dead_store"
contains = "nonexistent_var"
"#,
        )
        .unwrap();
        let manifest = dir.join("expect.toml").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(
            &manifest,
            &EvalOptions {
                min_recall: Some(1.0),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::FAILURE);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("MISS"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }
}
