//! Test-impact mapping (capability catalog X16 first slice,
//! `docs/planning/capability-extensions.md`): which production
//! entities do stored test-attributed functions transitively
//! exercise?
//!
//! Test recognition reuses [`crate::deadcode::entry_point`]'s
//! `EntryPoint::Test` classification (test path components/basenames,
//! `test_*`/`Test*` names, `tests/` directories) plus
//! `symbol_attribute` facts carrying direct test-marker attributes
//! (`#[test]`, `@Test`, ...) so the two features share one
//! convention; `cfg(...)` test-context gates mark test-only code but
//! do not root coverage on their own. Traversal walks resolved `call_edge` facts
//! only by default; `call_candidate` hints (unresolved call sites'
//! possible targets) are low-confidence and opt-in via
//! `include_candidates` — reported separately as
//! [`TestCoverage::candidates`], one hop from the exercised set,
//! never merged into `exercised`.
//! Per-language test-framework conventions beyond the shared markers
//! (e.g., pytest fixtures, Rust `#[tokio::test]`-style attribute
//! arguments) remain future work.

use std::collections::{BTreeMap, BTreeSet};

use crate::deadcode::{entry_point, EntryPoint};
use crate::entity::EntityKey;
use crate::fact_store::{Fact, FactStore, ReachableEntity};
use crate::semantic_model::is_direct_test_marker_attribute;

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
    /// Entities reachable only through `call_candidate` hints —
    /// possible targets of unresolved call sites made by the test
    /// root or an exercised entity. One hop from the exercised set;
    /// candidate targets' own callees are not traversed. Empty unless
    /// `include_candidates` was requested. Entities already in
    /// `exercised` are excluded.
    pub candidates: Vec<ReachableEntity>,
}

/// Compute test→exercised-entity coverage over the stored call
/// graph. Returns one [`TestCoverage`] per test-attributed `function:`
/// symbol fact, sorted by test id. `max_depth` bounds hop distance
/// and `max_per_test` caps each test's exercised set (pass
/// `usize::MAX` for unbounded — traversal still terminates on cycles
/// via `UNION` dedup). When `include_candidates` is set,
/// `call_candidate` hints adjacent to the exercised set are reported
/// in [`TestCoverage::candidates`] (low-confidence; see the struct
/// docs).
pub fn test_coverage(
    store: &FactStore,
    max_depth: usize,
    max_per_test: usize,
    include_candidates: bool,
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

    // Attribute-marked test roots: `symbol_attribute` facts whose
    // attributes include a *direct* test marker (`#[test]`, `@Test`,
    // ...) root coverage even when path/name heuristics miss
    // (capability X16). `cfg(...)` test-context gates alone do not
    // qualify — they mark test-only helpers/fixtures, not tests, so
    // helpers inside `#[cfg(test)]` modules are not listed as
    // separate coverage roots (audit observation, 2026-12-19 batch
    // audit).
    for fact in store
        .query_by_type("symbol_attribute")
        .map_err(|e| e.to_string())?
    {
        let Fact::SymbolAttribute {
            entity_id,
            attributes,
            ..
        } = &fact
        else {
            continue;
        };
        if !attributes
            .iter()
            .any(|a| is_direct_test_marker_attribute(a))
        {
            continue;
        }
        let Some(key) = EntityKey::parse(entity_id) else {
            continue;
        };
        if key.kind == crate::entity::EntityKind::Function {
            roots.push(entity_id.clone());
        }
    }
    roots.sort();
    roots.dedup();

    // `call_candidate` adjacency (caller → possible targets) for the
    // opt-in low-confidence hints. These facts carry no indexed
    // endpoint columns, so this is a single type-scoped scan.
    let mut candidate_edges: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if include_candidates {
        for fact in store
            .query_by_type("call_candidate")
            .map_err(|e| e.to_string())?
        {
            let Fact::CallCandidate {
                caller, candidate, ..
            } = fact
            else {
                continue;
            };
            candidate_edges.entry(caller).or_default().push(candidate);
        }
    }

    let mut coverage = Vec::with_capacity(roots.len());
    for test in roots {
        // `callers = false` walks caller→callee edges: what the test
        // transitively calls.
        let exercised = store
            .reachable(&test, false, max_depth, max_per_test)
            .map_err(|e| e.to_string())?;
        let candidates =
            candidate_hints(&test, &exercised, &candidate_edges, max_depth, max_per_test);
        coverage.push(TestCoverage {
            test,
            exercised,
            candidates,
        });
    }
    Ok(coverage)
}

/// One-hop `call_candidate` hints adjacent to a test's exercised set:
/// possible targets of unresolved call sites in the test root or any
/// exercised entity within `max_depth`. Entities already exercised
/// via resolved edges are excluded; depth is the seed's depth + 1.
fn candidate_hints(
    test: &str,
    exercised: &[ReachableEntity],
    candidate_edges: &BTreeMap<String, Vec<String>>,
    max_depth: usize,
    max_per_test: usize,
) -> Vec<ReachableEntity> {
    if candidate_edges.is_empty() || max_depth == 0 {
        return Vec::new();
    }
    let exercised_ids: BTreeSet<&str> = exercised.iter().map(|e| e.entity.as_str()).collect();
    // Best (minimum) candidate depth per entity.
    let mut best: BTreeMap<String, usize> = BTreeMap::new();
    let consider = |caller: &str, depth: usize, best: &mut BTreeMap<String, usize>| {
        if depth >= max_depth {
            return;
        }
        let Some(targets) = candidate_edges.get(caller) else {
            return;
        };
        for c in targets {
            if c == test || exercised_ids.contains(c.as_str()) {
                continue;
            }
            let d = depth + 1;
            best.entry(c.clone())
                .and_modify(|e| *e = (*e).min(d))
                .or_insert(d);
        }
    };
    consider(test, 0, &mut best);
    for e in exercised {
        consider(&e.entity, e.depth, &mut best);
    }
    let mut hints: Vec<ReachableEntity> = best
        .into_iter()
        .map(|(entity, depth)| ReachableEntity { entity, depth })
        .collect();
    hints.sort_by(|a, b| a.depth.cmp(&b.depth).then_with(|| a.entity.cmp(&b.entity)));
    hints.truncate(max_per_test);
    hints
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

        let coverage = test_coverage(&store, 8, usize::MAX, false).unwrap();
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
        let coverage = test_coverage(&store, 8, usize::MAX, false).unwrap();
        assert!(coverage.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    fn candidate(caller: &str, callee: &str) -> Fact {
        Fact::CallCandidate {
            caller: caller.into(),
            callee_text: "m".into(),
            candidate: callee.into(),
            row: 0,
            col: 0,
            provenance: Default::default(),
        }
    }

    #[test]
    fn candidate_hints_are_opt_in_one_hop_and_exclude_exercised() {
        let (dir, store) = temp_store("cand");
        for id in [
            "function:tests/t.rs::test_x",
            "function:src/lib.rs::helper",
            "function:src/lib.rs::maybe_a",
            "function:src/lib.rs::maybe_b",
            "function:src/lib.rs::deep",
        ] {
            store.insert(&symbol(id)).unwrap();
        }
        store
            .insert(&edge(
                "function:tests/t.rs::test_x",
                "function:src/lib.rs::helper",
            ))
            .unwrap();
        // helper's unresolved call *might* hit maybe_a; the test's
        // own unresolved call *might* hit maybe_b; maybe_a's
        // candidate edge to deep must NOT be traversed (one hop).
        store
            .insert(&candidate(
                "function:src/lib.rs::helper",
                "function:src/lib.rs::maybe_a",
            ))
            .unwrap();
        store
            .insert(&candidate(
                "function:tests/t.rs::test_x",
                "function:src/lib.rs::maybe_b",
            ))
            .unwrap();
        store
            .insert(&candidate(
                "function:src/lib.rs::maybe_a",
                "function:src/lib.rs::deep",
            ))
            .unwrap();
        // A candidate pointing at an already-exercised entity is
        // excluded.
        store
            .insert(&candidate(
                "function:src/lib.rs::helper",
                "function:src/lib.rs::helper",
            ))
            .unwrap();

        // Opt-in only: default run reports no candidates.
        let off = test_coverage(&store, 8, usize::MAX, false).unwrap();
        assert!(off[0].candidates.is_empty());

        let on = test_coverage(&store, 8, usize::MAX, true).unwrap();
        assert_eq!(on.len(), 1);
        let hints: Vec<(&str, usize)> = on[0]
            .candidates
            .iter()
            .map(|e| (e.entity.as_str(), e.depth))
            .collect();
        // maybe_b via the test root (depth 1), maybe_a via helper
        // (depth 2); deep is beyond the one-hop horizon.
        assert_eq!(
            hints,
            vec![
                ("function:src/lib.rs::maybe_b", 1),
                ("function:src/lib.rs::maybe_a", 2),
            ]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn attribute_marked_functions_are_coverage_roots() {
        let (dir, store) = temp_store("attr");
        // `verify` has a plain name/path but carries `#[test]`;
        // `ignored` carries a non-marker attribute and is not a root.
        for id in [
            "function:src/lib.rs::verify",
            "function:src/lib.rs::subject",
            "function:src/lib.rs::ignored",
        ] {
            store.insert(&symbol(id)).unwrap();
        }
        for (entity_id, attrs) in [
            ("function:src/lib.rs::verify", vec!["test"]),
            ("function:src/lib.rs::ignored", vec!["inline"]),
        ] {
            store
                .insert(&Fact::SymbolAttribute {
                    entity_id: entity_id.into(),
                    attributes: attrs.into_iter().map(str::to_string).collect(),
                    file_path: "src/lib.rs".into(),
                    row: 0,
                    col: 0,
                    provenance: Default::default(),
                })
                .unwrap();
        }
        store
            .insert(&edge(
                "function:src/lib.rs::verify",
                "function:src/lib.rs::subject",
            ))
            .unwrap();

        let coverage = test_coverage(&store, 8, usize::MAX, false).unwrap();
        assert_eq!(coverage.len(), 1, "{coverage:?}");
        assert!(coverage[0].test.ends_with("::verify"));
        assert_eq!(coverage[0].exercised.len(), 1);
        assert!(coverage[0].exercised[0].entity.ends_with("::subject"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cfg_gated_helpers_are_not_coverage_roots() {
        let (dir, store) = temp_store("cfggate");
        // `helper` carries only a `cfg(test)` gate (inherited from a
        // test module or declared directly) — test-only code, not a
        // test. `verify` carries a direct `test` marker and roots
        // coverage; `helper` appears only in `verify`'s exercised set.
        for id in [
            "function:src/lib.rs::helper",
            "function:src/lib.rs::verify",
            "function:src/lib.rs::subject",
        ] {
            store.insert(&symbol(id)).unwrap();
        }
        for (entity_id, attrs) in [
            ("function:src/lib.rs::helper", vec!["cfg(test)"]),
            ("function:src/lib.rs::verify", vec!["test"]),
        ] {
            store
                .insert(&Fact::SymbolAttribute {
                    entity_id: entity_id.into(),
                    attributes: attrs.into_iter().map(str::to_string).collect(),
                    file_path: "src/lib.rs".into(),
                    row: 0,
                    col: 0,
                    provenance: Default::default(),
                })
                .unwrap();
        }
        store
            .insert(&edge(
                "function:src/lib.rs::verify",
                "function:src/lib.rs::helper",
            ))
            .unwrap();
        store
            .insert(&edge(
                "function:src/lib.rs::helper",
                "function:src/lib.rs::subject",
            ))
            .unwrap();

        let coverage = test_coverage(&store, 8, usize::MAX, false).unwrap();
        assert_eq!(coverage.len(), 1, "{coverage:?}");
        assert!(coverage[0].test.ends_with("::verify"));
        let exercised: Vec<&str> = coverage[0]
            .exercised
            .iter()
            .map(|e| e.entity.as_str())
            .collect();
        assert_eq!(
            exercised,
            vec![
                "function:src/lib.rs::helper",
                "function:src/lib.rs::subject"
            ]
        );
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
        let coverage = test_coverage(&store, 1, usize::MAX, false).unwrap();
        assert_eq!(coverage.len(), 1);
        assert_eq!(coverage[0].exercised.len(), 1);
        assert!(coverage[0].exercised[0].entity.ends_with("::a"));
        let _ = fs::remove_dir_all(&dir);
    }
}
