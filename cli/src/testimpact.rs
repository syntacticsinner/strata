//! `strata test-impact`: test→entity coverage mapping over the
//! stored call graph (capability catalog X16 first slice —
//! `docs/planning/capability-extensions.md`).
//!
//! `core::testimpact::test_coverage` finds test-attributed function
//! entities (shared `deadcode::entry_point` markers) and walks
//! resolved `call_edge`s outward; this command renders per-test
//! exercised sets, optionally filtered to entities matching
//! `--entity`. `--candidates` additionally reports low-confidence
//! `call_candidate` hints adjacent to the exercised set (X16
//! remainder) — possible targets of unresolved call sites, reported
//! separately and never merged into `exercised`.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use strata_core::error::ErrorClass;
use strata_core::fact_store::FactStore;
use strata_core::result::ResultEnvelope;
use strata_core::testimpact::{test_coverage, TestCoverage};

use crate::cli_error;

/// Parsed `strata test-impact` options.
#[derive(Debug)]
pub struct TestImpactOptions {
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
    /// Maximum call-edge hops from each test root (default 8).
    pub depth: usize,
    /// Cap on exercised entities collected per test (default
    /// unbounded).
    pub per_test: usize,
    /// Cap on tests listed in text output (default 100).
    pub limit: usize,
    /// Restrict exercised entities to ids containing this substring
    /// (case-insensitive); tests with no match are omitted.
    pub entity: Option<String>,
    /// Also report `call_candidate` hints adjacent to each test's
    /// exercised set (low-confidence possible callees of unresolved
    /// call sites).
    pub candidates: bool,
}

impl Default for TestImpactOptions {
    fn default() -> Self {
        Self {
            json: false,
            depth: 8,
            per_test: usize::MAX,
            limit: 100,
            entity: None,
            candidates: false,
        }
    }
}

/// Filter an entity list by the `--entity` substring.
fn filtered_list(
    list: &[strata_core::fact_store::ReachableEntity],
    needle: &Option<String>,
) -> Vec<strata_core::fact_store::ReachableEntity> {
    match needle {
        None => list.to_vec(),
        Some(n) => {
            let n = n.to_lowercase();
            list.iter()
                .filter(|e| e.entity.to_lowercase().contains(&n))
                .cloned()
                .collect()
        }
    }
}

/// Filter a coverage's exercised set by the `--entity` substring.
fn filtered(
    cov: &TestCoverage,
    needle: &Option<String>,
) -> Vec<strata_core::fact_store::ReachableEntity> {
    filtered_list(&cov.exercised, needle)
}

/// Run `strata test-impact <facts.db>`.
pub fn run(db_path: &str, opts: &TestImpactOptions, out: &mut dyn Write) -> ExitCode {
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
    let coverage = match test_coverage(&store, opts.depth, opts.per_test, opts.candidates) {
        Ok(c) => c,
        Err(e) => {
            return cli_error(opts.json, "store_error", ErrorClass::Internal, e);
        }
    };

    // Apply the --entity filter up front so counts and JSON agree.
    let rows: Vec<(&TestCoverage, Vec<strata_core::fact_store::ReachableEntity>)> = coverage
        .iter()
        .map(|c| (c, filtered(c, &opts.entity)))
        .filter(|(_, exercised)| opts.entity.is_none() || !exercised.is_empty())
        .collect();

    let request = serde_json::json!({
        "db": db_path,
        "depth": opts.depth,
        "entity": opts.entity,
        "candidates": opts.candidates,
    });
    if opts.json {
        let env = ResultEnvelope::new(
            "test_impact",
            request,
            serde_json::json!({
                "tests": rows.iter().take(opts.limit).map(|(c, exercised)| {
                    let mut entry = serde_json::json!({
                        "test": c.test,
                        "exercised": exercised.iter().map(|e| serde_json::json!({
                            "entity": e.entity,
                            "depth": e.depth,
                        })).collect::<Vec<_>>(),
                    });
                    if opts.candidates {
                        entry["candidates"] = serde_json::json!(
                            filtered_list(&c.candidates, &opts.entity)
                                .iter()
                                .map(|e| serde_json::json!({
                                    "entity": e.entity,
                                    "depth": e.depth,
                                }))
                                .collect::<Vec<_>>()
                        );
                    }
                    entry
                }).collect::<Vec<_>>(),
                "total_tests": rows.len(),
            }),
        );
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(
            out,
            "{} test(s) with call-graph coverage in {db_path} (depth {}):",
            rows.len(),
            opts.depth
        );
        for (cov, exercised) in rows.iter().take(opts.limit) {
            let _ = writeln!(out, "  {} -> {} exercised", cov.test, exercised.len());
            for e in exercised.iter().take(10) {
                let _ = writeln!(out, "    {} (depth {})", e.entity, e.depth);
            }
            if exercised.len() > 10 {
                let _ = writeln!(out, "    … {} more", exercised.len() - 10);
            }
            if opts.candidates {
                let hints = filtered_list(&cov.candidates, &opts.entity);
                if !hints.is_empty() {
                    let _ = writeln!(
                        out,
                        "    + {} candidate hint(s) (low confidence)",
                        hints.len()
                    );
                    for e in hints.iter().take(5) {
                        let _ = writeln!(out, "      ? {} (depth {})", e.entity, e.depth);
                    }
                }
            }
        }
        if rows.len() > opts.limit {
            let _ = writeln!(out, "  … {} more (use --limit)", rows.len() - opts.limit);
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use strata_core::fact_store::{Fact, Provenance};

    fn temp_store(tag: &str) -> (std::path::PathBuf, FactStore) {
        let dir = std::env::temp_dir().join(format!(
            "strata-testimpact-cli-{tag}-{}",
            std::process::id()
        ));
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
    fn run_reports_coverage_and_entity_filter() {
        let (dir, store) = temp_store("run");
        for id in [
            "function:tests/it.rs::test_it",
            "function:src/lib.rs::helper",
            "function:src/lib.rs::util",
        ] {
            store.insert(&symbol(id)).unwrap();
        }
        store
            .insert(&edge(
                "function:tests/it.rs::test_it",
                "function:src/lib.rs::helper",
            ))
            .unwrap();
        store
            .insert(&edge(
                "function:src/lib.rs::helper",
                "function:src/lib.rs::util",
            ))
            .unwrap();
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(&db_s, &TestImpactOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("1 test(s)"), "{text}");
        assert!(
            text.contains("function:tests/it.rs::test_it -> 2 exercised"),
            "{text}"
        );
        assert!(text.contains("function:src/lib.rs::util"), "{text}");

        // --entity narrows exercised entities to substring matches.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &TestImpactOptions {
                entity: Some("util".into()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("-> 1 exercised"), "{text}");
        assert!(text.contains("::util"), "{text}");
        assert!(!text.contains("::helper (depth"), "{text}");

        // JSON envelope.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &TestImpactOptions {
                json: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\"strata-result/1\""), "{text}");
        assert!(text.contains("test_impact"), "{text}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_store_reports_zero() {
        let (dir, _store) = temp_store("empty");
        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(&db_s, &TestImpactOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("0 test(s)"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }
}
