//! Test-impact mapping (capability catalog X16 first slice,
//! `docs/planning/capability-extensions.md`): which production
//! entities do stored test-attributed functions transitively
//! exercise?
//!
//! Test recognition reuses [`crate::deadcode::entry_point`]'s
//! `EntryPoint::Test` classification (test path components/basenames,
//! `test_*`/`Test*` names, `tests/` directories) so the two features
//! share one convention. Traversal walks resolved `call_edge` facts
//! only — `call_candidate` hints are low-confidence and deferred.
//! Per-language test-framework conventions beyond the shared markers
//! (e.g., Rust `#[test]` attributes on non-test-named functions,
//! pytest fixtures) remain future work.

use crate::deadcode::{entry_point, EntryPoint};
use crate::entity::EntityKey;
use crate::fact_store::{Fact, FactStore, ReachableEntity};

/// The set of entities one test-attributed function transitively
/// exercises through resolved call edges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestCoverage {
    /// Canonical `function:` entity id of the test root.
    pub test: String,
    /// Entities reachable from the test via `call_edge` facts,
    /// ordered by minimum hop depth then entity id (the
    /// [`FactStore::reachable`] ordering). The test root itself is
    /// not included.
    pub exercised: Vec<ReachableEntity>,
}

/// Compute test→exercised-entity coverage over the stored call
/// graph. Returns one [`TestCoverage`] per test-attributed `function:`
/// symbol fact, sorted by test id. `max_depth` bounds hop distance
/// and `max_per_test` caps each test's exercised set (pass
/// `usize::MAX` for unbounded — traversal still terminates on cycles
/// via `UNION` dedup).
pub fn test_coverage(
    store: &FactStore,
    max_depth: usize,
    max_per_test: usize,
) -> Result<Vec<TestCoverage>, String> {
    // Test roots: `function:` symbol facts whose parsed entity key
    // classifies as a test entry point.
    let mut roots: Vec<String> = Vec::new();
    for fact in store.query_by_type("symbol").map_err(|e| e.to_string())? {
        let Fact::Symbol { id, kind, .. } = &fact else {
            continue;
        };
        if kind != "function" {
            continue;
        }
        let Some(key) = EntityKey::parse(id) else {
            continue;
        };
        if entry_point(&key) == Some(EntryPoint::Test) {
            roots.push(id.clone());
        }
    }
    roots.sort();
    roots.dedup();

    let mut coverage = Vec::with_capacity(roots.len());
    for test in roots {
        // `callers = false` walks caller→callee edges: what the test
        // transitively calls.
        let exercised = store
            .reachable(&test, false, max_depth, max_per_test)
            .map_err(|e| e.to_string())?;
        coverage.push(TestCoverage { test, exercised });
    }
    Ok(coverage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn temp_store(tag: &str) -> (PathBuf, FactStore) {
        let dir =
            std::env::temp_dir().join(format!("strata-testimpact-{tag}-{}", std::process::id()));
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
            provenance: Default::default(),
        }
    }

    fn edge(caller: &str, callee: &str) -> Fact {
        Fact::CallEdge {
            caller: caller.into(),
            callee_text: callee.rsplit("::").next().unwrap_or(callee).into(),
            callee: Some(callee.into()),
            row: 0,
            col: 0,
            provenance: Default::default(),
        }
    }

    #[test]
    fn coverage_maps_tests_to_exercised_entities() {
        let (dir, store) = temp_store("map");
        // test_it -> helper -> util; other_test -> util; prod -> util
        // (untested by tests but reachable from prod).
        for id in [
            "function:tests/it.rs::test_it",
            "function:tests/it.rs::test_other",
            "function:src/lib.rs::helper",
            "function:src/lib.rs::util",
            "function:src/lib.rs::prod",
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
        store
            .insert(&edge(
                "function:tests/it.rs::test_other",
                "function:src/lib.rs::util",
            ))
            .unwrap();
        store
            .insert(&edge(
                "function:src/lib.rs::prod",
                "function:src/lib.rs::util",
            ))
            .unwrap();

        let coverage = test_coverage(&store, 8, usize::MAX).unwrap();
        assert_eq!(coverage.len(), 2);
        let it = coverage
            .iter()
            .find(|c| c.test.ends_with("::test_it"))
            .unwrap();
        let exercised: Vec<&str> = it.exercised.iter().map(|e| e.entity.as_str()).collect();
        assert_eq!(
            exercised,
            vec!["function:src/lib.rs::helper", "function:src/lib.rs::util"]
        );
        // Depths: helper at 1 hop, util at 2.
        assert_eq!(it.exercised[0].depth, 1);
        assert_eq!(it.exercised[1].depth, 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn non_test_functions_are_not_roots() {
        let (dir, store) = temp_store("roots");
        store.insert(&symbol("function:src/lib.rs::main")).unwrap();
        store.insert(&symbol("function:src/lib.rs::foo")).unwrap();
        store
            .insert(&edge(
                "function:src/lib.rs::main",
                "function:src/lib.rs::foo",
            ))
            .unwrap();
        let coverage = test_coverage(&store, 8, usize::MAX).unwrap();
        assert!(coverage.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn depth_bound_limits_coverage() {
        let (dir, store) = temp_store("depth");
        for id in [
            "function:tests/t.rs::test_x",
            "function:src/lib.rs::a",
            "function:src/lib.rs::b",
        ] {
            store.insert(&symbol(id)).unwrap();
        }
        store
            .insert(&edge(
                "function:tests/t.rs::test_x",
                "function:src/lib.rs::a",
            ))
            .unwrap();
        store
            .insert(&edge("function:src/lib.rs::a", "function:src/lib.rs::b"))
            .unwrap();
        let coverage = test_coverage(&store, 1, usize::MAX).unwrap();
        assert_eq!(coverage.len(), 1);
        assert_eq!(coverage[0].exercised.len(), 1);
        assert!(coverage[0].exercised[0].entity.ends_with("::a"));
        let _ = fs::remove_dir_all(&dir);
    }
}
