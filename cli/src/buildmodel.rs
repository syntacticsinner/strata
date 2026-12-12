//! Repository-wide build-manifest discovery and canonical
//! [`BuildProject`] diagnostics persistence (roadmap 2B/B1 + B5).
//!
//! [`discover`] lowers every recognized build manifest found by the
//! repository scanner into a [`BuildProject`] via
//! [`strata_core::build::project::lower_manifest`]; [`store_diagnostics`]
//! persists the lowerings' `diagnostics` as `diagnostic` facts so
//! unsupported/over-approximated constructs are queryable like parse
//! diagnostics.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use strata_core::build::project::{self, BuildProject};
use strata_core::config::ProjectConfig;
use strata_core::fact_store::{Certainty, Fact, FactQuery, FactStore, Provenance, ReachableEntity};
use strata_core::scan::FileEntry;
use strata_core::variant::Variant;

/// Provenance producer tag for build-parser diagnostic facts.
pub const DIAGNOSTICS_PRODUCER: &str = "build-model";

/// Schema name for the canonical build-model payload
/// (`docs/architecture/payload-catalog.md` `strata-build-model/1`).
pub const BUILD_MODEL_SCHEMA: &str = "strata-build-model/1";

/// The `strata-build-model/1` document wrapping a canonical
/// [`BuildProject`].
pub fn payload(project: &BuildProject) -> Value {
    json!({
        "schema": BUILD_MODEL_SCHEMA,
        "project": project,
    })
}

/// Lower every recognized build manifest among `files` into a
/// canonical [`BuildProject`]. Manifests that fail to parse warn and
/// are skipped — the same tolerance `strata build-model` applies to a
/// single manifest.
pub fn discover(files: &[FileEntry]) -> Vec<BuildProject> {
    discover_entries(files)
        .into_iter()
        .map(|(_, p)| p)
        .collect()
}

/// Like [`discover`] but keeps each manifest's path alongside its
/// [`BuildProject`] — fact persistence needs the manifest identity
/// the project model does not record.
pub fn discover_entries(files: &[FileEntry]) -> Vec<(std::path::PathBuf, BuildProject)> {
    let mut out = Vec::new();
    for f in files {
        match project::lower_manifest(&f.absolute_path) {
            Ok(Some(p)) => out.push((f.absolute_path.clone(), p)),
            Ok(None) => {}
            Err(e) => eprintln!("warning: {e}"),
        }
    }
    out
}

/// Stored-fact counts from [`store_projects`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct BuildFactCounts {
    /// `build_project` summary facts stored.
    pub projects: usize,
    /// `build_unit` facts stored (members/subdirectories).
    pub units: usize,
    /// `build_target` facts stored (canonical payloads).
    pub targets: usize,
    /// `build_edge` facts stored.
    pub edges: usize,
    /// `package_dependency` facts stored.
    pub packages: usize,
    /// `build_command` facts stored.
    pub commands: usize,
    /// `variant_source` facts stored.
    pub variant_sources: usize,
    /// `diagnostic` facts stored from the same lowerings.
    pub diagnostics: usize,
}

impl BuildFactCounts {
    /// Total facts stored across all families.
    pub fn total(&self) -> usize {
        self.projects
            + self.units
            + self.targets
            + self.edges
            + self.packages
            + self.commands
            + self.variant_sources
            + self.diagnostics
    }
}

/// Group `entries` by canonical project id, merging aliases via
/// [`BuildProject::merge`] — manifest filename variants that share a
/// kind and directory (`Makefile`/`makefile`/`GNUmakefile`,
/// `build.gradle`/`build.gradle.kts`,
/// `CMakePresets.json`/`CMakeUserPresets.json`) lower to identical
/// `<kind>:<root>` ids and would otherwise duplicate every fact
/// family and collide on canonical target ids (AUDIT-BUILD-006).
/// Returns `(manifests, project)` pairs in first-seen order.
fn merge_alias_entries(
    entries: &[(std::path::PathBuf, BuildProject)],
) -> Vec<(Vec<std::path::PathBuf>, BuildProject)> {
    let mut out: Vec<(Vec<std::path::PathBuf>, BuildProject)> = Vec::new();
    for (m, p) in entries {
        match out.iter_mut().find(|(_, q)| q.id == p.id) {
            Some((ms, q)) => {
                ms.push(m.clone());
                q.merge(p.clone());
            }
            None => out.push((vec![m.clone()], p.clone())),
        }
    }
    out
}

/// Persist the canonical [`BuildProject`] fragments of `entries` as
/// facts (roadmap 2B fact-family persistence): one `build_project`
/// summary fact per manifest plus `build_unit`/`build_target`/
/// `build_edge`/`package_dependency`/`build_command`/`variant_source`
/// facts per lowered element, all under the
/// `build-model` producer. Entries sharing a canonical project id are
/// merged first (see [`merge_alias_entries`]). The scoped delete covers
/// every `build-model` fact family — including `diagnostic` facts,
/// which are stored here too so one replace-on-rerun pass keeps the
/// families consistent (do not call [`store_diagnostics`] separately
/// for the same scope). Returns per-family counts.
pub fn store_projects(
    store: &FactStore,
    root: &Path,
    entries: &[(std::path::PathBuf, BuildProject)],
    variant: &Variant,
    cfg: Option<&ProjectConfig>,
) -> io::Result<BuildFactCounts> {
    let scope = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let scope_str = scope.display().to_string();
    store
        .delete_for_source(DIAGNOSTICS_PRODUCER, &scope_str)
        .map_err(io::Error::other)?;
    let mut counts = BuildFactCounts::default();
    let merged = merge_alias_entries(entries);
    for (manifests, p) in &merged {
        let manifest = &manifests[0];
        // Canonical ids embed the absolute project root
        // (`<kind>:<root>`); relativize them so fact payloads stay
        // portable across checkout locations (AUDIT-BUILD-008).
        let project_id = relativize_embedded(&p.id, &scope_str);
        let mut assumptions = vec![format!("lowered from build project {project_id}")];
        if manifests.len() > 1 {
            assumptions.push(format!(
                "merged {} manifests: {}",
                manifests.len(),
                manifests
                    .iter()
                    .map(|m| relativize(&scope, &m.display().to_string()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if let Some(c) = cfg {
            assumptions.push(c.provenance_assumption());
        }
        let provenance = || Provenance {
            source: scope_str.clone(),
            producer: DIAGNOSTICS_PRODUCER.to_string(),
            configuration: None,
            assumptions: assumptions.clone(),
            certainty: Certainty::Certain,
            ..Default::default()
        };
        store
            .insert_with_variant(
                &Fact::BuildProject {
                    id: project_id.clone(),
                    kind: p.kind.as_str().to_string(),
                    manifest: relativize(&scope, &manifest.display().to_string()),
                    root: relativize(&scope, &p.root.display().to_string()),
                    name: p.name.clone(),
                    version: p.version.clone(),
                    members: p.members.len(),
                    targets: p.targets.len(),
                    edges: p.edges.len(),
                    packages: p.packages.len(),
                    commands: p.commands.len(),
                    variants: p.variants.len(),
                    diagnostics: p.diagnostics.len(),
                    provenance: provenance(),
                },
                variant,
            )
            .map_err(io::Error::other)?;
        counts.projects += 1;
        for u in &p.members {
            store
                .insert_with_variant(
                    &Fact::BuildUnit {
                        project: project_id.clone(),
                        unit: relativize_fact_value(u, &scope_str),
                        provenance: provenance(),
                    },
                    variant,
                )
                .map_err(io::Error::other)?;
            counts.units += 1;
        }
        for t in &p.targets {
            store
                .insert_with_variant(
                    &Fact::CanonicalTarget {
                        project: project_id.clone(),
                        target: relativize_fact_value(t, &scope_str),
                        provenance: provenance(),
                    },
                    variant,
                )
                .map_err(io::Error::other)?;
            counts.targets += 1;
        }
        for e in &p.edges {
            store
                .insert_with_variant(
                    &Fact::BuildEdge {
                        project: project_id.clone(),
                        edge: relativize_fact_value(e, &scope_str),
                        provenance: provenance(),
                    },
                    variant,
                )
                .map_err(io::Error::other)?;
            counts.edges += 1;
        }
        for pkg in &p.packages {
            store
                .insert_with_variant(
                    &Fact::PackageDependency {
                        project: project_id.clone(),
                        package: relativize_fact_value(pkg, &scope_str),
                        provenance: provenance(),
                    },
                    variant,
                )
                .map_err(io::Error::other)?;
            counts.packages += 1;
        }
        for c in &p.commands {
            store
                .insert_with_variant(
                    &Fact::BuildCommand {
                        project: project_id.clone(),
                        command: relativize_fact_value(c, &scope_str),
                        provenance: provenance(),
                    },
                    variant,
                )
                .map_err(io::Error::other)?;
            counts.commands += 1;
        }
        for v in &p.variants {
            store
                .insert_with_variant(
                    &Fact::VariantSourceFact {
                        project: project_id.clone(),
                        source: relativize_fact_value(v, &scope_str),
                        provenance: provenance(),
                    },
                    variant,
                )
                .map_err(io::Error::other)?;
            counts.variant_sources += 1;
        }
    }
    for (_, p) in &merged {
        for d in &p.diagnostics {
            let mut diagnostic = d.clone();
            diagnostic.file = relativize(&scope, &d.file);
            let mut assumptions = vec![format!(
                "lowered from build project {}",
                relativize_embedded(&p.id, &scope_str)
            )];
            if let Some(c) = cfg {
                assumptions.push(c.provenance_assumption());
            }
            let fact = Fact::Diagnostic {
                diagnostic,
                provenance: Provenance {
                    source: scope_str.clone(),
                    producer: DIAGNOSTICS_PRODUCER.to_string(),
                    configuration: None,
                    assumptions,
                    certainty: Certainty::Certain,
                    ..Default::default()
                },
            };
            store
                .insert_with_variant(&fact, variant)
                .map_err(io::Error::other)?;
            counts.diagnostics += 1;
        }
    }
    Ok(counts)
}

/// Persist every [`BuildProject::diagnostics`] entry across `projects`
/// as a `diagnostic` fact (roadmap 2B/B5), replacing prior `build-model`
/// facts for the repository scope. Diagnostic `file` paths are
/// relativized to `root` when they fall inside it. Returns the number
/// of facts stored.
///
/// Prefer [`store_projects`] for full fact-family persistence; this
/// standalone entry point remains for diagnostics-only callers.
pub fn store_diagnostics(
    store: &FactStore,
    root: &Path,
    projects: &[BuildProject],
    variant: &Variant,
    cfg: Option<&ProjectConfig>,
) -> io::Result<usize> {
    let scope = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let scope_str = scope.display().to_string();
    store
        .delete_for_source(DIAGNOSTICS_PRODUCER, &scope_str)
        .map_err(io::Error::other)?;
    let mut stored = 0usize;
    for p in projects {
        for d in &p.diagnostics {
            let mut diagnostic = d.clone();
            diagnostic.file = relativize(&scope, &d.file);
            let mut assumptions = vec![format!(
                "lowered from build project {}",
                relativize_embedded(&p.id, &scope_str)
            )];
            if let Some(c) = cfg {
                assumptions.push(c.provenance_assumption());
            }
            let fact = Fact::Diagnostic {
                diagnostic,
                provenance: Provenance {
                    source: scope_str.clone(),
                    producer: DIAGNOSTICS_PRODUCER.to_string(),
                    configuration: None,
                    assumptions,
                    certainty: Certainty::Certain,
                    ..Default::default()
                },
            };
            store
                .insert_with_variant(&fact, variant)
                .map_err(io::Error::other)?;
            stored += 1;
        }
    }
    Ok(stored)
}

/// `from`/`to` endpoints of a stored `build_edge` payload (a canonical
/// [`BuildEdge`] plus the injected `project` key). `None` for
/// malformed rows.
fn edge_endpoints(data: &str) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(data).ok()?;
    Some((
        v["from"].as_str()?.to_string(),
        v["to"].as_str()?.to_string(),
    ))
}

/// Bounded transitive traversal over persisted `build_edge` facts
/// (roadmap 2E/E5 build-graph projection; `strata reach --build`).
///
/// Edges are followed in their stored `from`→`to` direction across all
/// edge kinds — a kind-agnostic build-graph neighborhood query, not a
/// depends-on-only closure. `forward = true` walks outgoing edges
/// (what the entity points at: dependencies, generated artifacts,
/// consumed inputs); `false` walks incoming edges (what points at it:
/// dependents, generators, providers). Seeds are the entity string
/// verbatim plus canonical `build-target` ids whose `name` matches —
/// users query target names, not `build-target:<project>:...` ids.
/// Results are sorted by `(depth, entity)` like
/// [`FactStore::reachable`]; callers apply offset/limit pagination.
pub fn reachable_build(
    store: &FactStore,
    entity: &str,
    forward: bool,
    max_depth: usize,
) -> io::Result<Vec<ReachableEntity>> {
    let mut seeds: BTreeSet<String> = BTreeSet::from([entity.to_string()]);
    let target_rows = store
        .query_exported(&FactQuery {
            fact_type: Some("build_target".to_string()),
            ..Default::default()
        })
        .map_err(io::Error::other)?;
    for row in &target_rows {
        let Ok(v) = serde_json::from_str::<Value>(&row.data) else {
            continue;
        };
        if v["name"].as_str() == Some(entity) {
            if let Some(id) = v["id"].as_str() {
                seeds.insert(id.to_string());
            }
        }
    }

    let edge_rows = store
        .query_exported(&FactQuery {
            fact_type: Some("build_edge".to_string()),
            ..Default::default()
        })
        .map_err(io::Error::other)?;
    // forward adjacency: from -> [to]; reverse adjacency: to -> [from].
    let mut forward_adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut reverse_adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in &edge_rows {
        let Some((from, to)) = edge_endpoints(&row.data) else {
            continue;
        };
        forward_adj
            .entry(from.clone())
            .or_default()
            .push(to.clone());
        reverse_adj.entry(to).or_default().push(from);
    }
    let adj = if forward { &forward_adj } else { &reverse_adj };

    let mut depth_of: BTreeMap<String, usize> = BTreeMap::new();
    let mut frontier: Vec<String> = seeds.into_iter().collect();
    for s in &frontier {
        depth_of.insert(s.clone(), 0);
    }
    let mut depth = 0usize;
    while depth < max_depth && !frontier.is_empty() {
        depth += 1;
        let mut next = Vec::new();
        for f in &frontier {
            if let Some(targets) = adj.get(f) {
                for t in targets {
                    if !depth_of.contains_key(t) {
                        depth_of.insert(t.clone(), depth);
                        next.push(t.clone());
                    }
                }
            }
        }
        frontier = next;
    }

    let mut out: Vec<ReachableEntity> = depth_of
        .into_iter()
        .filter(|(_, d)| *d > 0)
        .map(|(entity, depth)| ReachableEntity { entity, depth })
        .collect();
    out.sort_by(|a, b| a.depth.cmp(&b.depth).then_with(|| a.entity.cmp(&b.entity)));
    Ok(out)
}

/// Repo-relative `/`-joined form of `file` when it sits under `scope`;
/// the scope itself becomes `.`; otherwise the input verbatim.
fn relativize(scope: &Path, file: &str) -> String {
    let p = Path::new(file);
    if p.is_absolute() {
        if let Ok(rel) = p.strip_prefix(scope) {
            if rel.as_os_str().is_empty() {
                return ".".to_string();
            }
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    file.to_string()
}

/// Bytes that delimit a token inside a serialized string field:
/// whitespace plus punctuation that cannot continue a path or flag.
fn is_token_boundary(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(
            b,
            b',' | b';' | b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'"' | b'\'' | b':' | b'='
        )
}

/// Rewrite occurrences of the absolute `scope` path inside `s` to `.`
/// so `/scope/x` becomes `./x`, `/scope` becomes `.`, and ids like
/// `make:/scope` become `make:.`. An occurrence only counts at a token
/// boundary on the left — start of string, after a delimiter such as
/// `:`/`=`/whitespace, or glued to a flag prefix like `-I`/`-isystem`
/// (compile flags embed absolute paths) — and at a path boundary on
/// the right. Longer paths that merely contain the scope
/// (`/mnt/scope/x`), sibling names (`/scope-other`), and relative
/// paths embedding it (`pre/scope/x`) are left alone (AUDIT-BUILD-008).
fn relativize_embedded(s: &str, scope: &str) -> String {
    if !s.contains(scope) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut copied = 0;
    let mut search = 0;
    while let Some(rel) = s[search..].find(scope) {
        let m = search + rel;
        let after = &s[m + scope.len()..];
        let token_start = s[..m]
            .bytes()
            .rposition(is_token_boundary)
            .map(|i| i + 1)
            .unwrap_or(0);
        let prefix = &s[token_start..m];
        let left_ok = m == token_start
            || (prefix.starts_with('-') && !prefix.chars().any(|c| matches!(c, '/' | '.' | '\\')));
        let right_ok = match after.as_bytes().first() {
            None => true,
            Some(&b) => matches!(b, b'/' | b'\\') || is_token_boundary(b),
        };
        out.push_str(&s[copied..m]);
        out.push_str(if left_ok && right_ok { "." } else { scope });
        copied = m + scope.len();
        search = copied;
    }
    out.push_str(&s[copied..]);
    out
}

/// Apply [`relativize_embedded`] to every string in a JSON value.
fn relativize_json_strings(value: &mut Value, scope: &str) {
    match value {
        Value::String(s) => *s = relativize_embedded(s, scope),
        Value::Array(items) => {
            for item in items {
                relativize_json_strings(item, scope);
            }
        }
        Value::Object(map) => {
            for v in map.values_mut() {
                relativize_json_strings(v, scope);
            }
        }
        _ => {}
    }
}

/// Return a copy of `value` with absolute paths under `scope`
/// rewritten to scope-relative form throughout its serialized fields
/// (ids, roots, sources/outputs, argv, expressions, ...). Falls back
/// to the original value if the round-trip fails.
fn relativize_fact_value<T>(value: &T, scope: &str) -> T
where
    T: Serialize + DeserializeOwned + Clone,
{
    let mut v = serde_json::to_value(value).unwrap_or(Value::Null);
    relativize_json_strings(&mut v, scope);
    serde_json::from_value(v).unwrap_or_else(|_| value.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use strata_core::build::parse_makefile;
    use strata_core::build::project::lower_makefile;

    #[test]
    fn discover_lowers_manifests_and_skips_others() {
        let dir = std::env::temp_dir().join(format!("strata-buildmodel-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Makefile"), "all:\n\t@echo hi\n").unwrap();
        fs::write(dir.join("notes.txt"), "not a manifest\n").unwrap();
        let files = vec![
            FileEntry {
                language: strata_core::scan::Language::Unknown,
                path: "Makefile".to_string(),
                absolute_path: dir.join("Makefile"),
                size_bytes: 0,
                generated: false,
            },
            FileEntry {
                language: strata_core::scan::Language::Unknown,
                path: "notes.txt".to_string(),
                absolute_path: dir.join("notes.txt"),
                size_bytes: 0,
                generated: false,
            },
        ];
        let projects = discover(&files);
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].kind, project::BuildProjectKind::Make);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn payload_is_versioned_build_model_document() {
        // 2G/G2: `strata build-model --json` emits the
        // `strata-build-model/1` payload (project nested verbatim).
        let dir = std::env::temp_dir().join(format!("strata-buildpay-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mk = dir.join("Makefile");
        fs::write(&mk, "all:\n\t@echo hi\n").unwrap();
        let model = parse_makefile(&mk).unwrap();
        let proj = lower_makefile(&model);
        let doc = payload(&proj);
        assert_eq!(doc["schema"], BUILD_MODEL_SCHEMA);
        assert_eq!(doc["project"]["kind"], "make");
        assert!(doc["project"]["targets"].is_array());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn store_projects_persists_canonical_facts_and_replaces_on_rerun() {
        use strata_core::build::project::{CanonicalPackage, EdgeKind, PackageKind, PackageSource};
        let dir = std::env::temp_dir().join(format!("strata-buildfacts-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mk = dir.join("Makefile");
        fs::write(&mk, "all:\n\t@echo hi\n").unwrap();
        let model = parse_makefile(&mk).unwrap();
        let mut proj = lower_makefile(&model);
        proj.packages.push(CanonicalPackage {
            name: "serde".to_string(),
            package: None,
            kind: PackageKind::Normal,
            spec: "^1.0".to_string(),
            spec_kind: "semver".to_string(),
            source: PackageSource::Registry,
            resolved_version: None,
            purl: Some("pkg:cargo/serde".to_string()),
        });
        proj.edges.push(strata_core::build::project::BuildEdge {
            kind: EdgeKind::DependsOn,
            from: proj.targets[0].id.clone(),
            to: "build-target:x:phony:all".to_string(),
            conditions: None,
        });
        let entries = vec![(mk.clone(), proj)];
        let store = FactStore::open(Path::new(":memory:")).unwrap();
        let variant = Variant::agnostic();
        for _ in 0..2 {
            let counts = store_projects(&store, &dir, &entries, &variant, None).unwrap();
            assert_eq!(counts.projects, 1);
            assert!(counts.targets > 0);
            assert_eq!(counts.edges, proj_edge_count(&entries));
            assert_eq!(counts.packages, 1);
        }
        assert_eq!(store.query_by_type("build_project").unwrap().len(), 1);
        let targets = store.query_by_type("build_target").unwrap();
        assert!(targets
            .iter()
            .all(|f| matches!(f, Fact::CanonicalTarget { .. })));
        assert_eq!(store.query_by_type("build_edge").unwrap().len(), 1);
        let pkgs = store.query_by_type("package_dependency").unwrap();
        assert_eq!(pkgs.len(), 1);
        assert!(matches!(pkgs[0], Fact::PackageDependency { .. }));
        // Name index covers canonical targets and packages.
        let by_name = store
            .query_exported(&strata_core::fact_store::FactQuery {
                fact_type: Some("build_target".to_string()),
                name: Some("all".to_string()),
                ..Default::default()
            })
            .unwrap();
        assert!(!by_name.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    fn proj_edge_count(entries: &[(std::path::PathBuf, BuildProject)]) -> usize {
        entries.iter().map(|(_, p)| p.edges.len()).sum()
    }

    #[test]
    fn store_projects_merges_manifest_aliases() {
        // AUDIT-BUILD-006: `Makefile` + `makefile` in one directory
        // lower to the same `<kind>:<root>` project id; store_projects
        // merges them so fact families don't duplicate.
        let dir = std::env::temp_dir().join(format!("strata-buildalias-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mk1 = dir.join("Makefile");
        let mk2 = dir.join("makefile");
        fs::write(&mk1, "all:\n\t@echo hi\n").unwrap();
        fs::write(&mk2, "all:\n\t@echo hi\nother:\n\t@echo yo\n").unwrap();
        let files = ["Makefile", "makefile"].map(|n| FileEntry {
            language: strata_core::scan::Language::Unknown,
            path: n.to_string(),
            absolute_path: dir.join(n),
            size_bytes: 0,
            generated: false,
        });
        let entries = discover_entries(&files);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].1.id, entries[1].1.id);
        let store = FactStore::open(Path::new(":memory:")).unwrap();
        let counts = store_projects(&store, &dir, &entries, &Variant::agnostic(), None).unwrap();
        assert_eq!(counts.projects, 1);
        assert_eq!(store.query_by_type("build_project").unwrap().len(), 1);
        // Merged targets include entries from both manifests.
        let targets = store.query_by_type("build_target").unwrap();
        assert!(targets
            .iter()
            .any(|f| matches!(f, Fact::CanonicalTarget { target, .. } if target.name == "other")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn store_diagnostics_replaces_on_rerun() {
        let dir = std::env::temp_dir().join(format!("strata-builddiag-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mk = dir.join("Makefile");
        fs::write(&mk, "all:\n\t@echo hi\n").unwrap();
        let model = parse_makefile(&mk).unwrap();
        let mut proj = lower_makefile(&model);
        proj.push_diagnostic("test unsupported construct", &mk);
        let store = FactStore::open(Path::new(":memory:")).unwrap();
        let variant = Variant::agnostic();
        for _ in 0..2 {
            let n = store_diagnostics(&store, &dir, &[proj.clone()], &variant, None).unwrap();
            assert_eq!(n, 1);
        }
        let facts = store.query_by_type("diagnostic").unwrap();
        assert_eq!(facts.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn store_projects_relativizes_nested_paths() {
        // AUDIT-BUILD-008: paths embedded in canonical payloads
        // (unit roots, target sources, command argv/working_dir, ids)
        // are rewritten relative to the analysis scope so fact stores
        // stay portable across checkout locations.
        use strata_core::build::project::{
            BuildCommand, BuildUnit, CanonicalTarget, CanonicalTargetKind,
        };
        let dir = std::env::temp_dir().join(format!("strata-buildrel-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let scope = dir.canonicalize().unwrap();
        let scope_str = scope.display().to_string();
        let mut proj = BuildProject::new(
            project::BuildProjectKind::Make,
            format!("make:{scope_str}"),
            scope.clone(),
            None,
            None,
        );
        proj.members.push(BuildUnit {
            id: format!("build-unit:make:{scope_str}:sub"),
            name: "sub".to_string(),
            kind: "subdir".to_string(),
            root: scope.join("sub"),
        });
        proj.targets.push(CanonicalTarget {
            id: format!("build-target:make:{scope_str}:phony:all"),
            name: "all".to_string(),
            kind: CanonicalTargetKind::Phony,
            sources: vec![scope.join("src/x.c").display().to_string()],
            outputs: vec![],
            required_features: vec![],
            conditions: None,
            commands: vec![],
        });
        proj.commands.push(BuildCommand {
            id: format!("build-command:make:{scope_str}:0"),
            tool: "cc".to_string(),
            argv: vec![
                "cc".to_string(),
                format!("-I{}", scope.join("include").display()),
                scope.join("src/x.c").display().to_string(),
            ],
            working_dir: Some(scope_str.clone()),
            produces: vec![],
            consumes: vec![],
            conditions: None,
        });
        let store = FactStore::open(Path::new(":memory:")).unwrap();
        store_projects(
            &store,
            &dir,
            &[(dir.join("Makefile"), proj)],
            &Variant::agnostic(),
            None,
        )
        .unwrap();

        for f in store.query_by_type("build_unit").unwrap() {
            let Fact::BuildUnit { project, unit, .. } = f else {
                panic!("expected build_unit fact");
            };
            assert_eq!(project, "make:.");
            assert_eq!(unit.root, Path::new("./sub"));
            assert_eq!(unit.id, "build-unit:make:.:sub");
            assert!(!unit.id.contains(&scope_str));
        }
        for f in store.query_by_type("build_target").unwrap() {
            let Fact::CanonicalTarget {
                project, target, ..
            } = f
            else {
                panic!("expected canonical target fact");
            };
            assert_eq!(project, "make:.");
            assert_eq!(target.sources, vec!["./src/x.c".to_string()]);
            assert!(!target.id.contains(&scope_str));
        }
        for f in store.query_by_type("build_command").unwrap() {
            let Fact::BuildCommand {
                project, command, ..
            } = f
            else {
                panic!("expected build_command fact");
            };
            assert_eq!(project, "make:.");
            assert_eq!(command.working_dir.as_deref(), Some("."));
            assert_eq!(command.argv[1], "-I./include");
            assert_eq!(command.argv[2], "./src/x.c");
            assert!(!command.id.contains(&scope_str));
        }
        // Sibling paths that merely share the scope prefix stay put.
        assert_eq!(
            relativize_embedded("/scope-other/x", "/scope"),
            "/scope-other/x"
        );
        assert_eq!(relativize_embedded("/scope/x", "/scope"), "./x");
        assert_eq!(relativize_embedded("/scope", "/scope"), ".");
        assert_eq!(relativize_embedded("make:/scope:t", "/scope"), "make:.:t");
        // The scope embedded mid-path is a different directory — the
        // left boundary must reject it, and a scope occurrence that
        // directly abuts a previous match is not at a `:` boundary.
        assert_eq!(
            relativize_embedded("/mnt/scope/x", "/scope"),
            "/mnt/scope/x"
        );
        assert_eq!(relativize_embedded("/scope/scope", "/scope"), "./scope");
        assert_eq!(relativize_embedded("pre/scope/x", "/scope"), "pre/scope/x");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reachable_build_walks_persisted_edges_both_directions() {
        // Roadmap 2E/E5 build-graph projection: `strata reach --build`
        // traverses persisted `build_edge` facts; target names seed the
        // walk (canonical ids are matched through `build_target` facts).
        let dir = std::env::temp_dir().join(format!("strata-buildreach-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mk = dir.join("Makefile");
        fs::write(&mk, "a: b\n\t@echo a\nb: c\n\t@echo b\nc:\n\t@echo c\n").unwrap();
        let model = parse_makefile(&mk).unwrap();
        let proj = lower_makefile(&model);
        let entries = vec![(mk.clone(), proj)];
        let store = FactStore::open(Path::new(":memory:")).unwrap();
        store_projects(&store, &dir, &entries, &Variant::agnostic(), None).unwrap();

        // Forward (dependencies): a -> b -> c.
        let fwd = reachable_build(&store, "a", true, 8).unwrap();
        assert!(fwd.iter().any(|h| h.entity.ends_with(":b") && h.depth == 1));
        assert!(fwd.iter().any(|h| h.entity.ends_with(":c") && h.depth == 2));
        // Depth bound truncates the chain.
        let shallow = reachable_build(&store, "a", true, 1).unwrap();
        assert!(shallow.iter().all(|h| h.depth <= 1));
        assert!(shallow.iter().any(|h| h.entity.ends_with(":b")));
        assert!(!shallow.iter().any(|h| h.entity.ends_with(":c")));
        // Reverse (dependents): c -> b -> a.
        let rev = reachable_build(&store, "c", false, 8).unwrap();
        assert!(rev.iter().any(|h| h.entity.ends_with(":b") && h.depth == 1));
        assert!(rev.iter().any(|h| h.entity.ends_with(":a") && h.depth == 2));
        // Unknown entity seeds still return an empty (not error) walk.
        assert!(reachable_build(&store, "no-such-target", true, 8)
            .unwrap()
            .is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
