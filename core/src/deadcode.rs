//! Project-level dead-code detection (capability X2 first slice —
//! `docs/planning/capability-extensions.md`, entry-point model per
//! `docs/decisions/dead-code-entry-points.md`).
//!
//! Reachability over stored call facts: `call_edge` resolved
//! caller→callee pairs plus `call_candidate` name-match hints form an
//! over-approximating graph; function entities unreachable from the
//! entry-point roots (`main`, test-attributed entities, externally
//! visible `public`/`protected` symbols) are reported
//! as `possibly unreachable` diagnostics under the `strata-dead-code`
//! producer. Module/file-scope calls and unrecognized dynamic entry
//! surfaces are disclosed as provenance assumptions — results are
//! candidates at `Certainty::Likely`, never a gate.

use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::diagnostics::{Diagnostic, DiagnosticKind, Severity};
use crate::entity::{EntityKey, EntityKind};
use crate::explain::{fact_ref, MAX_DERIVED_FROM};
use crate::fact_store::{Certainty, Fact, FactStore, Provenance};
use crate::semantic_model::{is_direct_test_marker_attribute, suppresses_finding};

/// Producer name recorded on persisted dead-code diagnostics.
pub const DEAD_CODE_PRODUCER: &str = "strata-dead-code";

/// One dead-code finding: the diagnostic plus premise `derived_from`
/// links (the entity's own `symbol` fact anchor, when stored).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeadCodeFinding {
    /// The `possibly unreachable` diagnostic.
    pub diagnostic: Diagnostic,
    /// Canonical premise refs — `fact:symbol:{entity_id}` when the
    /// entity's declaration fact is stored.
    pub derived_from: Vec<String>,
}

/// Why an entity is an entry-point root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryPoint {
    /// `main` with at most one container segment.
    Main,
    /// Test-attributed by file path, qualified name, or a recorded
    /// test-marker attribute (`symbol_attribute` facts).
    Test,
}

/// Path components (lowercased) that mark a file or container as
/// test/bench code.
const TEST_COMPONENTS: &[&str] = &["tests", "test", "testing", "__tests__", "benches", "bench"];

fn is_test_basename(basename: &str) -> bool {
    let lower = basename.to_lowercase();
    lower.starts_with("test_")
        || lower.starts_with("test.")
        || lower.contains("_test.")
        || lower.contains(".test.")
        // pytest/unittest discovery pattern `test*.py`.
        || (lower.ends_with(".py") && lower.starts_with("test"))
}

fn is_test_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == "test"
        || lower.starts_with("test_")
        || lower.ends_with("_test")
        || lower.ends_with("_tests")
        || name.starts_with("Test")
        || name.ends_with("Test")
        || name.ends_with("Tests")
}

fn is_test_component(seg: &str) -> bool {
    let lower = seg.to_lowercase();
    TEST_COMPONENTS.contains(&lower.as_str()) || lower.starts_with("test")
}

/// Classify a parsed function entity as an entry-point root, per the
/// decision record. `None` = ordinary function subject to reachability.
pub fn entry_point(key: &EntityKey) -> Option<EntryPoint> {
    if key.kind != EntityKind::Function {
        return None;
    }
    // `main` at file scope or one container deep (Java `App.main`).
    if key.name == "main" && key.path.len() <= 1 {
        return Some(EntryPoint::Main);
    }
    // Test file markers: directory components plus basename patterns.
    let file_test = key
        .file
        .split('/')
        .any(|c| TEST_COMPONENTS.contains(&c.to_lowercase().as_str()))
        || key
            .file
            .rsplit('/')
            .next()
            .map(is_test_basename)
            .unwrap_or(false);
    // Test container/name markers: `mod tests`, `TestFoo` classes,
    // `test_*`/`Test*` functions.
    let name_test = is_test_name(&key.name) || key.path.iter().any(|seg| is_test_component(seg));
    if file_test || name_test {
        return Some(EntryPoint::Test);
    }
    None
}

/// Extract the `function:` entity id and parsed key from a fact, when
/// the fact carries one (`symbol.id`, call-edge endpoints).
fn function_entity(id: &str) -> Option<EntityKey> {
    if !id.starts_with("function:") {
        return None;
    }
    let key = EntityKey::parse(id)?;
    (key.kind == EntityKind::Function).then_some(key)
}

/// Compute unreachable function entities over the stored call graph.
///
/// Returns findings sorted by entity id. Each finding's
/// `derived_from` anchors to the entity's `symbol` fact when one is
/// stored; truncation follows [`MAX_DERIVED_FROM`] (never hit — at
/// most one link per finding).
pub fn dead_functions(store: &FactStore) -> Result<Vec<DeadCodeFinding>, String> {
    // id -> parsed key, plus id -> symbol-fact premise ref.
    let mut universe: BTreeMap<String, EntityKey> = BTreeMap::new();
    let mut symbol_links: BTreeMap<String, String> = BTreeMap::new();

    for fact in store.query_by_type("symbol").map_err(|e| e.to_string())? {
        if let Fact::Symbol { id, kind, .. } = &fact {
            if kind == "function" {
                if let Some(key) = function_entity(id) {
                    universe.entry(id.clone()).or_insert(key);
                }
                symbol_links.insert(id.clone(), fact_ref(&fact, "symbol"));
            }
        }
    }

    // caller -> callees (resolved edges + candidate hints).
    let mut adjacency: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let note_endpoint = |id: &str, universe: &mut BTreeMap<String, EntityKey>| {
        if let Some(key) = function_entity(id) {
            universe.entry(id.to_string()).or_insert(key);
        }
    };
    for fact in store
        .query_by_type("call_edge")
        .map_err(|e| e.to_string())?
    {
        if let Fact::CallEdge { caller, callee, .. } = &fact {
            note_endpoint(caller, &mut universe);
            if let Some(c) = callee {
                note_endpoint(c, &mut universe);
                adjacency.entry(caller.clone()).or_default().push(c.clone());
            }
        }
    }
    for fact in store
        .query_by_type("call_candidate")
        .map_err(|e| e.to_string())?
    {
        if let Fact::CallCandidate {
            caller, candidate, ..
        } = &fact
        {
            note_endpoint(caller, &mut universe);
            note_endpoint(candidate, &mut universe);
            adjacency
                .entry(caller.clone())
                .or_default()
                .push(candidate.clone());
        }
    }

    // Test-attributed entities: `symbol_attribute` facts carrying a
    // direct test marker (`#[test]`, `@Test`, ...) mark their entity
    // as an entry-point root even when path/name heuristics miss
    // (capability X16). `cfg(...)` test-context gates alone do not
    // qualify — they mark test-only helpers/fixtures, not tests, so
    // cfg-gated helpers stay subject to reachability (audit
    // observation, 2026-12-19 batch audit).
    let mut attribute_roots: BTreeSet<String> = BTreeSet::new();
    for fact in store
        .query_by_type("symbol_attribute")
        .map_err(|e| e.to_string())?
    {
        if let Fact::SymbolAttribute {
            entity_id,
            attributes,
            ..
        } = &fact
        {
            if attributes
                .iter()
                .any(|a| is_direct_test_marker_attribute(a))
            {
                attribute_roots.insert(entity_id.clone());
            }
        }
    }

    // Externally visible entities: `symbol_visibility` facts recording
    // `public`/`protected` mark library/API surface that external
    // callers may reach even when the internal call graph shows no
    // path (capability X19 first slice — shrinks the documented
    // "public API consumed externally" false-positive class).
    // `restricted`/`package`/`private`/`None` stay subject to
    // reachability.
    let mut visibility_roots: BTreeSet<String> = BTreeSet::new();
    for fact in store
        .query_by_type("symbol_visibility")
        .map_err(|e| e.to_string())?
    {
        if let Fact::SymbolVisibility {
            entity_id,
            visibility,
            ..
        } = &fact
        {
            if matches!(visibility.as_str(), "public" | "protected") {
                visibility_roots.insert(entity_id.clone());
            }
        }
    }

    // Source-level suppressions: `symbol_attribute` facts carrying a
    // suppression attribute for this finding's rule (`#[allow(dead_code)]`,
    // `#[expect(unused)]`, `@SuppressWarnings("unused")`) mark the entity
    // as intentionally uncalled — the attribute-level counterpart of
    // `strata.toml` `[[suppress]]` (X18; decision
    // `attribute-level-suppressions.md`). Findings are dropped, not
    // roots: a suppressed entity never enters `visited` either way, so
    // its callees' reachability is unaffected.
    let mut suppressed: BTreeSet<String> = BTreeSet::new();
    for fact in store
        .query_by_type("symbol_attribute")
        .map_err(|e| e.to_string())?
    {
        if let Fact::SymbolAttribute {
            entity_id,
            attributes,
            ..
        } = &fact
        {
            if attributes
                .iter()
                .any(|a| suppresses_finding(a, "deadcode.unreachable-function"))
            {
                suppressed.insert(entity_id.clone());
            }
        }
    }

    // BFS from entry-point roots.
    let mut visited: BTreeSet<String> = BTreeSet::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    for (id, key) in &universe {
        if entry_point(key).is_some()
            || attribute_roots.contains(id)
            || visibility_roots.contains(id)
        {
            visited.insert(id.clone());
            queue.push_back(id.clone());
        }
    }
    while let Some(node) = queue.pop_front() {
        if let Some(callees) = adjacency.get(&node) {
            for callee in callees {
                if visited.insert(callee.clone()) {
                    queue.push_back(callee.clone());
                }
            }
        }
    }

    // Dead = universe members never visited. Sort by entity id for
    // deterministic output.
    let mut findings = Vec::new();
    for (id, key) in &universe {
        if visited.contains(id) || suppressed.contains(id) {
            continue;
        }
        let mut derived_from = Vec::new();
        if let Some(link) = symbol_links.get(id) {
            derived_from.push(link.clone());
        }
        derived_from.truncate(MAX_DERIVED_FROM);
        findings.push(DeadCodeFinding {
            diagnostic: Diagnostic::new(
                DiagnosticKind::AnalysisFinding,
                Severity::Warning,
                format!(
                    "possibly unreachable function `{id}` — no resolved call path from entry points"
                ),
                key.file.clone(),
                0,
                0,
                DEAD_CODE_PRODUCER,
            )
            .with_rule_id("deadcode.unreachable-function"),
            derived_from,
        });
    }
    Ok(findings)
}

/// Provenance template for persisted dead-code diagnostics.
pub fn dead_code_provenance(source: &str) -> Provenance {
    Provenance {
        source: source.to_string(),
        producer: DEAD_CODE_PRODUCER.to_string(),
        configuration: None,
        assumptions: vec![
            "reachability over resolved call_edge plus call_candidate name-match hints".to_string(),
            "module/file-scope calls (Python __main__ blocks, script top level) are not recorded as call edges".to_string(),
            "public API consumed externally, FFI/no_mangle exports, reflection, and unresolved dynamic dispatch may be entry points the model does not see".to_string(),
        ],
        source_kind: None,
        revision: None,
        certainty: Certainty::Likely,
        producer_version: None,
        derived_from: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn temp_store(tag: &str) -> (PathBuf, FactStore) {
        let dir =
            std::env::temp_dir().join(format!("strata-deadcode-{tag}-{}", std::process::id()));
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

    fn candidate(caller: &str, callee: &str) -> Fact {
        Fact::CallCandidate {
            caller: caller.into(),
            callee_text: callee.rsplit("::").next().unwrap_or(callee).into(),
            candidate: callee.into(),
            row: 0,
            col: 0,
            provenance: Provenance::default(),
        }
    }

    #[test]
    fn entry_point_classification() {
        let k = |id: &str| EntityKey::parse(id).unwrap();
        assert_eq!(
            entry_point(&k("function:src/main.rs::main")),
            Some(EntryPoint::Main)
        );
        assert_eq!(
            entry_point(&k("function:src/App.java::App::main")),
            Some(EntryPoint::Main)
        );
        assert_eq!(
            entry_point(&k("function:tests/it.rs::check")),
            Some(EntryPoint::Test)
        );
        assert_eq!(
            entry_point(&k("function:src/lib.rs::TestFoo::run")),
            Some(EntryPoint::Test)
        );
        assert_eq!(
            entry_point(&k("function:src/lib.rs::test_helper")),
            Some(EntryPoint::Test)
        );
        assert_eq!(entry_point(&k("function:src/lib.rs::foo")), None);
        assert_eq!(entry_point(&k("function:src/lib.rs::domain")), None);
        assert_eq!(entry_point(&k("function:src/lib.rs::latest")), None);
    }

    #[test]
    fn unreachable_functions_flagged_transitively() {
        let (dir, store) = temp_store("reach");
        // main -> a -> b (live chain); c -> d (dead chain); e alone.
        for id in [
            "function:src/main.rs::main",
            "function:src/lib.rs::a",
            "function:src/lib.rs::b",
            "function:src/lib.rs::c",
            "function:src/lib.rs::d",
            "function:src/lib.rs::e",
        ] {
            store.insert(&symbol(id)).unwrap();
        }
        store
            .insert(&edge(
                "function:src/main.rs::main",
                "function:src/lib.rs::a",
            ))
            .unwrap();
        store
            .insert(&edge("function:src/lib.rs::a", "function:src/lib.rs::b"))
            .unwrap();
        store
            .insert(&edge("function:src/lib.rs::c", "function:src/lib.rs::d"))
            .unwrap();

        let findings = dead_functions(&store).unwrap();
        let flagged: Vec<&str> = findings
            .iter()
            .map(|f| f.diagnostic.message.as_str())
            .collect();
        assert_eq!(findings.len(), 3, "{flagged:?}");
        assert!(findings
            .iter()
            .any(|f| f.diagnostic.message.contains("::c`")));
        assert!(findings
            .iter()
            .any(|f| f.diagnostic.message.contains("::d`")));
        assert!(findings
            .iter()
            .any(|f| f.diagnostic.message.contains("::e`")));
        // Each finding anchors to its symbol fact.
        assert!(findings
            .iter()
            .all(|f| f.derived_from[0].starts_with("fact:symbol:function:")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn candidate_edges_keep_targets_alive() {
        let (dir, store) = temp_store("cand");
        store.insert(&symbol("function:src/main.rs::main")).unwrap();
        store
            .insert(&symbol("function:src/lib.rs::dyn_target"))
            .unwrap();
        store
            .insert(&candidate(
                "function:src/main.rs::main",
                "function:src/lib.rs::dyn_target",
            ))
            .unwrap();
        let findings = dead_functions(&store).unwrap();
        assert!(findings.is_empty(), "{findings:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_entities_are_roots() {
        let (dir, store) = temp_store("test");
        store
            .insert(&symbol("function:tests/it.rs::check"))
            .unwrap();
        store
            .insert(&symbol("function:src/lib.rs::helper_used_by_test"))
            .unwrap();
        store
            .insert(&edge(
                "function:tests/it.rs::check",
                "function:src/lib.rs::helper_used_by_test",
            ))
            .unwrap();
        let findings = dead_functions(&store).unwrap();
        assert!(findings.is_empty(), "{findings:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    fn symbol_attribute(entity_id: &str, attributes: &[&str]) -> Fact {
        Fact::SymbolAttribute {
            entity_id: entity_id.into(),
            attributes: attributes.iter().map(|s| s.to_string()).collect(),
            file_path: "src/lib.rs".into(),
            row: 0,
            col: 0,
            provenance: Provenance::default(),
        }
    }

    #[test]
    fn attribute_marked_tests_are_roots() {
        let (dir, store) = temp_store("attr");
        // `check` has a plain name and lives outside test paths, but
        // carries `#[test]`; `skipped` carries a non-marker attribute
        // and stays reachable-subject.
        store.insert(&symbol("function:src/lib.rs::check")).unwrap();
        store
            .insert(&symbol("function:src/lib.rs::used_by_check"))
            .unwrap();
        store
            .insert(&symbol("function:src/lib.rs::skipped"))
            .unwrap();
        store
            .insert(&symbol_attribute("function:src/lib.rs::check", &["test"]))
            .unwrap();
        store
            .insert(&symbol_attribute(
                "function:src/lib.rs::skipped",
                &["inline"],
            ))
            .unwrap();
        store
            .insert(&edge(
                "function:src/lib.rs::check",
                "function:src/lib.rs::used_by_check",
            ))
            .unwrap();

        let findings = dead_functions(&store).unwrap();
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(findings[0].diagnostic.message.contains("::skipped`"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn suppression_attributes_drop_findings() {
        let (dir, store) = temp_store("suppress");
        // `intentional` is unreachable but carries `#[allow(dead_code)]`;
        // `expect_unused` carries `#[expect(unused)]`; `java_suppressed`
        // carries `@SuppressWarnings("unused")`. `plain` has no
        // suppression and is reported.
        for id in [
            "function:src/lib.rs::intentional",
            "function:src/lib.rs::expect_unused",
            "function:src/lib.rs::java_suppressed",
            "function:src/lib.rs::plain",
        ] {
            store.insert(&symbol(id)).unwrap();
        }
        store
            .insert(&symbol_attribute(
                "function:src/lib.rs::intentional",
                &["allow(dead_code)"],
            ))
            .unwrap();
        store
            .insert(&symbol_attribute(
                "function:src/lib.rs::expect_unused",
                &["expect(unused)"],
            ))
            .unwrap();
        store
            .insert(&symbol_attribute(
                "function:src/lib.rs::java_suppressed",
                &["SuppressWarnings(\"unused\")"],
            ))
            .unwrap();

        let findings = dead_functions(&store).unwrap();
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(findings[0].diagnostic.message.contains("::plain`"));
        let _ = fs::remove_dir_all(&dir);
    }

    fn symbol_visibility(entity_id: &str, visibility: &str) -> Fact {
        Fact::SymbolVisibility {
            entity_id: entity_id.into(),
            visibility: visibility.into(),
            file_path: "src/lib.rs".into(),
            row: 0,
            col: 0,
            provenance: Provenance::default(),
        }
    }

    #[test]
    fn public_visibility_is_entry_root() {
        let (dir, store) = temp_store("vis");
        // `api` is public but never called internally — externally
        // visible, so it and its callee are live. `helper` is
        // private and unreferenced — dead. `restricted`/`package`
        // stay subject to reachability.
        for id in [
            "function:src/lib.rs::api",
            "function:src/lib.rs::api_helper",
            "function:src/lib.rs::helper",
            "function:src/lib.rs::crate_only",
        ] {
            store.insert(&symbol(id)).unwrap();
        }
        store
            .insert(&symbol_visibility("function:src/lib.rs::api", "public"))
            .unwrap();
        store
            .insert(&symbol_visibility(
                "function:src/lib.rs::crate_only",
                "restricted",
            ))
            .unwrap();
        store
            .insert(&symbol_visibility("function:src/lib.rs::helper", "private"))
            .unwrap();
        store
            .insert(&edge(
                "function:src/lib.rs::api",
                "function:src/lib.rs::api_helper",
            ))
            .unwrap();

        let findings = dead_functions(&store).unwrap();
        assert_eq!(findings.len(), 2, "{findings:?}");
        assert!(findings
            .iter()
            .any(|f| f.diagnostic.message.contains("::helper`")));
        assert!(findings
            .iter()
            .any(|f| f.diagnostic.message.contains("::crate_only`")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cfg_test_gated_helpers_are_not_roots() {
        let (dir, store) = temp_store("cfgt");
        // `#[cfg(test)]` gates mark test-only *code*, not tests: a
        // gated helper with no direct test marker is not an
        // entry-point root (audit observation, 2026-12-19 batch
        // audit). Reached from a real `#[test]` function it is
        // exercised; an uncalled gated orphan is reported dead.
        for id in [
            "function:src/lib.rs::gated_helper",
            "function:src/lib.rs::gated_target",
            "function:src/lib.rs::run_checks",
            "function:src/lib.rs::gated_orphan",
        ] {
            store.insert(&symbol(id)).unwrap();
        }
        store
            .insert(&symbol_attribute(
                "function:src/lib.rs::gated_helper",
                &["cfg(test)"],
            ))
            .unwrap();
        store
            .insert(&symbol_attribute(
                "function:src/lib.rs::gated_orphan",
                &["cfg(test)"],
            ))
            .unwrap();
        store
            .insert(&symbol_attribute(
                "function:src/lib.rs::run_checks",
                &["test"],
            ))
            .unwrap();
        store
            .insert(&edge(
                "function:src/lib.rs::run_checks",
                "function:src/lib.rs::gated_helper",
            ))
            .unwrap();
        store
            .insert(&edge(
                "function:src/lib.rs::gated_helper",
                "function:src/lib.rs::gated_target",
            ))
            .unwrap();
        let findings = dead_functions(&store).unwrap();
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(findings[0].diagnostic.message.contains("::gated_orphan"));
        let _ = fs::remove_dir_all(&dir);
    }
}
