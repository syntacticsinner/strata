//! `strata impact`: counterfactual impact query — if this entity
//! changed (e.g., a signature change), what is affected?
//! (Capability catalog X32 first slice —
//! `docs/planning/capability-extensions.md`.)
//!
//! Composes two store projections: reverse call-graph reachability
//! (`FactStore::reachable` with `callers = true` — every entity that
//! transitively calls the target) and test coverage
//! (`core::testimpact::test_coverage` — test roots whose exercised
//! set contains the target). Variant-differential impact and
//! signature-level diffing are deferred.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use strata_core::error::ErrorClass;
use strata_core::fact_store::{FactStore, ReachableEntity};
use strata_core::result::ResultEnvelope;
use strata_core::testimpact::test_coverage;

use crate::cli_error;
use crate::dossier;

/// Parsed `strata impact` options.
#[derive(Debug)]
pub struct ImpactOptions {
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
    /// Maximum call-edge hops for both the affected-caller walk and
    /// test coverage (default 8).
    pub depth: usize,
    /// Cap on rows shown per section in text output (default 50;
    /// `--limit 0` = unbounded).
    pub limit: usize,
}

impl Default for ImpactOptions {
    fn default() -> Self {
        Self {
            json: false,
            depth: 8,
            limit: 50,
        }
    }
}

/// A test root covering the target, with the shallowest exercised
/// depth at which the target appears.
struct CoveringTest {
    test: String,
    depth: usize,
}

/// Tests whose exercised set contains `entity_id` (canonical id),
/// shallowest coverage first.
fn covering_tests(
    store: &FactStore,
    entity_id: &str,
    depth: usize,
) -> Result<Vec<CoveringTest>, String> {
    let coverage = test_coverage(store, depth, usize::MAX, false)?;
    let mut out = Vec::new();
    for cov in coverage {
        if let Some(min) = cov
            .exercised
            .iter()
            .filter(|e| e.entity == entity_id)
            .map(|e| e.depth)
            .min()
        {
            out.push(CoveringTest {
                test: cov.test,
                depth: min,
            });
        }
    }
    out.sort_by(|a, b| (a.depth, &a.test).cmp(&(b.depth, &b.test)));
    Ok(out)
}

/// Run `strata impact <facts.db> <entity>`.
pub fn run(db_path: &str, entity_arg: &str, opts: &ImpactOptions, out: &mut dyn Write) -> ExitCode {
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
    let resolved = match dossier::resolve(&store, entity_arg) {
        Ok(r) => r,
        Err(e) => {
            return cli_error(opts.json, "not_found", ErrorClass::NotFound, e);
        }
    };

    // Affected set: entities that transitively call the target
    // (reverse reachability over resolved call edges).
    let affected: Vec<ReachableEntity> =
        match store.reachable(&resolved.id, true, opts.depth, usize::MAX) {
            Ok(r) => r,
            Err(e) => {
                return cli_error(
                    opts.json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error computing impact reachability: {e}"),
                );
            }
        };

    let tests = match covering_tests(&store, &resolved.id, opts.depth) {
        Ok(t) => t,
        Err(e) => {
            return cli_error(opts.json, "store_error", ErrorClass::Internal, e);
        }
    };

    let limit = if opts.limit == 0 {
        usize::MAX
    } else {
        opts.limit
    };
    let request = serde_json::json!({"db": db_path, "entity": entity_arg});
    if opts.json {
        let env = ResultEnvelope::new(
            "impact",
            request,
            serde_json::json!({
                "entity": resolved.id,
                "affected_callers": affected.iter().take(limit).map(|e| serde_json::json!({
                    "entity": e.entity,
                    "depth": e.depth,
                })).collect::<Vec<_>>(),
                "affected_count": affected.len(),
                "covering_tests": tests.iter().take(limit).map(|t| serde_json::json!({
                    "test": t.test,
                    "depth": t.depth,
                })).collect::<Vec<_>>(),
                "covering_test_count": tests.len(),
            }),
        );
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(out, "impact of {} (depth {})", resolved.id, opts.depth);
        let _ = writeln!(out, "affected callers ({}):", affected.len());
        for e in affected.iter().take(limit) {
            let _ = writeln!(out, "  {} (depth {})", e.entity, e.depth);
        }
        if affected.len() > limit {
            let _ = writeln!(out, "  … {} more", affected.len() - limit);
        }
        let _ = writeln!(out, "covering tests ({}):", tests.len());
        for t in tests.iter().take(limit) {
            let _ = writeln!(out, "  {} (depth {})", t.test, t.depth);
        }
        if tests.len() > limit {
            let _ = writeln!(out, "  … {} more", tests.len() - limit);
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
        let dir = std::env::temp_dir().join(format!("strata-impact-{tag}-{}", std::process::id()));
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

    /// Store: app -> mid -> target; test_x -> target; unrelated.
    fn fixture(tag: &str) -> (std::path::PathBuf, FactStore) {
        let (dir, store) = temp_store(tag);
        for id in [
            "function:src/app.rs::app",
            "function:src/mid.rs::mid",
            "function:src/lib.rs::target",
            "function:tests/t.rs::test_x",
            "function:src/lib.rs::unrelated",
        ] {
            store.insert(&symbol(id)).unwrap();
        }
        store
            .insert(&edge(
                "function:src/app.rs::app",
                "function:src/mid.rs::mid",
            ))
            .unwrap();
        store
            .insert(&edge(
                "function:src/mid.rs::mid",
                "function:src/lib.rs::target",
            ))
            .unwrap();
        store
            .insert(&edge(
                "function:tests/t.rs::test_x",
                "function:src/lib.rs::target",
            ))
            .unwrap();
        (dir, store)
    }

    #[test]
    fn impact_reports_callers_and_covering_tests() {
        let (dir, store) = fixture("run");
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(
            &db_s,
            "target",
            &ImpactOptions {
                limit: 0,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("function:src/lib.rs::target"), "{text}");
        // app -> mid -> target and test_x -> target: all three
        // transitively call target.
        assert!(text.contains("affected callers (3):"), "{text}");
        assert!(text.contains("function:src/mid.rs::mid"), "{text}");
        assert!(text.contains("function:src/app.rs::app"), "{text}");
        assert!(text.contains("function:tests/t.rs::test_x"), "{text}");
        // test_x covers target at depth 1.
        assert!(text.contains("covering tests (1):"), "{text}");
        assert!(
            text.contains("function:tests/t.rs::test_x (depth 1)"),
            "{text}"
        );
        // unrelated is not an affected caller.
        assert!(!text.contains("unrelated"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn impact_json_envelope() {
        let (dir, store) = fixture("json");
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(
            &db_s,
            "function:src/lib.rs::target",
            &ImpactOptions {
                json: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\"strata-result/1\""), "{text}");
        assert!(text.contains("\"impact\""), "{text}");
        assert!(text.contains("affected_count"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_entity_is_not_found() {
        let (dir, store) = fixture("nf");
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(&db_s, "nope", &ImpactOptions::default(), &mut out);
        assert_ne!(code, ExitCode::SUCCESS);
        let _ = fs::remove_dir_all(&dir);
    }
}
