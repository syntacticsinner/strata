//! Model consistency oracles (capability catalog X7 first slice —
//! `docs/planning/capability-extensions.md`; see
//! `docs/decisions/model-consistency-oracles.md`).
//!
//! Oracles are cheap, high-precision checks that the *stored model* is
//! internally consistent — contradictions between fact families that
//! indicate stale stores, partial runs, or producer bugs. They read
//! facts only (no filesystem, no reparsing) and emit
//! [`crate::diagnostics::Diagnostic`]s under the
//! [`ORACLE_PRODUCER`] producer.
//!
//! First-slice checks:
//!
//! - `entity_file_anchor`: `symbol`/`import`/`reference` facts whose
//!   `file_path` has no `file:` `semantic_entity` anchor — facts for a
//!   file the entities pass never covered (partial/stale store).
//! - `call_edge_file_anchor`: `call_edge` caller/callee entity ids whose
//!   file component has no `semantic_entity` anchor.
//! - `build_edge_endpoint`: `build_edge` endpoints with canonical
//!   `build-target:`/`build-command:`/`build-unit:` ids that match no
//!   `canonical_target`/`build_command`/`build_unit` fact.
//!
//! Known limitations: entity-id *leaf* matching is not attempted
//! (disambiguated `symbol` ids and call-edge ids can legitimately
//! differ). When a filesystem `root` is supplied (CLI `--root`), an
//! additional `file_exists` check verifies that files referenced by
//! `file`/`semantic_entity`/`diagnostic` facts exist on disk —
//! catching moved trees and stale stores. Build-target source/output
//! path checks remain deferred.
//!
//! Every [`OracleFinding`] carries `derived_from` links — canonical
//! [`crate::explain::fact_ref`] references to the stored facts the
//! check inspected as evidence (bounded by
//! [`crate::explain::MAX_DERIVED_FROM`]) — so `strata oracles --store`
//! diagnostics are derivable back to their premises (capability X27
//! remainder; see `docs/decisions/finding-derivation-links.md`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::diagnostics::{Diagnostic, DiagnosticKind, Severity};
use crate::entity::EntityKey;
use crate::explain::{fact_ref, MAX_DERIVED_FROM};
use crate::fact_store::{Fact, FactStore};

/// Producer tag stamped on oracle diagnostics and their facts.
pub const ORACLE_PRODUCER: &str = "strata-oracles";

/// One oracle result: the diagnostic plus the canonical `fact:` refs
/// of the stored facts it was derived from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OracleFinding {
    /// The consistency diagnostic.
    pub diagnostic: Diagnostic,
    /// `fact:{type}:{key}` refs of the premise facts inspected by the
    /// check, sorted and deduplicated, capped at
    /// [`MAX_DERIVED_FROM`].
    pub derived_from: Vec<String>,
    /// Whether the premise list was truncated at [`MAX_DERIVED_FROM`].
    pub links_truncated: bool,
}

/// Build an [`OracleFinding`] from a diagnostic and its premise refs.
fn finding(diagnostic: Diagnostic, mut refs: Vec<String>) -> OracleFinding {
    refs.sort();
    refs.dedup();
    let truncated = refs.len() > MAX_DERIVED_FROM;
    refs.truncate(MAX_DERIVED_FROM);
    OracleFinding {
        diagnostic,
        derived_from: refs,
        links_truncated: truncated,
    }
}

fn symbol_file(fact: &Fact) -> Option<&str> {
    match fact {
        Fact::Symbol { file_path, .. } => Some(file_path),
        _ => None,
    }
}

fn import_file(fact: &Fact) -> Option<&str> {
    match fact {
        Fact::Import { file_path, .. } => Some(file_path),
        _ => None,
    }
}

fn reference_file(fact: &Fact) -> Option<&str> {
    match fact {
        Fact::Reference { file_path, .. } => Some(file_path),
        _ => None,
    }
}

/// Extract a fact's file path for the entity-file check.
type FileExtractor = fn(&Fact) -> Option<&str>;

/// `(fact type, file-path extractor)` pairs for the entity-file check.
const ENTITY_FACT_FAMILIES: &[(&str, FileExtractor)] = &[
    ("symbol", symbol_file),
    ("import", import_file),
    ("reference", reference_file),
];

/// Files anchored by `file:` `semantic_entity` facts.
fn anchored_files(store: &FactStore) -> Result<BTreeSet<String>, String> {
    let mut files = BTreeSet::new();
    for fact in store
        .query_by_type("semantic_entity")
        .map_err(|e| e.to_string())?
    {
        if let Fact::SemanticEntity { entity_id, .. } = fact {
            if let Some(key) = EntityKey::parse(&entity_id) {
                files.insert(key.file);
            }
        }
    }
    Ok(files)
}

/// `entity_file_anchor`: facts referencing files with no anchor.
fn entity_file_anchor(
    store: &FactStore,
    anchored: &BTreeSet<String>,
    findings: &mut Vec<OracleFinding>,
) -> Result<(), String> {
    // file -> (fact families, premise refs) referencing it
    let mut hits: BTreeMap<String, (BTreeSet<&'static str>, Vec<String>)> = BTreeMap::new();
    for &(family, extract) in ENTITY_FACT_FAMILIES {
        for fact in store.query_by_type(family).map_err(|e| e.to_string())? {
            if let Some(file_path) = extract(&fact) {
                if !anchored.contains(file_path) {
                    let entry = hits.entry(file_path.to_string()).or_default();
                    entry.0.insert(family);
                    entry.1.push(fact_ref(&fact, family));
                }
            }
        }
    }
    for (file, (families, refs)) in hits {
        let list = families.into_iter().collect::<Vec<_>>().join("/");
        findings.push(finding(
            Diagnostic::new(
                DiagnosticKind::AnalysisFinding,
                Severity::Warning,
                format!(
                    "{list} facts reference this file but no semantic_entity anchor exists \
                     (partial run or stale store)"
                ),
                file,
                0,
                0,
                ORACLE_PRODUCER,
            )
            .with_rule_id("oracles.entity-file-anchor"),
            refs,
        ));
    }
    Ok(())
}

/// `call_edge_file_anchor`: call-graph endpoints in unanchored files.
fn call_edge_file_anchor(
    store: &FactStore,
    anchored: &BTreeSet<String>,
    findings: &mut Vec<OracleFinding>,
) -> Result<(), String> {
    // file -> premise refs of edges with unanchored endpoints
    let mut hits: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for fact in store
        .query_by_type("call_edge")
        .map_err(|e| e.to_string())?
    {
        let Fact::CallEdge { caller, callee, .. } = &fact else {
            continue;
        };
        let mut touched = BTreeSet::new();
        for id in [Some(caller.as_str()), callee.as_deref()]
            .into_iter()
            .flatten()
        {
            if let Some(key) = EntityKey::parse(id) {
                if !anchored.contains(&key.file) {
                    touched.insert(key.file);
                }
            }
        }
        let link = fact_ref(&fact, "call_edge");
        for file in touched {
            hits.entry(file).or_default().push(link.clone());
        }
    }
    for (file, refs) in hits {
        let count = refs.len();
        findings.push(finding(
            Diagnostic::new(
                DiagnosticKind::AnalysisFinding,
                Severity::Warning,
                format!(
                    "{count} call_edge fact(s) have endpoint(s) in this file but no \
                     semantic_entity anchor exists (partial run or stale store)"
                ),
                file,
                0,
                0,
                ORACLE_PRODUCER,
            )
            .with_rule_id("oracles.call-edge-file-anchor"),
            refs,
        ));
    }
    Ok(())
}

/// Canonical id sets for `build_edge_endpoint` resolution.
struct BuildIds {
    targets: BTreeSet<String>,
    commands: BTreeSet<String>,
    units: BTreeSet<String>,
    /// project id -> manifest path (for diagnostic file attribution).
    manifests: BTreeMap<String, String>,
}

fn collect_build_ids(store: &FactStore) -> Result<BuildIds, String> {
    let mut ids = BuildIds {
        targets: BTreeSet::new(),
        commands: BTreeSet::new(),
        units: BTreeSet::new(),
        manifests: BTreeMap::new(),
    };
    for fact in store
        .query_by_type("build_target")
        .map_err(|e| e.to_string())?
    {
        if let Fact::CanonicalTarget { target, .. } = fact {
            ids.targets.insert(target.id);
        }
    }
    for fact in store
        .query_by_type("build_command")
        .map_err(|e| e.to_string())?
    {
        if let Fact::BuildCommand { command, .. } = fact {
            ids.commands.insert(command.id);
        }
    }
    for fact in store
        .query_by_type("build_unit")
        .map_err(|e| e.to_string())?
    {
        if let Fact::BuildUnit { unit, .. } = fact {
            ids.units.insert(unit.id);
        }
    }
    for fact in store
        .query_by_type("build_project")
        .map_err(|e| e.to_string())?
    {
        if let Fact::BuildProject { id, manifest, .. } = fact {
            ids.manifests.insert(id, manifest);
        }
    }
    Ok(ids)
}

/// Whether a `build_edge` endpoint resolves to a stored canonical fact.
/// Path-like endpoints (generated artifacts, sources) are not
/// id-checked in this slice.
fn known_endpoint(endpoint: &str, ids: &BuildIds) -> bool {
    if endpoint.starts_with("build-target:") {
        ids.targets.contains(endpoint)
    } else if endpoint.starts_with("build-command:") {
        ids.commands.contains(endpoint)
    } else if endpoint.starts_with("build-unit:") {
        ids.units.contains(endpoint)
    } else {
        true
    }
}

/// `build_edge_endpoint`: canonical endpoints with no backing fact.
fn build_edge_endpoint(
    store: &FactStore,
    ids: &BuildIds,
    findings: &mut Vec<OracleFinding>,
) -> Result<(), String> {
    // endpoint id -> (edge kind, project, premise refs)
    let mut missing: BTreeMap<String, (String, String, Vec<String>)> = BTreeMap::new();
    for fact in store
        .query_by_type("build_edge")
        .map_err(|e| e.to_string())?
    {
        let Fact::BuildEdge { project, edge, .. } = &fact else {
            continue;
        };
        let kind = serde_json::to_value(edge.kind)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "unknown".to_string());
        let link = fact_ref(&fact, "build_edge");
        for endpoint in [&edge.from, &edge.to] {
            if !known_endpoint(endpoint, ids) {
                let entry = missing
                    .entry(endpoint.clone())
                    .or_insert_with(|| (kind.clone(), project.clone(), Vec::new()));
                entry.2.push(link.clone());
            }
        }
    }
    for (endpoint, (kind, project, refs)) in missing {
        let file = ids
            .manifests
            .get(&project)
            .cloned()
            .unwrap_or_else(|| project.clone());
        findings.push(finding(
            Diagnostic::new(
                DiagnosticKind::AnalysisFinding,
                Severity::Warning,
                format!(
                    "build_edge ({kind}) references unknown canonical endpoint \
                     `{endpoint}` — no matching build fact in the store"
                ),
                file,
                0,
                0,
                ORACLE_PRODUCER,
            )
            .with_rule_id("oracles.build-edge-endpoint"),
            refs,
        ));
    }
    Ok(())
}

/// `file_exists`: paths referenced by `file`/`semantic_entity`/
/// `diagnostic` facts that do not exist under `root` (X7 remainder —
/// enabled via `strata oracles --root`). Relative paths resolve
/// against `root`; absolute paths are checked as-is.
fn file_exists(
    store: &FactStore,
    root: &Path,
    findings: &mut Vec<OracleFinding>,
) -> Result<(), String> {
    // path -> premise refs of facts referencing it
    let mut paths: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for fact in store.query_by_type("file").map_err(|e| e.to_string())? {
        if let Fact::File { path, .. } = &fact {
            paths
                .entry(path.clone())
                .or_default()
                .push(fact_ref(&fact, "file"));
        }
    }
    for fact in store
        .query_by_type("semantic_entity")
        .map_err(|e| e.to_string())?
    {
        if let Fact::SemanticEntity { entity_id, .. } = &fact {
            if let Some(key) = EntityKey::parse(entity_id) {
                paths
                    .entry(key.file)
                    .or_default()
                    .push(fact_ref(&fact, "semantic_entity"));
            }
        }
    }
    for fact in store
        .query_by_type("diagnostic")
        .map_err(|e| e.to_string())?
    {
        if let Fact::Diagnostic { diagnostic, .. } = &fact {
            paths
                .entry(diagnostic.file.clone())
                .or_default()
                .push(fact_ref(&fact, "diagnostic"));
        }
    }
    for (path, refs) in paths {
        if path.is_empty() {
            continue;
        }
        let full: PathBuf = {
            let p = Path::new(&path);
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                root.join(p)
            }
        };
        if !full.try_exists().unwrap_or(false) {
            findings.push(finding(
                Diagnostic::new(
                    DiagnosticKind::AnalysisFinding,
                    Severity::Warning,
                    format!(
                        "facts reference `{path}` but it does not exist under \
                         --root `{}` (moved tree or stale store)",
                        root.display()
                    ),
                    path,
                    0,
                    0,
                    ORACLE_PRODUCER,
                )
                .with_rule_id("oracles.file-existence"),
                refs,
            ));
        }
    }
    Ok(())
}

/// Whether `version` is a plausible version/spec string for
/// `ecosystem`. Deliberately permissive — only obviously
/// unsatisfiable records flag (X7 spec-satisfiability remainder).
fn spec_plausible(ecosystem: &str, version: &str) -> bool {
    let v = version.trim();
    if v.is_empty() {
        return false;
    }
    match ecosystem {
        "cargo" => cargo_req_plausible(v),
        "npm" => npm_spec_plausible(v),
        "python" => python_spec_plausible(v),
        "go" => go_version_plausible(v),
        _ => true,
    }
}

/// Cargo version req: comma-separated `[op] version` clauses where
/// the body is digits/dots with optional pre-release/build suffixes
/// and `*`/`x` wildcards.
fn cargo_req_plausible(v: &str) -> bool {
    if v == "*" {
        return true;
    }
    v.split(',').all(|clause| {
        let c = clause.trim();
        if c.is_empty() {
            return false;
        }
        let body = c.trim_start_matches(|ch| "=^~<>!".contains(ch)).trim();
        !body.is_empty()
            && body
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ".*xX+-_".contains(ch))
            && body
                .chars()
                .any(|ch| ch.is_ascii_digit() || ch == '*' || ch == 'x' || ch == 'X')
    })
}

/// npm spec: semver ranges and dist-tags, skipping non-semver
/// references (URLs, git/file/workspace/patch aliases) that are
/// satisfiable by other means.
fn npm_spec_plausible(v: &str) -> bool {
    let lower = v.to_lowercase();
    if lower.contains("://")
        || [
            "git",
            "git+",
            "file:",
            "link:",
            "workspace:",
            "portal:",
            "patch:",
            "npm:",
            "github:",
            "gitlab:",
            "bitbucket:",
            "http:",
        ]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        return true;
    }
    if !v
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || ".*xX^~<>=!|,+- _".contains(c))
    {
        return false;
    }
    // A digit/wildcard makes it a range; a pure identifier is a
    // dist-tag (`latest`, `next`, ...).
    v.chars()
        .any(|c| c.is_ascii_digit() || c == '*' || c == 'x' || c == 'X')
        || v.chars()
            .all(|c| c.is_ascii_alphabetic() || "._-".contains(c))
}

/// Python spec (requirements.txt-style): strip any `;` environment
/// marker, skip direct references (`@`, URLs), then validate
/// PEP 440-ish comma-separated clauses.
fn python_spec_plausible(v: &str) -> bool {
    let spec = v.split(';').next().unwrap_or("").trim();
    if spec.is_empty() {
        return v.trim() == "*";
    }
    if spec.contains("://") || spec.contains('@') {
        return true;
    }
    spec.split(',').all(|clause| {
        let c = clause.trim();
        if c.is_empty() {
            return false;
        }
        // `===` arbitrary equality accepts any string.
        if let Some(body) = c.strip_prefix("===") {
            return !body.trim().is_empty();
        }
        let body = c.trim_start_matches(|ch| "=!<>~".contains(ch)).trim();
        !body.is_empty()
            && body
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ".*!+_-".contains(ch))
            && (body == "*" || body.chars().any(|ch| ch.is_ascii_digit() || ch == '*'))
    })
}

/// Go module version: `vMAJOR.MINOR.PATCH` with optional
/// pre-release/build suffixes (covers pseudo-versions).
fn go_version_plausible(v: &str) -> bool {
    let Some(rest) = v.strip_prefix('v') else {
        return false;
    };
    // Core `N.N.N` before any `-`/`+` suffix.
    let core_end = rest.find(['-', '+']).unwrap_or(rest.len());
    let core = &rest[..core_end];
    let mut parts = core.split('.');
    let core_ok = (0..3).all(|_| {
        parts
            .next()
            .is_some_and(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
    }) && parts.next().is_none();
    core_ok
        && rest
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-+".contains(c))
}

/// `dependency_spec_sanity`: `dependency_version` facts whose `version`
/// cannot be a plausible spec for their ecosystem (X7
/// spec-satisfiability remainder).
fn dependency_spec_sanity(
    store: &FactStore,
    findings: &mut Vec<OracleFinding>,
) -> Result<(), String> {
    for fact in store
        .query_by_type("dependency_version")
        .map_err(|e| e.to_string())?
    {
        let Fact::DependencyVersion {
            name,
            version,
            ecosystem,
            source_file,
            ..
        } = &fact
        else {
            continue;
        };
        if !spec_plausible(ecosystem, version) {
            findings.push(finding(
                Diagnostic::new(
                    DiagnosticKind::AnalysisFinding,
                    Severity::Warning,
                    format!(
                        "dependency spec `{version}` for {ecosystem} package \
                         `{name}` is not a plausible version spec"
                    ),
                    source_file.clone(),
                    0,
                    0,
                    ORACLE_PRODUCER,
                )
                .with_rule_id("oracles.spec-sanity"),
                vec![fact_ref(&fact, "dependency_version")],
            ));
        }
    }
    Ok(())
}

/// Run every consistency oracle over `store`'s facts and return the
/// resulting findings (diagnostic + premise `derived_from` links),
/// sorted for deterministic output. When `fs_root` is `Some`,
/// filesystem-existence checks resolve stored file paths against that
/// directory.
pub fn run_oracles(
    store: &FactStore,
    fs_root: Option<&Path>,
) -> Result<Vec<OracleFinding>, String> {
    let anchored = anchored_files(store)?;
    let ids = collect_build_ids(store)?;
    let mut findings = Vec::new();
    entity_file_anchor(store, &anchored, &mut findings)?;
    call_edge_file_anchor(store, &anchored, &mut findings)?;
    build_edge_endpoint(store, &ids, &mut findings)?;
    dependency_spec_sanity(store, &mut findings)?;
    if let Some(root) = fs_root {
        file_exists(store, root, &mut findings)?;
    }
    findings.sort_by(|a, b| {
        (&a.diagnostic.file, &a.diagnostic.message)
            .cmp(&(&b.diagnostic.file, &b.diagnostic.message))
    });
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::project::{
        BuildEdge, BuildUnit, CanonicalTarget, CanonicalTargetKind, EdgeKind,
    };
    use crate::fact_store::Provenance;
    use std::path::PathBuf;

    fn prov() -> Provenance {
        Provenance::default()
    }

    fn temp_store(tag: &str) -> (std::path::PathBuf, FactStore) {
        let dir = std::env::temp_dir().join(format!("strata-oracles-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        (dir, store)
    }

    fn anchor(file: &str) -> Fact {
        Fact::SemanticEntity {
            entity_id: format!("file:{file}"),
            language: "rust".into(),
            symbol_count: 0,
            import_count: 0,
            call_count: 0,
            provenance: prov(),
        }
    }

    fn symbol(id: &str, file_path: &str) -> Fact {
        Fact::Symbol {
            id: id.into(),
            name: "f".into(),
            kind: "function".into(),
            file_path: file_path.into(),
            provenance: prov(),
        }
    }

    #[test]
    fn clean_store_produces_no_diagnostics() {
        let (_dir, store) = temp_store("clean");
        store.insert(&anchor("src/a.rs")).unwrap();
        store
            .insert(&symbol("function:src/a.rs::f", "src/a.rs"))
            .unwrap();
        assert!(run_oracles(&store, None).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&_dir);
    }

    #[test]
    fn unanchored_symbol_file_is_flagged() {
        let (_dir, store) = temp_store("unanchored");
        store.insert(&anchor("src/a.rs")).unwrap();
        store
            .insert(&symbol("function:src/b.rs::g", "src/b.rs"))
            .unwrap();
        let diags = run_oracles(&store, None).unwrap();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].diagnostic.file, "src/b.rs");
        assert!(diags[0].diagnostic.message.contains("symbol"));
        assert_eq!(diags[0].diagnostic.producer, ORACLE_PRODUCER);
        assert_eq!(
            diags[0].diagnostic.rule_id.as_deref(),
            Some("oracles.entity-file-anchor")
        );
        // The premise link names the offending symbol fact.
        assert_eq!(diags[0].derived_from.len(), 1);
        assert!(diags[0].derived_from[0].starts_with("fact:symbol:"));
        assert!(!diags[0].links_truncated);
        let _ = std::fs::remove_dir_all(&_dir);
    }

    #[test]
    fn call_edge_to_unanchored_file_is_flagged() {
        let (_dir, store) = temp_store("call");
        store.insert(&anchor("src/a.rs")).unwrap();
        store
            .insert(&Fact::CallEdge {
                caller: "function:src/a.rs::f".into(),
                callee_text: "g".into(),
                callee: Some("function:src/ext.rs::g".into()),
                row: 0,
                col: 0,
                provenance: prov(),
            })
            .unwrap();
        let diags = run_oracles(&store, None).unwrap();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].diagnostic.file, "src/ext.rs");
        assert!(diags[0].diagnostic.message.contains("call_edge"));
        assert_eq!(diags[0].derived_from.len(), 1);
        assert!(diags[0].derived_from[0].starts_with("fact:call_edge:"));
        let _ = std::fs::remove_dir_all(&_dir);
    }

    fn build_project_fact() -> Fact {
        Fact::BuildProject {
            id: "make:app".into(),
            kind: "make".into(),
            manifest: "Makefile".into(),
            root: ".".into(),
            name: None,
            version: None,
            members: 0,
            targets: 0,
            edges: 1,
            packages: 0,
            commands: 0,
            variants: 0,
            diagnostics: 0,
            provenance: prov(),
        }
    }

    fn canonical_target(id: &str) -> Fact {
        Fact::CanonicalTarget {
            project: "make:app".into(),
            target: CanonicalTarget {
                id: id.into(),
                name: "all".into(),
                kind: CanonicalTargetKind::Custom,
                sources: vec![],
                outputs: vec![],
                required_features: vec![],
                conditions: None,
                commands: vec![],
            },
            provenance: prov(),
        }
    }

    fn build_edge(from: &str, to: &str) -> Fact {
        Fact::BuildEdge {
            project: "make:app".into(),
            edge: BuildEdge {
                kind: EdgeKind::DependsOn,
                from: from.into(),
                to: to.into(),
                conditions: None,
            },
            provenance: prov(),
        }
    }

    #[test]
    fn dangling_build_endpoint_is_flagged() {
        let (_dir, store) = temp_store("build");
        store.insert(&build_project_fact()).unwrap();
        store
            .insert(&canonical_target("build-target:make:app:custom:all"))
            .unwrap();
        store
            .insert(&build_edge(
                "build-target:make:app:custom:all",
                "build-target:make:app:custom:missing",
            ))
            .unwrap();
        let diags = run_oracles(&store, None).unwrap();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].diagnostic.file, "Makefile");
        assert!(diags[0]
            .diagnostic
            .message
            .contains("build-target:make:app:custom:missing"));
        let _ = std::fs::remove_dir_all(&_dir);
    }

    #[test]
    fn spec_plausibility_per_ecosystem() {
        // cargo
        assert!(spec_plausible("cargo", "1.2.3"));
        assert!(spec_plausible("cargo", "^1.2, >=1.0.0, <2.0.0"));
        assert!(spec_plausible("cargo", "*"));
        assert!(spec_plausible("cargo", "1.0.0-alpha.1+build"));
        assert!(!spec_plausible("cargo", "unknown"));
        assert!(!spec_plausible("cargo", ""));
        // npm
        assert!(spec_plausible("npm", "^1.2.3"));
        assert!(spec_plausible("npm", "latest"));
        assert!(spec_plausible("npm", "1.2.3 - 2.0.0"));
        assert!(spec_plausible("npm", "git+https://example.com/x.git"));
        assert!(!spec_plausible("npm", "???"));
        // python
        assert!(spec_plausible("python", "==1.2.3"));
        assert!(spec_plausible("python", ">=3.9,<3.12"));
        assert!(spec_plausible("python", "==2.0; python_version >= '3.6'"));
        assert!(spec_plausible("python", "pkg @ https://example.com/x.whl"));
        assert!(spec_plausible("python", "*"));
        assert!(!spec_plausible("python", "!!!"));
        // go
        assert!(spec_plausible("go", "v1.2.3"));
        assert!(spec_plausible("go", "v0.0.0-20200101000000-abcdef123456"));
        assert!(spec_plausible("go", "v2.0.0+incompatible"));
        assert!(!spec_plausible("go", "1.2.3"));
        assert!(!spec_plausible("go", "v1.2"));
        // unknown ecosystems pass through
        assert!(spec_plausible("crates-io", "whatever"));
    }

    #[test]
    fn implausible_dependency_spec_is_flagged() {
        let (_dir, store) = temp_store("depspec");
        store
            .insert(&Fact::DependencyVersion {
                name: "serde".into(),
                version: "unknown".into(),
                ecosystem: "cargo".into(),
                source_file: "Cargo.lock".into(),
                provenance: prov(),
            })
            .unwrap();
        store
            .insert(&Fact::DependencyVersion {
                name: "serde".into(),
                version: "1.0.0".into(),
                ecosystem: "cargo".into(),
                source_file: "Cargo.lock".into(),
                provenance: prov(),
            })
            .unwrap();
        let diags = run_oracles(&store, None).unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].diagnostic.message.contains("unknown"));
        assert!(diags[0].derived_from[0].starts_with("fact:dependency_version:"));
        let _ = std::fs::remove_dir_all(&_dir);
    }

    #[test]
    fn missing_file_under_root_is_flagged() {
        let (dir, store) = temp_store("fs");
        std::fs::write(dir.join("exists.rs"), "fn main() {}\n").unwrap();
        for path in ["exists.rs", "gone.rs"] {
            store
                .insert(&Fact::File {
                    path: path.into(),
                    language: "rust".into(),
                    provenance: prov(),
                })
                .unwrap();
        }
        // Without a root, filesystem checks stay off.
        assert!(run_oracles(&store, None).unwrap().is_empty());
        let diags = run_oracles(&store, Some(&dir)).unwrap();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].diagnostic.file, "gone.rs");
        assert!(diags[0].diagnostic.message.contains("--root"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_unit_endpoint_checked() {
        let (_dir, store) = temp_store("unit");
        store
            .insert(&Fact::BuildUnit {
                project: "cargo:app".into(),
                unit: BuildUnit {
                    id: "build-unit:cargo:app:member:crates/x".into(),
                    name: "x".into(),
                    kind: "workspace-member".into(),
                    root: PathBuf::from("crates/x"),
                },
                provenance: prov(),
            })
            .unwrap();
        // An edge to a *known* unit id is fine; to an unknown one flags.
        store
            .insert(&Fact::BuildEdge {
                project: "cargo:app".into(),
                edge: BuildEdge {
                    kind: EdgeKind::DependsOn,
                    from: "build-unit:cargo:app:member:crates/x".into(),
                    to: "build-unit:cargo:app:member:crates/y".into(),
                    conditions: None,
                },
                provenance: prov(),
            })
            .unwrap();
        let diags = run_oracles(&store, None).unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].diagnostic.message.contains("crates/y"));
        let _ = std::fs::remove_dir_all(&_dir);
    }
}
