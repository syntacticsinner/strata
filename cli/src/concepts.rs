//! `strata concepts`: build entity profiles from a repository and classify
//! them against the built-in concept definitions.
//!
//! This is the composition layer for roadmap item 1.8: it combines the
//! repository scanner, language frontends, the Makefile build model,
//! and the canonical [`BuildProject`] layer (every recognized build
//! manifest lowered via `core::build::project`) into
//! [`EntityProfile`]s for `strata_core::concepts`.
//!
//! Known limitations (recorded as provenance assumptions):
//! - Build-stage evidence comes from Makefile recipe/prerequisite text
//!   plus canonical `BuildProject` target mentions (sources, outputs,
//!   and referenced command consumes/produces) across all lowered
//!   manifest kinds; files compiled indirectly with no manifest
//!   mention still get no stage evidence, and Maven/Gradle manifests
//!   have no canonical lowering yet.
//! - Python module docstrings are extracted with a small heuristic; other
//!   docstring forms are not yet modeled.
//! - File, function, module, and type-container entities are produced;
//!   finer-grained kinds (consts, aliases, etc.) are not yet classified.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rayon::prelude::*;

use strata_core::build::project::{self, BuildProject};
use strata_core::build::{compile_commands, BuildModel};
use strata_core::concept_file;
use strata_core::concept_suite::{self, SuiteReport};
use strata_core::concepts::{
    self, Classification, ConceptDefinition, EntityKind, EntityLocation, EntityProfile, EntityRef,
    EvidenceItem, QueryFilter, SourceRange, Verdict,
};
use strata_core::config::ProjectConfig;
use strata_core::entity::EntityKey;
use strata_core::fact_store::{Fact, FactStore};
use strata_core::scan::{self, Language, Repository};
use strata_core::semantic_model::{SemanticFile, Symbol, SymbolKind};
use strata_core::variant::Variant;
use strata_frontends::c::CFile;
use strata_frontends::callgraph::CallGraph;
use strata_frontends::cpp::CppFile;
use strata_frontends::go::GoFile;
use strata_frontends::java::JavaFile;
use strata_frontends::js::JsFile;
use strata_frontends::{python::PythonFile, rust::RustFile, ts::TsFile};

/// repo-relative path -> canonical `(project index, target id)`
/// mentions, for stage evidence.
type CanonicalMentions = BTreeMap<String, BTreeSet<(usize, String)>>;
/// target id -> names of transitively reachable targets.
type TargetClosures = BTreeMap<String, BTreeSet<String>>;

/// Parsed inputs shared by profile construction.
pub struct ProjectContext {
    pub repo: Repository,
    /// Build model, if a parseable Makefile was found.
    pub build: Option<BuildModel>,
    /// Canonical [`BuildProject`]s lowered from every recognized build
    /// manifest in the repo (Makefile, Cargo.toml, CMakeLists.txt,
    /// meson.build, package.json, compile_commands.json,
    /// CMakePresets.json — 2B). The root Makefile appears here too;
    /// `build` remains the authoritative native model for generated-
    /// artifact detection and recipe-text stage evidence.
    pub canonical: Vec<BuildProject>,
    /// The discovered `strata.toml`, if any; its exclusions were applied
    /// to `repo`.
    pub config: Option<ProjectConfig>,
    /// target -> transitive dependencies (excluding itself)
    depends_on: BTreeMap<String, BTreeSet<String>>,
    /// target -> transitive dependents (excluding itself)
    required_by: BTreeMap<String, BTreeSet<String>>,
    /// repo-relative path -> canonical `(project index, target id)`
    /// mentions, for stage evidence.
    canonical_mentions: CanonicalMentions,
    /// Per canonical project: target id -> names of targets it
    /// transitively `depends_on` (excluding itself).
    canonical_deps: Vec<TargetClosures>,
    /// Per canonical project: target id -> names of targets that
    /// transitively depend on it (excluding itself).
    canonical_dependents: Vec<TargetClosures>,
    /// `(target name, expanded search text)` per Makefile target,
    /// computed once at load — [`stage_evidence`] substring-matches
    /// each file against these instead of re-expanding every target's
    /// prerequisites/recipes per file (roadmap 4.1).
    makefile_target_text: Vec<(String, String)>,
    /// Optional content-addressed artifact cache (roadmap 4.1):
    /// semantic models, per-file entity variants, and project call
    /// graphs are reused across runs when set. `None` preserves the
    /// always-fresh-parse behavior.
    cache: Option<strata_core::cache::ContentCache>,
}

impl ProjectContext {
    /// Attach a content cache so profile/variant/evidence passes reuse
    /// previously computed per-file and per-project artifacts.
    pub fn set_cache(&mut self, cache: strata_core::cache::ContentCache) {
        self.cache = Some(cache);
    }
}

/// Build the project context: scan the repo and parse the Makefile if present.
pub fn load_context(root: &Path) -> io::Result<ProjectContext> {
    let config = match ProjectConfig::discover(root) {
        Ok(c) => {
            if let Some(c) = &c {
                for w in &c.warnings {
                    eprintln!("warning: {}: {w}", c.path.display());
                }
            }
            c
        }
        Err(e) => {
            eprintln!("warning: ignoring unreadable project config: {e}");
            None
        }
    };
    let scan_opts = config
        .as_ref()
        .map(|c| c.scan_options())
        .unwrap_or_default();
    let repo = scan::scan_repository_opts(root, &scan_opts)?;
    let makefile = root.join("Makefile");
    let build = if makefile.is_file() {
        match strata_core::build::parse_makefile(&makefile) {
            Ok(model) => Some(model),
            Err(e) => {
                eprintln!("warning: could not parse {}: {e}", makefile.display());
                None
            }
        }
    } else {
        None
    };

    let (depends_on, required_by) = match &build {
        Some(model) => {
            let graph = model.dependency_graph(&BTreeMap::new());
            let mut depends_on = BTreeMap::new();
            let mut required_by: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            for target in model.targets.keys() {
                let mut deps: BTreeSet<String> = graph
                    .reachable_from(target)
                    .into_iter()
                    .filter(|n| n != target)
                    .collect();
                deps.remove(target);
                for dep in &deps {
                    required_by
                        .entry(dep.clone())
                        .or_default()
                        .insert(target.clone());
                }
                depends_on.insert(target.clone(), deps);
            }
            (depends_on, required_by)
        }
        None => (BTreeMap::new(), BTreeMap::new()),
    };

    let canonical = crate::buildmodel::discover(&repo.files);
    let (canonical_mentions, canonical_deps, canonical_dependents) =
        canonical_indexes(&canonical, &repo.root);
    let makefile_target_text = build
        .as_ref()
        .map(|model| {
            model
                .targets
                .values()
                .map(|target| {
                    let mut text = model
                        .expanded_prerequisites(&target.name, &BTreeMap::new())
                        .join(" ");
                    for line in &target.recipe {
                        text.push(' ');
                        text.push_str(&model.expand(line));
                    }
                    (target.name.clone(), text)
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(ProjectContext {
        repo,
        build,
        canonical,
        config,
        depends_on,
        required_by,
        canonical_mentions,
        canonical_deps,
        canonical_dependents,
        makefile_target_text,
        cache: None,
    })
}

/// Lexically normalize `.`/`..`/duplicate separators in `path`
/// without touching the filesystem.
fn normalize_lexical(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Repo-relative `/`-joined form of the path string `s` resolved
/// against `base` (a manifest directory), or `None` when the result
/// escapes `scope` (the repository root) or is not a plain path.
fn canonical_rel_path(scope: &Path, base: &Path, s: &str) -> Option<String> {
    let p = Path::new(s);
    let joined = if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p)
    };
    let normalized = normalize_lexical(&joined);
    normalized
        .strip_prefix(scope)
        .ok()
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
}

/// Build the canonical-evidence indexes for [`stage_evidence`]:
///
/// - `mentions`: repo-relative path -> `(project index, target id)` for
///   every path a canonical target claims — its name (Makefile-style
///   path targets), `sources`, `outputs`, and the `consumes`/`produces`
///   of its [`project::BuildCommand`]s.
/// - `deps`/`dependents`: per project, target id -> names of targets
///   reachable over `depends_on` edges in each direction.
fn canonical_indexes(
    projects: &[BuildProject],
    scope: &Path,
) -> (CanonicalMentions, Vec<TargetClosures>, Vec<TargetClosures>) {
    let mut mentions: CanonicalMentions = BTreeMap::new();
    let mut deps = Vec::with_capacity(projects.len());
    let mut dependents = Vec::with_capacity(projects.len());
    for (pidx, proj) in projects.iter().enumerate() {
        let commands: BTreeMap<&str, &project::BuildCommand> =
            proj.commands.iter().map(|c| (c.id.as_str(), c)).collect();
        for target in &proj.targets {
            let mut candidates: Vec<String> = Vec::new();
            candidates.push(target.name.clone());
            candidates.extend(target.sources.iter().cloned());
            candidates.extend(target.outputs.iter().cloned());
            for cmd_id in &target.commands {
                if let Some(cmd) = commands.get(cmd_id.as_str()) {
                    candidates.extend(cmd.consumes.iter().cloned());
                    candidates.extend(cmd.produces.iter().cloned());
                }
            }
            for c in candidates {
                // The target name doubles as a path for Makefile-style
                // targets (`app/src/gen.rs`); non-path names simply
                // never match a repo file.
                if let Some(rel) = canonical_rel_path(scope, &proj.root, &c) {
                    mentions
                        .entry(rel)
                        .or_default()
                        .insert((pidx, target.id.clone()));
                }
            }
        }
        let (d, r) = canonical_closures(proj);
        deps.push(d);
        dependents.push(r);
    }
    (mentions, deps, dependents)
}

/// Per-project `depends_on` closures over [`project::BuildEdge`]s,
/// returned as (forward deps, reverse dependents) maps from target id
/// to the *names* of reachable targets (self excluded).
fn canonical_closures(proj: &BuildProject) -> (TargetClosures, TargetClosures) {
    use project::EdgeKind;
    let names: BTreeMap<&str, &str> = proj
        .targets
        .iter()
        .map(|t| (t.id.as_str(), t.name.as_str()))
        .collect();
    let mut fwd: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut rev: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for e in &proj.edges {
        if e.kind != EdgeKind::DependsOn {
            continue;
        }
        // Only target→target edges participate; `to` may also be a
        // package or path id.
        if names.contains_key(e.from.as_str()) && names.contains_key(e.to.as_str()) {
            fwd.entry(e.from.as_str()).or_default().push(e.to.as_str());
            rev.entry(e.to.as_str()).or_default().push(e.from.as_str());
        }
    }
    let close = |adj: &BTreeMap<&str, Vec<&str>>, start: &str| -> BTreeSet<String> {
        let mut seen = BTreeSet::new();
        let mut stack = vec![start];
        while let Some(id) = stack.pop() {
            for next in adj.get(id).into_iter().flatten() {
                if seen.insert(*next) {
                    stack.push(next);
                }
            }
        }
        seen.remove(start);
        seen.into_iter()
            .filter_map(|id| names.get(id).map(|n| n.to_string()))
            .collect()
    };
    let mut deps = BTreeMap::new();
    let mut dependents = BTreeMap::new();
    for t in &proj.targets {
        deps.insert(t.id.clone(), close(&fwd, &t.id));
        dependents.insert(t.id.clone(), close(&rev, &t.id));
    }
    (deps, dependents)
}

/// Call-graph evidence for one function entity: resolved callees and
/// callers, as entity names (`name` or `Type::method`).
#[derive(Default)]
struct CallEvidence {
    calls: BTreeSet<String>,
    called_by: BTreeSet<String>,
}

/// Data-flow finding evidence loaded from persisted analysis facts
/// (planning 2F/F2 data-flow evidence predicates). Two views of the
/// same counts: per `(repo-relative file, function leaf name)` for
/// function entities, and per repo-relative file aggregated over all
/// its functions (including entity-less deferred contexts) for file
/// entities. Keys of the inner maps are fact-family names
/// (`dead_store`, `unused_variable`, `unreachable_block`,
/// `dead_branch`, `tainted_use`, `null_use`, `none_use`, `err_use`,
/// `uninitialized_use`).
#[derive(Default)]
pub struct DataflowEvidence {
    /// `(repo-relative file, function leaf name)` -> family -> count.
    pub functions: BTreeMap<(String, String), BTreeMap<String, usize>>,
    /// Repo-relative file -> family -> count (all functions summed).
    pub files: BTreeMap<String, BTreeMap<String, usize>>,
}

/// Fact families counted as data-flow *findings* for concept evidence —
/// keep in sync with `core::findings::FINDING_FACT_TYPES` (all current
/// finding families are data-flow analyses). Informational analyses
/// (`reaching_definition`, `liveness`, `available_*`,
/// `constant_propagation`, `interval_bound`, `trip_count`,
/// `error_path`, `use_def_chain`, `function_summary`,
/// `function_effects`) are not findings and are not counted.
const DATAFLOW_FINDING_FAMILIES: &[&str] = &[
    "dead_store",
    "unused_variable",
    "unreachable_block",
    "dead_branch",
    "tainted_use",
    "null_use",
    "none_use",
    "err_use",
    "uninitialized_use",
];

/// Repo-relative path for a fact's provenance `source`, or `None` when
/// the source is outside the repository root. Data-flow facts record
/// the analyzed file path as passed to `strata dataflow` — absolute
/// under `strata analyze`, invocation-relative otherwise — so relative
/// sources are resolved against the repo root (the common case: runs
/// from the repository root). Sources recorded from other working
/// directories may fail to resolve and are skipped.
fn fact_source_rel(repo_root: &Path, source: &str) -> Option<String> {
    let p = Path::new(source);
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        repo_root.join(p)
    };
    let canon = abs.canonicalize().ok()?;
    let rel = canon.strip_prefix(repo_root).ok()?;
    Some(path_to_string(rel))
}

/// Load persisted data-flow finding facts into [`DataflowEvidence`]
/// for concept classification (2F/F2). Facts are read through
/// [`FactStore::query_by_type_for_configuration`] so only rows whose
/// variant constraints the invocation `variant` satisfies contribute
/// (agnostic rows match every configuration). Function matching uses
/// the leaf name of the fact's `function` field, mirroring call-edge
/// evidence; same-named functions in one file merge their counts.
pub fn load_dataflow_evidence(
    store: &FactStore,
    repo_root: &Path,
    variant: &Variant,
) -> io::Result<DataflowEvidence> {
    let mut out = DataflowEvidence::default();
    let Ok(root) = repo_root.canonicalize() else {
        return Ok(out);
    };
    // Index-column projection: this loader only needs `source`,
    // `function`, and the stored variant — `data` payloads are never
    // deserialized (roadmap 4.1 read-path pushdown). Variant
    // satisfaction stays in Rust exactly as
    // `query_by_type_for_configuration` performed it.
    let rows = store
        .query_index_rows_for_types(DATAFLOW_FINDING_FAMILIES)
        .map_err(io::Error::other)?;
    for row in rows {
        // Only the finding families below contribute counts — the
        // fetched set is exactly `DATAFLOW_FINDING_FAMILIES`, so this
        // guard is a defensive recheck, not a filter.
        debug_assert!(DATAFLOW_FINDING_FAMILIES.contains(&row.fact_type.as_str()));
        let fact_variant = match row.variant.as_deref() {
            Some(s) => Variant::from_canonical_string(s).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid stored variant: {s}"),
                )
            })?,
            None => Variant::agnostic(),
        };
        if !fact_variant.allows(variant) {
            continue;
        }
        let Some(function) = row.function else {
            continue;
        };
        let Some(rel) = fact_source_rel(&root, &row.source) else {
            continue;
        };
        *out.files
            .entry(rel.clone())
            .or_default()
            .entry(row.fact_type.clone())
            .or_default() += 1;
        let leaf = function
            .rsplit("::")
            .next()
            .unwrap_or(&function)
            .to_string();
        *out.functions
            .entry((rel, leaf))
            .or_default()
            .entry(row.fact_type)
            .or_default() += 1;
    }
    Ok(out)
}

/// Repo-relative path for a canonicalized file, or `None` when outside
/// the repository root.
fn repo_rel_path(repo_root: &Path, file: &Path) -> Option<String> {
    file.canonicalize()
        .ok()
        .and_then(|c| c.strip_prefix(repo_root).ok().map(|p| p.to_path_buf()))
        .map(|p| path_to_string(&p))
}

/// Function-name portion of a call-graph entity (`Type::method` ->
/// `method`), matching how profile entities are keyed.
fn entity_fn_name(entity: &str) -> String {
    entity.rsplit("::").next().unwrap_or(entity).to_string()
}

/// Reduce per-directory call-graph seeds to the topmost directories.
/// The recursive project loaders (Python/Java/JS/TS) scan a seed
/// directory's whole subtree, so a seed nested inside another seed's
/// directory re-parses files the ancestor project already covers —
/// on deep trees (e.g. `src/vs` in vscode, ~1.3k seeded dirs) the
/// overlapping projects dominated `corpus run` concepts time
/// (roadmap 4.2). File coverage is preserved: every dropped seed's
/// files still sit inside a surviving ancestor seed's subtree.
/// Non-recursive loaders (C/C++ link clusters, Go import closure)
/// must not use this — their projects do not cover nested dirs.
fn top_level_seed_files(entries: &BTreeMap<PathBuf, PathBuf>) -> Vec<PathBuf> {
    let mut dirs: Vec<&PathBuf> = entries.keys().collect();
    dirs.sort_by_key(|d| d.components().count());
    let mut kept: Vec<PathBuf> = Vec::new();
    'dirs: for dir in dirs {
        for ancestor in &kept {
            if dir.starts_with(ancestor) {
                continue 'dirs;
            }
        }
        kept.push(dir.clone());
    }
    kept.into_iter()
        .filter_map(|dir| entries.get(&dir).cloned())
        .collect()
}

/// Load concepts-style project call graphs for `seeds` in parallel,
/// preserving seed order. Callers merge the results serially in seed
/// order so evidence maps stay deterministic (roadmap 4.1 rayon
/// contract); per-directory project loads dominated `corpus run` on
/// large C/C++/JS trees when they ran one seed at a time.
fn load_concept_call_graphs(
    cache: Option<&strata_core::cache::ContentCache>,
    seeds: &[PathBuf],
) -> Vec<io::Result<crate::calls::ConceptCallGraph>> {
    seeds
        .par_iter()
        .map(|seed| crate::calls::cached_concept_call_graph(cache, seed))
        .collect()
}

/// Build call-graph evidence for every Rust crate root in the repo
/// (`lib.rs`/`main.rs` files), keyed by `(repo-relative path, function
/// name)`. Files not reachable from a crate root get no evidence.
fn rust_call_evidence(ctx: &ProjectContext) -> BTreeMap<(String, String), CallEvidence> {
    let mut out: BTreeMap<(String, String), CallEvidence> = BTreeMap::new();
    let Ok(repo_root) = ctx.repo.root.canonicalize() else {
        return out;
    };
    let rel_of = |file: &Path| repo_rel_path(&repo_root, file);
    let fn_name = |entity: &str| entity_fn_name(entity);

    let seeds: Vec<PathBuf> = ctx
        .repo
        .files
        .iter()
        .filter(|file| file.language == Language::Rust)
        .filter(|file| {
            file.absolute_path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == "lib.rs" || n == "main.rs")
        })
        .map(|file| file.absolute_path.clone())
        .collect();
    for cached in load_concept_call_graphs(ctx.cache.as_ref(), &seeds) {
        let Ok(cached) = cached else { continue };
        collect_call_evidence(&cached.graph, &rel_of, &fn_name, &mut out);
    }
    out
}

/// Build call-graph evidence for Python files. Each top-level
/// directory containing `.py` files seeds one `PythonProject` (its
/// files' `sys.path[0]` approximation), so sibling modules and
/// packages resolve; directories nested inside a seeded directory
/// are covered by the ancestor project (see
/// [`top_level_seed_files`]).
fn python_call_evidence(ctx: &ProjectContext) -> BTreeMap<(String, String), CallEvidence> {
    let mut out: BTreeMap<(String, String), CallEvidence> = BTreeMap::new();
    let Ok(repo_root) = ctx.repo.root.canonicalize() else {
        return out;
    };
    let rel_of = |file: &Path| repo_rel_path(&repo_root, file);
    let fn_name = |entity: &str| entity_fn_name(entity);

    // dir -> first member file in scan order (the previous per-dir
    // `.find` over `ctx.repo.files` picked the same entry).
    let mut entries: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    for file in &ctx.repo.files {
        if file.language == Language::Python {
            if let Some(parent) = file.absolute_path.parent() {
                entries
                    .entry(parent.to_path_buf())
                    .or_insert_with(|| file.absolute_path.clone());
            }
        }
    }
    let seeds = top_level_seed_files(&entries);
    for cached in load_concept_call_graphs(ctx.cache.as_ref(), &seeds) {
        let Ok(cached) = cached else { continue };
        collect_call_evidence(&cached.graph, &rel_of, &fn_name, &mut out);
    }
    out
}

/// Build call-graph evidence for Go files. Each directory containing
/// `.go` files seeds one `GoProject` from a member file; the project
/// loader follows module imports, so overlapping seeds merge into the
/// same evidence sets.
fn go_call_evidence(ctx: &ProjectContext) -> BTreeMap<(String, String), CallEvidence> {
    let mut out: BTreeMap<(String, String), CallEvidence> = BTreeMap::new();
    let Ok(repo_root) = ctx.repo.root.canonicalize() else {
        return out;
    };
    let rel_of = |file: &Path| repo_rel_path(&repo_root, file);
    let fn_name = |entity: &str| entity_fn_name(entity);

    let mut entries: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    for file in &ctx.repo.files {
        if file.language == Language::Go {
            if let Some(parent) = file.absolute_path.parent() {
                entries
                    .entry(parent.to_path_buf())
                    .or_insert_with(|| file.absolute_path.clone());
            }
        }
    }
    let seeds: Vec<PathBuf> = entries.into_values().collect();
    for cached in load_concept_call_graphs(ctx.cache.as_ref(), &seeds) {
        let Ok(cached) = cached else { continue };
        collect_call_evidence(&cached.graph, &rel_of, &fn_name, &mut out);
    }
    out
}

/// Build call-graph evidence for C files. Each directory containing C
/// sources seeds one `CProject` from a `.c` member (falling back to a
/// `.h` when the directory has none); the project loader pulls in the
/// sibling `.c` link cluster and the quoted-include closure, so
/// overlapping seeds merge into the same evidence sets.
fn c_call_evidence(ctx: &ProjectContext) -> BTreeMap<(String, String), CallEvidence> {
    let mut out: BTreeMap<(String, String), CallEvidence> = BTreeMap::new();
    let Ok(repo_root) = ctx.repo.root.canonicalize() else {
        return out;
    };
    let rel_of = |file: &Path| repo_rel_path(&repo_root, file);
    let fn_name = |entity: &str| entity_fn_name(entity);

    // dir -> member files in scan order.
    let mut members_by_dir: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for file in &ctx.repo.files {
        if file.language == Language::C {
            if let Some(parent) = file.absolute_path.parent() {
                members_by_dir
                    .entry(parent.to_path_buf())
                    .or_default()
                    .push(file.absolute_path.clone());
            }
        }
    }
    // Prefer a .c entry (link cluster); a directory of only headers
    // still yields a project for the header's own definitions.
    let seeds: Vec<PathBuf> = members_by_dir
        .into_values()
        .filter_map(|members| {
            members
                .iter()
                .find(|p| {
                    p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e == "c")
                })
                .or_else(|| members.first())
                .cloned()
        })
        .collect();
    for cached in load_concept_call_graphs(ctx.cache.as_ref(), &seeds) {
        let Ok(cached) = cached else { continue };
        collect_call_evidence(&cached.graph, &rel_of, &fn_name, &mut out);
    }
    out
}

/// Build call-graph evidence for C++ files. Each directory containing
/// C++ sources seeds one `CppProject` from a `.cpp`/`.cc`/`.cxx`
/// member (falling back to a header when the directory has none); the
/// project loader pulls in the sibling source link cluster and the
/// quoted-include closure, so overlapping seeds merge into the same
/// evidence sets.
fn cpp_call_evidence(ctx: &ProjectContext) -> BTreeMap<(String, String), CallEvidence> {
    let mut out: BTreeMap<(String, String), CallEvidence> = BTreeMap::new();
    let Ok(repo_root) = ctx.repo.root.canonicalize() else {
        return out;
    };
    let rel_of = |file: &Path| repo_rel_path(&repo_root, file);
    let fn_name = |entity: &str| entity_fn_name(entity);

    // dir -> member files in scan order.
    let mut members_by_dir: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for file in &ctx.repo.files {
        if file.language == Language::Cpp {
            if let Some(parent) = file.absolute_path.parent() {
                members_by_dir
                    .entry(parent.to_path_buf())
                    .or_default()
                    .push(file.absolute_path.clone());
            }
        }
    }
    // Prefer a source entry (link cluster); a directory of only
    // headers still yields a project for the header's own
    // definitions.
    let seeds: Vec<PathBuf> = members_by_dir
        .into_values()
        .filter_map(|members| {
            members
                .iter()
                .find(|p| {
                    p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| matches!(e, "cpp" | "cc" | "cxx"))
                })
                .or_else(|| members.first())
                .cloned()
        })
        .collect();
    for cached in load_concept_call_graphs(ctx.cache.as_ref(), &seeds) {
        let Ok(cached) = cached else { continue };
        collect_call_evidence(&cached.graph, &rel_of, &fn_name, &mut out);
    }
    out
}

/// Build call-graph evidence for Java files. Each directory containing
/// `.java` files seeds one `JavaProject` from a member file; the
/// project loader derives the source root from package declarations,
/// so directories already covered by a seen source root are skipped.
fn java_call_evidence(ctx: &ProjectContext) -> BTreeMap<(String, String), CallEvidence> {
    let mut out: BTreeMap<(String, String), CallEvidence> = BTreeMap::new();
    let Ok(repo_root) = ctx.repo.root.canonicalize() else {
        return out;
    };
    let rel_of = |file: &Path| repo_rel_path(&repo_root, file);
    let fn_name = |entity: &str| entity_fn_name(entity);

    let mut entries: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    for file in &ctx.repo.files {
        if file.language == Language::Java {
            if let Some(parent) = file.absolute_path.parent() {
                entries
                    .entry(parent.to_path_buf())
                    .or_insert_with(|| file.absolute_path.clone());
            }
        }
    }
    let (dirs, seeds): (Vec<PathBuf>, Vec<PathBuf>) = entries.into_iter().unzip();
    let graphs = load_concept_call_graphs(ctx.cache.as_ref(), &seeds);
    // Source-root dedup stays serial in dir order: directories covered
    // by an already-seen `JavaProject::src_root` contribute no new
    // evidence (their project resolves to the same root).
    let mut seen_roots: BTreeSet<PathBuf> = BTreeSet::new();
    for (dir, cached) in dirs.into_iter().zip(graphs) {
        if seen_roots.iter().any(|r| dir.starts_with(r)) {
            continue;
        }
        let Ok(cached) = cached else { continue };
        if let Some(root) = cached.java_src_root {
            seen_roots.insert(root);
        }
        collect_call_evidence(&cached.graph, &rel_of, &fn_name, &mut out);
    }
    out
}

/// Build call-graph evidence for JavaScript/TypeScript files. Each
/// top-level directory containing files of `language` seeds one
/// `ModuleProject` from a member file; directories nested inside a
/// seeded directory are covered by the ancestor project (see
/// [`top_level_seed_files`]).
fn js_family_call_evidence(
    ctx: &ProjectContext,
    language: Language,
) -> BTreeMap<(String, String), CallEvidence> {
    let mut out: BTreeMap<(String, String), CallEvidence> = BTreeMap::new();
    let Ok(repo_root) = ctx.repo.root.canonicalize() else {
        return out;
    };
    let rel_of = |file: &Path| repo_rel_path(&repo_root, file);
    let fn_name = |entity: &str| entity_fn_name(entity);

    let mut entries: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    for file in &ctx.repo.files {
        if file.language == language {
            if let Some(parent) = file.absolute_path.parent() {
                entries
                    .entry(parent.to_path_buf())
                    .or_insert_with(|| file.absolute_path.clone());
            }
        }
    }
    let seeds = top_level_seed_files(&entries);
    for cached in load_concept_call_graphs(ctx.cache.as_ref(), &seeds) {
        let Ok(cached) = cached else { continue };
        collect_call_evidence(&cached.graph, &rel_of, &fn_name, &mut out);
    }
    out
}

/// Merge Python call evidence into the Rust map, unioning call sets.
fn merge_call_evidence(
    into: &mut BTreeMap<(String, String), CallEvidence>,
    from: BTreeMap<(String, String), CallEvidence>,
) {
    for (key, ev) in from {
        let dst = into.entry(key).or_default();
        dst.calls.extend(ev.calls);
        dst.called_by.extend(ev.called_by);
    }
}

fn collect_call_evidence(
    graph: &CallGraph,
    rel_of: &dyn Fn(&Path) -> Option<String>,
    fn_name: &dyn Fn(&str) -> String,
    out: &mut BTreeMap<(String, String), CallEvidence>,
) {
    for edge in &graph.edges {
        let (Some(caller_rel), Some(callee_entity), Some(callee_file), Some(caller_entity)) = (
            rel_of(&edge.caller_file),
            edge.callee_entity(),
            edge.callee_file.as_ref(),
            edge.caller_entity(),
        ) else {
            continue;
        };
        let caller_key = (caller_rel, fn_name(caller_entity));
        out.entry(caller_key)
            .or_default()
            .calls
            .insert(callee_entity.to_string());

        if let Some(callee_rel) = rel_of(callee_file) {
            let callee_key = (callee_rel, fn_name(callee_entity));
            out.entry(callee_key)
                .or_default()
                .called_by
                .insert(caller_entity.to_string());
        }
    }
}

/// Build entity profiles for every scanned file and every function symbol
/// in parsed Rust/Python files. `dataflow` supplies persisted analysis
/// findings for the data-flow evidence predicates (2F/F2); pass
/// [`DataflowEvidence::default`] when no fact store is available.
pub fn build_profiles(ctx: &ProjectContext, dataflow: &DataflowEvidence) -> Vec<EntityProfile> {
    build_profiles_and_variants(ctx, dataflow).0
}

/// Env-gated stage timer for corpus/concepts profiling
/// (`STRATA_CORPUS_TRACE=1`); mirrors the corpus stage tracing so
/// sub-stage costs inside profile building are visible.
fn trace_time<T>(stage: &str, f: impl FnOnce() -> T) -> T {
    let enabled = std::env::var_os("STRATA_CORPUS_TRACE").is_some();
    let start = enabled.then(std::time::Instant::now);
    let out = f();
    if let Some(start) = start {
        eprintln!("[concepts] {stage}: {:?}", start.elapsed());
    }
    out
}

/// [`build_profiles`] plus the per-entity [`Variant`] map it already
/// computes for profile tagging — [`classify_repository`] reuses it
/// for `concept_classification` fact variants instead of recomputing
/// (roadmap 4.1).
pub fn build_profiles_and_variants(
    ctx: &ProjectContext,
    dataflow: &DataflowEvidence,
) -> (Vec<EntityProfile>, BTreeMap<String, Variant>) {
    let mut call_evidence = trace_time("call-evidence/rust", || rust_call_evidence(ctx));
    merge_call_evidence(
        &mut call_evidence,
        trace_time("call-evidence/python", || python_call_evidence(ctx)),
    );
    merge_call_evidence(
        &mut call_evidence,
        trace_time("call-evidence/go", || go_call_evidence(ctx)),
    );
    merge_call_evidence(
        &mut call_evidence,
        trace_time("call-evidence/c", || c_call_evidence(ctx)),
    );
    merge_call_evidence(
        &mut call_evidence,
        trace_time("call-evidence/cpp", || cpp_call_evidence(ctx)),
    );
    merge_call_evidence(
        &mut call_evidence,
        trace_time("call-evidence/java", || java_call_evidence(ctx)),
    );
    merge_call_evidence(
        &mut call_evidence,
        trace_time("call-evidence/js", || {
            js_family_call_evidence(ctx, Language::JavaScript)
        }),
    );
    merge_call_evidence(
        &mut call_evidence,
        trace_time("call-evidence/ts", || {
            js_family_call_evidence(ctx, Language::TypeScript)
        }),
    );
    // File-level aggregation: a file "calls"/"is called by" whatever its
    // member functions do.
    let mut file_calls: BTreeMap<String, CallEvidence> = BTreeMap::new();
    let agg_start = std::env::var_os("STRATA_CORPUS_TRACE")
        .is_some()
        .then(std::time::Instant::now);
    for ((rel, _), ev) in &call_evidence {
        let agg = file_calls.entry(rel.clone()).or_default();
        agg.calls.extend(ev.calls.iter().cloned());
        agg.called_by.extend(ev.called_by.iter().cloned());
    }
    if let Some(start) = agg_start {
        eprintln!("[concepts] file-calls-agg: {:?}", start.elapsed());
    }
    // File-level data-flow aggregation is already computed by
    // `load_dataflow_evidence` (`files` sums every function's counts).

    // Per-file profile construction (source reads, cached semantic
    // lowering, stage evidence) runs in parallel; indexed collect +
    // flatten preserves file/symbol order so classifications and fact
    // row order stay deterministic (roadmap 4.1 rayon contract).
    let mut profiles: Vec<EntityProfile> = trace_time("file-profiles", || {
        ctx.repo
            .files
            .par_iter()
            .map(|file| compute_file_profiles(file, ctx, dataflow, &call_evidence, &file_calls))
            .collect::<Vec<_>>()
            .into_iter()
            .flatten()
            .collect()
    });
    // Attach per-entity variant constraints (planning 2F/F2 variant
    // applicability): `entity_variants` records only non-agnostic
    // variants keyed by the same canonical entity ids profiles use;
    // absent keys stay `None` (agnostic or no variant evidence).
    let variants = trace_time("entity-variants", || entity_variants(ctx));
    for p in &mut profiles {
        p.variant = variants.get(&p.entity.id).cloned();
    }
    (profiles, variants)
}

/// Build the file-level and entity-level profiles for one scanned
/// file — the parallel half of [`build_profiles_and_variants`].
fn compute_file_profiles(
    file: &scan::FileEntry,
    ctx: &ProjectContext,
    dataflow: &DataflowEvidence,
    call_evidence: &BTreeMap<(String, String), CallEvidence>,
    file_calls: &BTreeMap<String, CallEvidence>,
) -> Vec<EntityProfile> {
    let mut profiles = Vec::new();
    let abs = file.absolute_path.clone();
    let rel = file.path.clone();
    let source = fs::read_to_string(&abs).unwrap_or_default();

    // Content-cached semantic model when a cache is attached
    // (roadmap 4.1); identical lowering either way.
    let sf = semantic_file_and_diagnostics_cached(&abs, file.language, ctx.cache.as_ref())
        .map(|(sf, _)| sf)
        .unwrap_or_else(|| SemanticFile::empty(file.language));
    let file_doc = sf.file_doc.clone();
    let generated = file.generated
        || ctx
            .build
            .as_ref()
            .map(|m| {
                m.generated_artifacts
                    .iter()
                    .any(|a| path_to_string(&a.output_path) == rel)
            })
            .unwrap_or(false);
    let entry_point = is_entry_point(file.language, &sf.symbols, &source);
    let (stages, depends_on, required_by) = stage_evidence(ctx, &rel);
    let file_ev = file_calls.get(&rel);

    profiles.push(EntityProfile {
        entity: EntityRef {
            kind: EntityKind::File,
            id: EntityKey::file(&rel).to_string(),
            name: rel.clone(),
        },
        language: Some(file.language.name().to_string()),
        doc: file_doc.clone(),
        source: source.clone(),
        symbol_kinds: sf
            .symbols
            .iter()
            .map(|s| s.kind.name().to_string())
            .collect(),
        stages: stages.clone(),
        depends_on: depends_on.clone(),
        required_by: required_by.clone(),
        generated,
        entry_point,
        calls: file_ev
            .map(|e| e.calls.iter().cloned().collect())
            .unwrap_or_default(),
        called_by: file_ev
            .map(|e| e.called_by.iter().cloned().collect())
            .unwrap_or_default(),
        variant: None,
        location: Some(EntityLocation {
            file: rel.clone(),
            range: None,
        }),
        dataflow: dataflow.files.get(&rel).cloned().unwrap_or_default(),
    });

    // Function, module, and type-container entities for parsed
    // languages (planning 2F/F1). Other symbol kinds (consts,
    // imports-as-symbols, etc.) stay file-level evidence only.
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for (sym_idx, sym) in sf
        .symbols
        .iter()
        .enumerate()
        .filter(|(_, s)| is_entity_symbol(s.kind))
    {
        let id = symbol_entity_id(&rel, sym, &mut seen);

        let sym_doc = sf
            .symbol_docs
            .get(sym_idx)
            .cloned()
            .flatten()
            .unwrap_or_else(|| file_doc.clone());
        let sym_source = source
            .get(sym.range.start_byte..sym.range.end_byte)
            .unwrap_or("")
            .to_string();
        // Call evidence is keyed by function name; only function
        // entities carry it (module/class call aggregation is a
        // possible later refinement). Data-flow evidence keys on
        // the same leaf name for function entities only.
        let is_function = sym.kind == SymbolKind::Function;
        let fn_ev = is_function
            .then(|| call_evidence.get(&(rel.clone(), sym.name.clone())))
            .flatten();
        let fn_df = is_function
            .then(|| dataflow.functions.get(&(rel.clone(), sym.name.clone())))
            .flatten();

        profiles.push(EntityProfile {
            entity: EntityRef {
                kind: profile_entity_kind(sym.kind),
                id,
                name: sym.name.clone(),
            },
            language: Some(file.language.name().to_string()),
            doc: sym_doc,
            source: sym_source,
            symbol_kinds: vec![sym.kind.name().to_string()],
            stages: stages.clone(),
            depends_on: depends_on.clone(),
            required_by: required_by.clone(),
            generated,
            entry_point: is_function && entry_point && sym.name == "main",
            calls: fn_ev
                .map(|e| e.calls.iter().cloned().collect())
                .unwrap_or_default(),
            called_by: fn_ev
                .map(|e| e.called_by.iter().cloned().collect())
                .unwrap_or_default(),
            variant: None,
            location: Some(EntityLocation {
                file: rel.clone(),
                range: Some(SourceRange {
                    start_row: sym.range.start_row,
                    start_col: sym.range.start_col,
                    end_row: sym.range.end_row,
                    end_col: sym.range.end_col,
                }),
            }),
            dataflow: fn_df.cloned().unwrap_or_default(),
        });
    }
    profiles
}

/// Stage evidence for a repo-relative file path: which build targets
/// mention it — Makefile recipe/prerequisite text (native model), or
/// canonical [`BuildProject`] target mentions (name, sources, outputs,
/// and referenced command consumes/produces across every lowered
/// manifest kind) — plus transitive dependency/dependent closures
/// from both the Makefile dependency graph and canonical `depends_on`
/// edges.
fn stage_evidence(ctx: &ProjectContext, rel_path: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut stages = BTreeSet::new();
    for (name, text) in &ctx.makefile_target_text {
        if name == rel_path || text.contains(rel_path) {
            stages.insert(name.clone());
        }
    }
    let mut depends_on = BTreeSet::new();
    let mut required_by = BTreeSet::new();
    for stage in &stages {
        if let Some(deps) = ctx.depends_on.get(stage) {
            depends_on.extend(deps.iter().cloned());
        }
        if let Some(reqs) = ctx.required_by.get(stage) {
            required_by.extend(reqs.iter().cloned());
        }
    }

    // Canonical build-target evidence (2B): the file's repo-relative
    // path indexes the targets that claim it; each match contributes
    // the target name as a stage plus its transitive `depends_on`
    // closures.
    if let Some(ids) = ctx.canonical_mentions.get(rel_path) {
        for (pidx, tid) in ids {
            let proj = &ctx.canonical[*pidx];
            if let Some(t) = proj.targets.iter().find(|t| &t.id == tid) {
                stages.insert(t.name.clone());
            }
            if let Some(deps) = ctx.canonical_deps.get(*pidx).and_then(|m| m.get(tid)) {
                depends_on.extend(deps.iter().cloned());
            }
            if let Some(reqs) = ctx.canonical_dependents.get(*pidx).and_then(|m| m.get(tid)) {
                required_by.extend(reqs.iter().cloned());
            }
        }
    }
    depends_on.retain(|d| !stages.contains(d));
    required_by.retain(|r| !stages.contains(r));
    (
        stages.into_iter().collect(),
        depends_on.into_iter().collect(),
        required_by.into_iter().collect(),
    )
}

/// Lower a file into the canonical [`SemanticFile`] via its language
/// frontend. Unsupported languages and parse failures yield `None`;
/// callers substitute [`SemanticFile::empty`].
pub(crate) fn semantic_file_for(abs: &Path, language: Language) -> Option<SemanticFile> {
    semantic_file_and_diagnostics_for(abs, language).map(|(sf, _)| sf)
}

/// Lower a file into a [`SemanticFile`] and also return its structured
/// parse diagnostics (roadmap 2E/E3). Same `None` conditions as
/// [`semantic_file_for`].
pub(crate) fn semantic_file_and_diagnostics_for(
    abs: &Path,
    language: Language,
) -> Option<(SemanticFile, Vec<strata_core::diagnostics::Diagnostic>)> {
    match language {
        Language::Rust => RustFile::parse(abs)
            .ok()
            .map(|f| (f.semantic_model(), f.diagnostics())),
        Language::Python => PythonFile::parse(abs)
            .ok()
            .map(|f| (f.semantic_model(), f.diagnostics())),
        Language::Go => GoFile::parse(abs)
            .ok()
            .map(|f| (f.semantic_model(), f.diagnostics())),
        Language::C => CFile::parse(abs)
            .ok()
            .map(|f| (f.semantic_model(), f.diagnostics())),
        Language::Cpp => CppFile::parse(abs)
            .ok()
            .map(|f| (f.semantic_model(), f.diagnostics())),
        Language::JavaScript => JsFile::parse(abs)
            .ok()
            .map(|f| (f.semantic_model(), f.diagnostics())),
        Language::TypeScript => TsFile::parse(abs)
            .ok()
            .map(|f| (f.semantic_model(), f.diagnostics())),
        Language::Java => JavaFile::parse(abs)
            .ok()
            .map(|f| (f.semantic_model(), f.diagnostics())),
        _ => None,
    }
}

/// Cached semantic-file artifact (roadmap 2E/E6): the lowered model
/// plus its parse diagnostics, keyed by content + producer version.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct SemanticCacheEntry {
    pub semantic_file: SemanticFile,
    pub diagnostics: Vec<strata_core::diagnostics::Diagnostic>,
}

/// [`semantic_file_and_diagnostics_for`] with an optional
/// [`ContentCache`] artifact store (roadmap 2E/E6). Cache keys cover
/// language, file name, and content bytes plus the cache format and
/// producer versions, so stale entries are never reused across
/// upgrades. Cache failures degrade to a plain parse.
pub(crate) fn semantic_file_and_diagnostics_cached(
    abs: &Path,
    language: Language,
    cache: Option<&strata_core::cache::ContentCache>,
) -> Option<(SemanticFile, Vec<strata_core::diagnostics::Diagnostic>)> {
    semantic_file_and_diagnostics_cached_hit(abs, language, cache)
        .map(|(sf, diags, _hit)| (sf, diags))
}

/// [`semantic_file_and_diagnostics_cached`] that also reports whether
/// the result came from the cache (`true`) or a fresh parse (`false`).
/// Corpus metrics use the flag for cache hit-rate baselines (2H/H3).
/// Whether `language` has a semantic-model lowering — the same set
/// [`semantic_file_and_diagnostics_for`] matches. Used to skip
/// cache-key file reads for languages that can never produce a
/// `SemanticFile` (roadmap 4.1 unsupported-language cache-key skip).
pub(crate) fn language_has_semantic_model(language: Language) -> bool {
    matches!(
        language,
        Language::Rust
            | Language::Python
            | Language::Go
            | Language::C
            | Language::Cpp
            | Language::JavaScript
            | Language::TypeScript
            | Language::Java
    )
}

pub(crate) fn semantic_file_and_diagnostics_cached_hit(
    abs: &Path,
    language: Language,
    cache: Option<&strata_core::cache::ContentCache>,
) -> Option<(
    SemanticFile,
    Vec<strata_core::diagnostics::Diagnostic>,
    bool,
)> {
    // Languages without a semantic model can never hit the cache —
    // skip the content read the cache key would require.
    if !language_has_semantic_model(language) {
        return semantic_file_and_diagnostics_for(abs, language).map(|(sf, d)| (sf, d, false));
    }
    let cache_key = cache.and_then(|_| {
        let bytes = std::fs::read(abs).ok()?;
        let name = abs.file_name()?.to_str()?;
        Some(strata_core::cache::ContentCache::semantic_key(
            language.name(),
            name,
            &bytes,
        ))
    });
    if let (Some(c), Some(k)) = (cache, &cache_key) {
        if let Some(entry) = c.get_entry::<SemanticCacheEntry>("semantic", k) {
            return Some((entry.semantic_file, entry.diagnostics, true));
        }
    }
    let (sf, diags) = semantic_file_and_diagnostics_for(abs, language)?;
    if let (Some(c), Some(k)) = (cache, &cache_key) {
        let _ = c.put_entry(
            "semantic",
            k,
            &SemanticCacheEntry {
                semantic_file: sf.clone(),
                diagnostics: diags.clone(),
            },
        );
    }
    Some((sf, diags, false))
}

/// Whether a file is a pipeline entry point.
fn is_entry_point(language: Language, symbols: &[Symbol], source: &str) -> bool {
    match language {
        Language::Rust => symbols
            .iter()
            .any(|s| s.kind == SymbolKind::Function && s.name == "main"),
        Language::Python => source.contains("__main__"),
        Language::Go => {
            symbols
                .iter()
                .any(|s| s.kind == SymbolKind::Module && s.name == "main")
                && symbols
                    .iter()
                    .any(|s| s.kind == SymbolKind::Function && s.name == "main")
        }
        Language::C | Language::Cpp => symbols
            .iter()
            .any(|s| s.kind == SymbolKind::Function && s.name == "main"),
        // CommonJS entry-point marker.
        Language::JavaScript => source.contains("require.main === module"),
        // `public static void main(String[])` approximated by a
        // function named `main` (same looseness as C/C++).
        Language::Java => symbols
            .iter()
            .any(|s| s.kind == SymbolKind::Function && s.name == "main"),
        _ => false,
    }
}

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Build the effective concept-definition set: the built-in catalog plus
/// any definitions loaded from `paths` (each a `.toml` file or a
/// directory of `*.toml` files, per `core::concept_file`). Concept names
/// must be unique across the combined set — a file redefining a builtin
/// or another file's concept is an error rather than a silent override.
pub fn load_definitions(paths: &[PathBuf]) -> io::Result<Vec<ConceptDefinition>> {
    load_definitions_filtered(paths, &[])
}

/// [`load_definitions`] with `disabled_builtins` — names of built-in
/// concepts to exclude before file definitions merge (roadmap 2F/F5,
/// `[concepts] disable` in `strata.toml`). Disabling happens *before*
/// the duplicate-name check, so a project-local definition may redefine
/// a disabled builtin's name — the builtin-override path. Names that
/// match no builtin are ignored; file-defined concepts are never
/// disabled by this list.
pub fn load_definitions_filtered(
    paths: &[PathBuf],
    disabled_builtins: &[String],
) -> io::Result<Vec<ConceptDefinition>> {
    let mut defs: Vec<ConceptDefinition> = concepts::builtin_definitions()
        .into_iter()
        .filter(|d| !disabled_builtins.iter().any(|n| n == &d.name))
        .collect();
    if paths.is_empty() {
        return Ok(defs);
    }
    let file_defs = concept_file::load_paths(paths)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let mut seen: BTreeMap<&str, ()> = defs.iter().map(|d| (d.name.as_str(), ())).collect();
    for d in &file_defs {
        if seen.insert(d.name.as_str(), ()).is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("duplicate concept definition name: {}", d.name),
            ));
        }
    }
    defs.extend(file_defs);
    Ok(defs)
}

/// Run per-concept test suites (roadmap 2F/F3) against the builtin
/// catalog plus `definition_paths` file definitions. When `suite_path`
/// is a directory, a sibling `concepts/` subdirectory of `*.toml`
/// definitions is loaded too — the same convention
/// [`concept_suite::run_builtin_suites`] uses for self-contained suite
/// fixtures. Concept names must be unique across the combined set
/// (enforced by [`load_definitions`]).
pub fn run_suites(suite_path: &Path, definition_paths: &[PathBuf]) -> io::Result<Vec<SuiteReport>> {
    let mut paths = definition_paths.to_vec();
    if suite_path.is_dir() {
        let sub = suite_path.join("concepts");
        if sub.is_dir() {
            paths.push(sub);
        }
    }
    let defs = load_definitions(&paths)?;
    let suites = concept_suite::load_suites(suite_path)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(suites
        .iter()
        .map(|s| concept_suite::run_suite(s, &defs))
        .collect())
}

/// Run classification over `root` and return all classifications plus
/// the per-entity build [`Variant`]s used to tag stored facts.
/// `evidence` supplies persisted data-flow findings for the
/// `dataflow_evidence` predicates (2F/F2) — pass
/// [`DataflowEvidence::default`] when no fact store is consulted.
pub fn classify_repository(
    root: &Path,
    definitions: &[ConceptDefinition],
    evidence: &DataflowEvidence,
) -> io::Result<(Vec<Classification>, BTreeMap<String, Variant>)> {
    classify_repository_with_cache(root, definitions, evidence, None)
}

/// [`classify_repository`] with an optional content cache for the
/// per-file semantic models, entity variants, and project call graphs
/// the profile pass computes (roadmap 4.1).
pub fn classify_repository_with_cache(
    root: &Path,
    definitions: &[ConceptDefinition],
    evidence: &DataflowEvidence,
    cache: Option<&strata_core::cache::ContentCache>,
) -> io::Result<(Vec<Classification>, BTreeMap<String, Variant>)> {
    let mut ctx = load_context(root)?;
    if let Some(c) = cache {
        ctx.set_cache(c.clone());
    }
    let (profiles, variants) = build_profiles_and_variants(&ctx, evidence);
    let classifications = concepts::classify(definitions, &profiles);
    Ok((classifications, variants))
}

/// Serialize a repository's entity profiles and classifications as the
/// `strata-entities/1` JSON document. This is the payload format plugins
/// and external tools consume (e.g. via `strata concepts --export` then
/// `strata plugin run ... --input`); see
/// `docs/decisions/plugin-runtime.md`.
pub fn export_entities(
    root: &Path,
    definitions: &[ConceptDefinition],
) -> io::Result<serde_json::Value> {
    let ctx = load_context(root)?;
    // Export is a source-level snapshot: no fact store is consulted,
    // so data-flow evidence stays empty (2F/F2 predicates never match
    // in exported profiles).
    let profiles = build_profiles(&ctx, &DataflowEvidence::default());
    let classifications = concepts::classify(definitions, &profiles);
    Ok(serde_json::json!({
        "schema": "strata-entities/1",
        "profiles": profiles,
        "classifications": classifications,
    }))
}

/// Per-entity [`Variant`]s for `concept_classification` facts, keyed by
/// canonical entity id (`file:{rel}` / `{kind}:{rel}::{name}[#{row}]`,
/// per `core::entity`).
///
/// Go entities carry the file's `//go:build`/filename variant; Rust
/// function entities carry their `#[cfg]` variant and file entities the
/// file-level `#![cfg]` variant; C and C++ function entities carry their
/// preprocessor-conditional variant. File entities in Rust/C/C++ and all
/// Python entities are agnostic (conditional compilation is
/// per-function there). Only non-agnostic variants are recorded;
/// absent keys are treated as agnostic at storage time.
pub fn entity_variants(ctx: &ProjectContext) -> BTreeMap<String, Variant> {
    // Per-file variant extraction (cached semantic/variant artifacts or
    // frontend parses) runs in parallel; serial merge preserves the
    // previous file-order insertion into the keyed map (roadmap 4.1).
    let per_file: Vec<Vec<(String, Variant)>> = ctx
        .repo
        .files
        .par_iter()
        .map(|file| file_entity_variants(ctx, file))
        .collect();
    let mut out = BTreeMap::new();
    for entries in per_file {
        for (id, v) in entries {
            out.insert(id, v);
        }
    }
    out
}

/// Non-agnostic `(entity id, variant)` pairs for one file, served from
/// the `variants` cache artifact when `ctx.cache` is set (roadmap
/// 4.1) — the per-file parse this replaces dominated repeat
/// `concepts`/`analyze` runs. Only languages with variant-carrying
/// entities are cached; others compute trivially.
fn file_entity_variants(ctx: &ProjectContext, file: &scan::FileEntry) -> Vec<(String, Variant)> {
    let cacheable = matches!(
        file.language,
        Language::Go | Language::Rust | Language::C | Language::Cpp
    );
    let Some(cache) = ctx.cache.as_ref().filter(|_| cacheable) else {
        return compute_file_variants(file);
    };
    let (Ok(bytes), Some(name)) = (
        std::fs::read(&file.absolute_path),
        file.absolute_path.file_name().and_then(|n| n.to_str()),
    ) else {
        return compute_file_variants(file);
    };
    // C/C++ variants depend on compile-command defines; fold them
    // into the key name like the `graphs` cache does so define changes
    // invalidate.
    let mut key_name = name.to_string();
    if matches!(file.language, Language::C | Language::Cpp) {
        if let Some(defs) =
            compile_commands::find_for_file(&file.absolute_path).map(|(_, e)| e.defined_macros())
        {
            if !defs.is_empty() {
                key_name.push_str("|defines=");
                key_name.push_str(&defs.iter().cloned().collect::<Vec<_>>().join(","));
            }
        }
    }
    let key =
        strata_core::cache::ContentCache::variants_key(file.language.name(), &key_name, &bytes);
    if let Some(entries) = cache.get_entry::<Vec<(String, Variant)>>("variants", &key) {
        return entries;
    }
    let entries = compute_file_variants(file);
    // Best-effort: a failed write must not fail classification.
    let _ = cache.put_entry("variants", &key, &entries);
    entries
}

/// Compute one file's non-agnostic `(entity id, variant)` pairs —
/// the uncached body of [`entity_variants`].
fn compute_file_variants(file: &scan::FileEntry) -> Vec<(String, Variant)> {
    let abs = &file.absolute_path;
    let rel = &file.path;
    let mut out = Vec::new();
    match file.language {
        Language::Go => {
            let Ok(f) = GoFile::parse(abs) else {
                return out;
            };
            let v = f.build_variant();
            if v.is_agnostic() {
                return out;
            }
            out.push((EntityKey::file(rel).to_string(), v.clone()));
            // Go's file-level build variant applies to every entity
            // in the file (functions, the package module entity,
            // and any type declarations).
            for_each_entity_symbol(rel, &f.symbols(), |id, _| {
                out.push((id, v.clone()));
            });
        }
        Language::Rust => {
            let Ok(f) = RustFile::parse(abs) else {
                return out;
            };
            let fv = strata_frontends::rust::cfg::file_variant(&f);
            if !fv.is_agnostic() {
                out.push((EntityKey::file(rel).to_string(), fv));
            }
            let symbols = f.symbols();
            for_each_function_entity(rel, &symbols, |id, sym| {
                if let Some(node) = f.function_node(&sym.range) {
                    let v = strata_frontends::rust::cfg::function_variant(&f, &node);
                    if !v.is_agnostic() {
                        out.push((id, v));
                    }
                }
            });
        }
        Language::C => {
            let Ok(f) = CFile::parse(abs) else {
                return out;
            };
            // Compile-command defines resolve #ifdef/defined()
            // atoms for this translation unit when a
            // compile_commands.json entry exists.
            let defines = compile_commands::find_for_file(abs).map(|(_, e)| e.defined_macros());
            let symbols = f.symbols();
            for_each_function_entity(rel, &symbols, |id, sym| {
                if let Some(node) = f.function_node(&sym.range) {
                    let v = match &defines {
                        Some(set) => f.variant_for_with_defines(&node, set),
                        None => f.variant_for(&node),
                    };
                    if !v.is_agnostic() {
                        out.push((id, v));
                    }
                }
            });
        }
        Language::Cpp => {
            let Ok(f) = CppFile::parse(abs) else {
                return out;
            };
            let defines = compile_commands::find_for_file(abs).map(|(_, e)| e.defined_macros());
            let symbols = f.symbols();
            for_each_function_entity(rel, &symbols, |id, sym| {
                if let Some(node) = f.function_node(&sym.range) {
                    let v = match &defines {
                        Some(set) => f.variant_for_with_defines(&node, set),
                        None => f.variant_for(&node),
                    };
                    if !v.is_agnostic() {
                        out.push((id, v));
                    }
                }
            });
        }
        _ => {}
    }
    out
}

/// Symbol kinds that become classifiable entities: functions plus
/// modules and type containers (planning 2F/F1). Other kinds remain
/// file-level evidence only.
fn is_entity_symbol(kind: SymbolKind) -> bool {
    matches!(
        kind,
        SymbolKind::Function
            | SymbolKind::Module
            | SymbolKind::Class
            | SymbolKind::Struct
            | SymbolKind::Enum
            | SymbolKind::Union
            | SymbolKind::Trait
    )
}

/// Map a semantic symbol kind onto the profile [`EntityKind`]
/// (concepts' own kind enum, distinct from `core::entity::EntityKind`).
fn profile_entity_kind(kind: SymbolKind) -> EntityKind {
    match kind {
        SymbolKind::Function => EntityKind::Function,
        SymbolKind::Module => EntityKind::Module,
        _ => EntityKind::Class,
    }
}

/// Map a semantic symbol kind onto the canonical `core::entity` kind
/// used in entity ids (type-like kinds share `class`).
fn key_entity_kind(kind: SymbolKind) -> strata_core::entity::EntityKind {
    match kind {
        SymbolKind::Function => strata_core::entity::EntityKind::Function,
        SymbolKind::Module => strata_core::entity::EntityKind::Module,
        SymbolKind::Class
        | SymbolKind::Struct
        | SymbolKind::Enum
        | SymbolKind::Union
        | SymbolKind::Trait => strata_core::entity::EntityKind::Class,
        other => strata_core::entity::EntityKind::Other(other.name().to_string()),
    }
}

/// Canonical entity id for an entity-bearing symbol, with `#<row>`
/// disambiguation on qualified-name collisions within the file.
fn symbol_entity_id(rel: &str, sym: &Symbol, seen: &mut BTreeMap<String, usize>) -> String {
    let qualified = sym.qualified_name();
    let base = EntityKey::qualified(key_entity_kind(sym.kind), rel, &qualified).to_string();
    let count = seen.entry(base.clone()).or_insert(0);
    *count += 1;
    if *count == 1 {
        return base;
    }
    let mut key = EntityKey::qualified(key_entity_kind(sym.kind), rel, &qualified);
    key.disambiguator = Some(sym.range.start_row.to_string());
    key.to_canonical_string()
}

/// Invoke `f` once per function entity id in `rel`, replicating the
/// `function:{rel}::{name}[#{row}]` dedup scheme used by
/// [`build_profiles`]. `sym` is the matched function symbol.
fn for_each_function_entity(
    rel: &str,
    symbols: &[strata_core::semantic_model::Symbol],
    mut f: impl FnMut(String, &strata_core::semantic_model::Symbol),
) {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for sym in symbols.iter().filter(|s| s.kind == SymbolKind::Function) {
        f(symbol_entity_id(rel, sym, &mut seen), sym);
    }
}

/// Invoke `f` once per entity-bearing symbol id in `rel` (functions,
/// modules, and type containers — the same set [`build_profiles`]
/// emits), using the shared [`symbol_entity_id`] dedup scheme.
fn for_each_entity_symbol(
    rel: &str,
    symbols: &[strata_core::semantic_model::Symbol],
    mut f: impl FnMut(String, &strata_core::semantic_model::Symbol),
) {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for sym in symbols.iter().filter(|s| is_entity_symbol(s.kind)) {
        f(symbol_entity_id(rel, sym, &mut seen), sym);
    }
}

/// Serialize a classification's evidence detail for fact storage.
fn evidence_json(c: &Classification) -> String {
    let items = |v: &[concepts::EvidenceItem]| {
        v.iter()
            .map(|e| {
                serde_json::json!({
                    "description": e.description,
                    "matched": e.matched,
                })
            })
            .collect::<Vec<_>>()
    };
    serde_json::json!({
        "supporting": items(&c.supporting),
        "absent_supporting": items(&c.absent_supporting),
        "counterevidence": items(&c.counterevidence),
        "absent_required": items(&c.absent_required),
        "required": items(&c.required),
        "alternatives": c.alternatives,
        "supporting_hits": c.supporting_hits,
        "min_supporting": c.min_supporting,
    })
    .to_string()
}

/// Print classifications in a stable order with their evidence.
pub fn print_classifications(classifications: &[Classification]) {
    let mut sorted: Vec<&Classification> = classifications.iter().collect();
    sorted.sort_by(|a, b| {
        let rank = |v: Verdict| match v {
            Verdict::Match => 0,
            Verdict::Candidate => 1,
            Verdict::Rejected => 2,
        };
        rank(a.verdict)
            .cmp(&rank(b.verdict))
            .then_with(|| a.entity.id.cmp(&b.entity.id))
            .then_with(|| a.concept.cmp(&b.concept))
    });

    let mut counts = BTreeMap::new();
    for c in &sorted {
        *counts.entry(c.verdict.as_str()).or_insert(0usize) += 1;
    }
    println!(
        "{} classifications: {} match, {} candidate, {} rejected",
        sorted.len(),
        counts.get("match").copied().unwrap_or(0),
        counts.get("candidate").copied().unwrap_or(0),
        counts.get("rejected").copied().unwrap_or(0),
    );

    for c in sorted {
        println!(
            "[{}] {} ({}) — {} v{}",
            c.verdict.as_str(),
            c.entity.id,
            c.entity.name,
            c.concept,
            c.concept_version
        );
        for e in &c.required {
            println!(
                "    {} required: {}",
                if e.matched { "+" } else { "-" },
                e.description
            );
        }
        if !c.supporting.is_empty() {
            println!(
                "  supporting ({} of {} required):",
                c.supporting_hits, c.min_supporting
            );
            for e in &c.supporting {
                println!("    + {}", e.description);
            }
        }
        for e in &c.absent_supporting {
            println!("    - {}", e.description);
        }
        for e in &c.counterevidence {
            println!("    ! counterevidence: {}", e.description);
        }
        if !c.alternatives.is_empty() {
            println!("    alternatives: {}", c.alternatives.join(", "));
        }
    }
}

/// An owned query result for display (classifications borrow profiles, so
/// results are cloned out of the query).
pub struct QueryResult {
    pub classification: Classification,
    pub location: Option<EntityLocation>,
    /// The entity's source text.
    pub source: String,
}

/// Run the full pipeline and return query hits matching `filter`.
/// When `overrides` is provided, recorded human verdict overrides are
/// applied to the live classifications before filtering, so
/// `--verdict`/`--concept` see the effective verdicts (2F/F5).
/// `evidence` supplies persisted data-flow findings for the
/// `dataflow_evidence` predicates (2F/F2).
pub fn query_repository(
    root: &Path,
    filter: &QueryFilter,
    definitions: &[ConceptDefinition],
    overrides: Option<&OverrideMap>,
    evidence: &DataflowEvidence,
) -> io::Result<Vec<QueryResult>> {
    let ctx = load_context(root)?;
    let profiles = build_profiles(&ctx, evidence);
    let mut classifications = concepts::classify(definitions, &profiles);
    if let Some(o) = overrides {
        apply_overrides(&mut classifications, o);
    }
    Ok(concepts::query(&classifications, &profiles, filter)
        .into_iter()
        .map(|h| QueryResult {
            classification: h.classification.clone(),
            location: h.location.cloned(),
            source: h.source.to_string(),
        })
        .collect())
}

/// Print query results as a concept-to-code navigation listing: each hit
/// shows the verdict, concept, source location, and the evidence chain.
/// With `show_source`, a capped excerpt of the entity's source is printed.
pub fn print_query_results(results: &[QueryResult], show_source: bool) {
    println!("{} query results", results.len());
    for r in results {
        let c = &r.classification;
        let loc = r
            .location
            .as_ref()
            .map(|l| l.display())
            .unwrap_or_else(|| c.entity.id.clone());
        println!(
            "[{}] {} — {} ({} v{})",
            c.verdict.as_str(),
            c.concept,
            loc,
            c.entity.id,
            c.concept_version
        );
        // Evidence chain: satisfied required evidence, then supporting hits.
        for e in c
            .required
            .iter()
            .filter(|e| e.matched)
            .chain(c.supporting.iter())
        {
            println!("    + {}", e.description);
        }
        for e in c.counterevidence.iter() {
            println!("    ! counterevidence: {}", e.description);
        }
        if !c.alternatives.is_empty() {
            println!("    alternatives: {}", c.alternatives.join(", "));
        }
        if show_source {
            let excerpt: Vec<&str> = r.source.lines().take(20).collect();
            for line in &excerpt {
                println!("    | {line}");
            }
            let total = r.source.lines().count();
            if total > excerpt.len() {
                println!("    | ... ({total} lines total)");
            }
        }
    }
}

/// Store classifications as facts in the given fact store. `scope` is the
/// repository root the classifications were computed for: it is recorded
/// as each fact's provenance `source` and any prior `concept-engine`
/// facts for that scope are deleted first, so rerunning `strata concepts
/// --db` replaces rather than accumulates (roadmap 2.3). Each
/// classification's entity variant (from `entity_variants`) is conjoined
/// with `variant`; entities whose constraints conflict with the
/// invocation variant are skipped. When `config` is present, its path
/// and content fingerprint are recorded in each fact's provenance
/// assumptions, since the config influenced file selection.
pub fn store_classifications(
    store: &FactStore,
    classifications: &[Classification],
    variant: &Variant,
    entity_variants: &BTreeMap<String, Variant>,
    config: Option<&ProjectConfig>,
    scope: &Path,
) -> Result<(), rusqlite::Error> {
    // One transaction for the whole classification set collapses
    // the per-fact autocommits into a single commit (roadmap 4.1).
    store.transact(|_| {
        store_classifications_inner(
            store,
            classifications,
            variant,
            entity_variants,
            config,
            scope,
        )
    })?
}

fn store_classifications_inner(
    store: &FactStore,
    classifications: &[Classification],
    variant: &Variant,
    entity_variants: &BTreeMap<String, Variant>,
    config: Option<&ProjectConfig>,
    scope: &Path,
) -> Result<(), rusqlite::Error> {
    let scope_source = scope.display().to_string();
    let scope_source = scope_source.trim_end_matches('/');
    store.delete_for_source(concepts::PRODUCER, scope_source)?;
    // Any store-backed concepts rewrite invalidates the whole-pass
    // input digest (roadmap 4.1): `analyze` re-records it after this
    // call, while other writers (`strata concepts --db`, `--db`
    // stores populated by older versions) force the next `analyze`
    // run to recompute once rather than skip over rewritten facts.
    store.delete_input_digest(DIGEST_SCOPE, scope_source)?;
    for c in classifications {
        let mut provenance = c.provenance.clone();
        provenance.source = scope_source.to_string();
        if let Some(cfg) = config {
            provenance.assumptions.push(cfg.provenance_assumption());
        }
        let entity_v = entity_variants
            .get(&c.entity.id)
            .cloned()
            .unwrap_or_default();
        let Some(fact_variant) = variant.merge(&entity_v) else {
            continue;
        };
        store.insert_with_variant(
            &Fact::ConceptClassification {
                concept: c.concept.clone(),
                concept_version: c.concept_version,
                entity_kind: c.entity.kind.as_str().to_string(),
                entity_id: c.entity.id.clone(),
                entity_name: c.entity.name.clone(),
                verdict: c.verdict.as_str().to_string(),
                evidence: evidence_json(c),
                provenance,
            },
            &fact_variant,
        )?;
    }
    Ok(())
}

/// `input_digests` scope for whole-pass concept classification runs
/// (roadmap 4.1 digest-skip extension). The `concept_classification`
/// facts are repo-scoped (replace-on-rerun over the whole scope), so
/// the digest is whole-pass: one row per analyzed root records "the
/// classifications for this root were last stored under these
/// inputs". `source` is the scope path (`root.display()`, matching
/// [`store_classifications`]' provenance source).
pub const DIGEST_SCOPE: &str = "concepts";

/// Compute the whole-pass input digest for a store-backed concepts
/// classification run — the skip check `analyze` runs before paying
/// for `load_context` + profile building + classification + fact
/// rewrites. The digest hashes every input the pass can observe:
///
/// - every scanned file's path, language, `generated` flag, and
///   content bytes — semantic models, per-file entity variants
///   (including compile-command defines resolved from in-tree
///   databases), Makefile/canonical build evidence, and generated
///   marking all derive from file contents plus the config
///   fingerprint folded into the constant,
/// - the discovered project config's provenance fingerprint plus the
///   caller-supplied config's (they are the same object for CLI runs;
///   both are covered for library callers), covering `[concepts]`/
///   `[scan]`/`[analysis]` settings and user-global defaults,
/// - resolved concept-definition files (`--definitions` +
///   `[concepts] paths`, mirroring `concept_file::load_paths`;
///   builtins are covered by crate version +
///   `PREDICATE_VOCABULARY_VERSION`),
/// - `compile_commands.json` databases in the root's ancestor chain
///   (bounded like `CompileCommandResolver`: eight levels, `.git`
///   stop) — databases inside the root are already hashed as scanned
///   files,
/// - the loaded [`DataflowEvidence`] — the pass's only fact-store
///   input — plus the invocation variant and root path (the latter
///   lands in fact provenance `source`),
/// - `excluded_paths` (the analyze fact database and artifact cache
///   dir) are *excluded* from the file set: they are pass outputs,
///   not inputs — store rows reach the pass only through
///   [`DataflowEvidence`], which is hashed, and cache artifacts are
///   content-addressed — so scanning them would only churn the
///   digest on every run.
///
/// - every file under the scan root the scanner does *not* cover —
///   call-evidence project loaders walk the raw filesystem and reach
///   gitignored, generated-, or config-excluded sources — hashed by
///   content so loader inputs outside `repo.files` cannot go stale,
///
/// The artifact cache needs no input: `semantic`/`variants`/
/// `call-graph` entries are content-addressed, so hits and misses
/// produce identical products.
///
/// Known residual: compile-command `include_directories` or project
/// loaders reaching files *outside* the scan root are not covered —
/// the digest treats the scan root as the analysis boundary, matching
/// every other pass.
///
/// Returns `None` on any read failure — callers treat it as a forced
/// miss so the normal pass reports the error.
pub fn pass_input_digest(
    root: &Path,
    variant: &Variant,
    definition_paths: &[PathBuf],
    config: Option<&ProjectConfig>,
    evidence: &DataflowEvidence,
    excluded_paths: &[PathBuf],
) -> Option<String> {
    // The same scan `load_context` performs: the *discovered* config's
    // scan options (it re-discovers rather than trusting the caller's
    // config). A scan failure is a forced miss — the real pass surfaces
    // the error.
    let discovered = ProjectConfig::discover(root).ok().flatten();
    let scan_opts = discovered
        .as_ref()
        .map(|c| c.scan_options())
        .unwrap_or_default();
    let repo = scan::scan_repository_opts(root, &scan_opts).ok()?;

    let (excluded_files, excluded_dirs) = pass_exclusion_sets(excluded_paths);

    // Per-file fingerprints in parallel, sorted so scan order cannot
    // perturb the digest.
    let file_fps = scanned_file_fps(&repo, &excluded_files, &excluded_dirs)?;

    // Files the scan does not cover but project loaders can still
    // read: call-evidence loaders (`cached_concept_call_graph` per
    // language) walk the raw filesystem — `mod` declarations, package
    // trees, quoted includes — and reach gitignored, generated-, or
    // config-excluded sources that `repo.files` omits. Hash every
    // non-scanned file under the root (any extension: loaders also
    // read manifests) so those inputs cannot go stale; scanned files
    // are skipped (already fingerprinted above) as are the excluded
    // pass outputs.
    let scanned: BTreeSet<PathBuf> = repo.files.iter().map(|f| f.absolute_path.clone()).collect();
    let abs_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut walked = Vec::new();
    crate::calls::collect_loader_files(&abs_root, &[], &mut walked);
    let mut extra_paths: BTreeSet<PathBuf> = BTreeSet::new();
    for p in walked {
        if scanned.contains(&p)
            || excluded_files.contains(&p)
            || excluded_dirs.iter().any(|d| p.starts_with(d))
        {
            continue;
        }
        extra_paths.insert(p);
    }
    let mut extra_fps: Vec<String> = extra_paths
        .par_iter()
        .map(|p| {
            let bytes = fs::read(p).ok()?;
            Some(format!(
                "O\x1f{}\x1f{:016x}",
                p.display(),
                strata_core::config::fnv1a64(&bytes)
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    extra_fps.sort();

    // Concept-definition inputs, mirroring `concept_file::load_paths`:
    // directories contribute their direct `*.toml` children sorted by
    // path; other existing paths hash verbatim.
    let mut def_fps: Vec<String> = Vec::new();
    for path in definition_paths {
        if path.is_dir() {
            let mut entries: Vec<PathBuf> = fs::read_dir(path)
                .ok()?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e == "toml")
                })
                .collect();
            entries.sort();
            for p in entries {
                let bytes = fs::read(&p).ok()?;
                def_fps.push(format!(
                    "D\x1f{}\x1f{:016x}",
                    p.display(),
                    strata_core::config::fnv1a64(&bytes)
                ));
            }
        } else if path.exists() {
            let bytes = fs::read(path).ok()?;
            def_fps.push(format!(
                "F\x1f{}\x1f{:016x}",
                path.display(),
                strata_core::config::fnv1a64(&bytes)
            ));
        } else {
            // `load_definitions_filtered` already rejected missing
            // paths before this runs; record the marker so the digest
            // stays total.
            def_fps.push(format!("M\x1f{}", path.display()));
        }
    }

    // compile_commands.json databases reachable above the scan root
    // (in-root databases are already hashed as scanned files). The
    // probe mirrors `CompileCommandResolver::find_for_file`: eight
    // ancestor levels, `.git` stop.
    let mut cc_fps: Vec<String> = Vec::new();
    for (i, anc) in abs_root.ancestors().enumerate() {
        if i > 8 {
            break;
        }
        if !anc.is_dir() {
            continue;
        }
        for candidate in [
            anc.join("compile_commands.json"),
            anc.join("build").join("compile_commands.json"),
        ] {
            if let Ok(bytes) = fs::read(&candidate) {
                cc_fps.push(format!(
                    "CC\x1f{}\x1f{:016x}",
                    candidate.display(),
                    strata_core::config::fnv1a64(&bytes)
                ));
            }
        }
        if anc.join(".git").exists() {
            break;
        }
    }

    // Dataflow-evidence fingerprint — the pass's only fact-store
    // input, serialized deterministically (BTreeMap order).
    let mut ev = String::new();
    for ((file, func), families) in &evidence.functions {
        ev.push_str(file);
        ev.push('\x1f');
        ev.push_str(func);
        ev.push('\x1f');
        for (fam, n) in families {
            ev.push_str(fam);
            ev.push('=');
            ev.push_str(&n.to_string());
            ev.push(',');
        }
        ev.push('\x1e');
    }
    for (file, families) in &evidence.files {
        ev.push_str(file);
        ev.push('\x1f');
        ev.push('\x1f');
        for (fam, n) in families {
            ev.push_str(fam);
            ev.push('=');
            ev.push_str(&n.to_string());
            ev.push(',');
        }
        ev.push('\x1e');
    }

    let vocab = concept_file::PREDICATE_VOCABULARY_VERSION.to_string();
    let variant_string = variant.to_canonical_string();
    let root_string = root.display().to_string();
    let discovered_prov = discovered
        .as_ref()
        .map(|c| c.provenance_assumption())
        .unwrap_or_default();
    let caller_prov = config
        .map(|c| c.provenance_assumption())
        .unwrap_or_default();
    let mut s = String::with_capacity(8192);
    s.push_str("concepts-input-v1");
    for field in [
        env!("CARGO_PKG_VERSION"),
        vocab.as_str(),
        variant_string.as_str(),
        root_string.as_str(),
        discovered_prov.as_str(),
        caller_prov.as_str(),
    ] {
        s.push('\x1f');
        s.push_str(field);
    }
    for fp in file_fps
        .iter()
        .chain(def_fps.iter())
        .chain(cc_fps.iter())
        .chain(extra_fps.iter())
    {
        s.push('\x1e');
        s.push_str(fp);
    }
    s.push('\x1e');
    s.push_str(&ev);
    Some(format!(
        "{:016x}",
        strata_core::config::fnv1a64(s.as_bytes())
    ))
}

/// Split `excluded_paths` (pass outputs such as the fact database and
/// artifact cache dir) into canonicalized file and directory sets for
/// digest file-set filtering. SQLite `-wal`/`-shm`/`-journal`
/// sidecars of file exclusions are added too — they are database
/// internals that churn on every write while the store is open.
/// Shared by every pass-level input digest (roadmap 4.1).
pub(crate) fn pass_exclusion_sets(excluded_paths: &[PathBuf]) -> (BTreeSet<PathBuf>, Vec<PathBuf>) {
    let canon_excluded = |p: &Path| -> PathBuf {
        p.canonicalize()
            .or_else(|_| std::path::absolute(p))
            .unwrap_or_else(|_| p.to_path_buf())
    };
    let mut excluded_files = BTreeSet::new();
    let mut excluded_dirs = Vec::new();
    for p in excluded_paths {
        if p.is_dir() {
            excluded_dirs.push(canon_excluded(p));
            continue;
        }
        excluded_files.insert(canon_excluded(p));
        for suffix in ["-wal", "-shm", "-journal"] {
            let mut sidecar = p.as_os_str().to_os_string();
            sidecar.push(suffix);
            excluded_files.insert(canon_excluded(Path::new(&sidecar)));
        }
    }
    (excluded_files, excluded_dirs)
}

/// Per-file fingerprints (`path`, language, `generated` flag, content
/// FNV-1a) for every scanned file not under an excluded path, sorted
/// so scan order cannot perturb the digest. Returns `None` on any
/// read failure — callers treat it as a forced miss. Shared by every
/// pass-level input digest (roadmap 4.1).
pub(crate) fn scanned_file_fps(
    repo: &Repository,
    excluded_files: &BTreeSet<PathBuf>,
    excluded_dirs: &[PathBuf],
) -> Option<Vec<String>> {
    let mut file_fps: Vec<String> = repo
        .files
        .par_iter()
        .filter(|file| {
            let canon = file
                .absolute_path
                .canonicalize()
                .unwrap_or_else(|_| file.absolute_path.clone());
            !excluded_files.contains(&canon)
                && !excluded_dirs.iter().any(|dir| canon.starts_with(dir))
        })
        .map(|file| {
            let bytes = fs::read(&file.absolute_path).ok()?;
            let content = strata_core::config::fnv1a64(&bytes);
            Some(format!(
                "{}\x1f{}\x1f{}\x1f{:016x}",
                file.path,
                file.language.name(),
                if file.generated { '1' } else { '0' },
                content
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    file_fps.sort();
    Some(file_fps)
}

/// Human verdict overrides loaded from `concept_override` facts,
/// keyed by `(entity_id, concept)`. When several overrides exist for
/// the same pair the last one in store order wins (i.e. the most
/// recently recorded `strata confirm`).
pub type OverrideMap = BTreeMap<(String, String), (Verdict, Option<String>)>;

/// Collect `concept_override` facts into an [`OverrideMap`].
pub fn overrides_from_facts(facts: &[Fact]) -> OverrideMap {
    let mut out = OverrideMap::new();
    for fact in facts {
        if let Fact::ConceptOverride {
            concept,
            entity_id,
            verdict,
            note,
            ..
        } = fact
        {
            let v = match verdict.as_str() {
                "match" => Verdict::Match,
                "candidate" => Verdict::Candidate,
                "rejected" => Verdict::Rejected,
                _ => continue,
            };
            out.insert((entity_id.clone(), concept.clone()), (v, note.clone()));
        }
    }
    out
}

/// Load all recorded `concept_override` facts from `store`.
pub fn load_overrides(store: &FactStore) -> io::Result<OverrideMap> {
    let facts = store
        .query_by_type("concept_override")
        .map_err(io::Error::other)?;
    Ok(overrides_from_facts(&facts))
}

/// Apply recorded human overrides to live classifications: a
/// classification whose `(entity.id, concept)` has an override gets
/// the asserted verdict plus an evidence note recording the override
/// (and its optional rationale). Confirmations and promotions record
/// the note as `supporting` evidence; downgrades/rejections record it
/// in [`Classification::relation_notes`] instead, since a human
/// dispute is not evidence *for* the classification (AUDIT-CONCEPT-001).
/// This affects display/query results only — inferred
/// `concept_classification` facts are never mutated; overrides stay a
/// separate fact family (2F/F5).
pub fn apply_overrides(classifications: &mut [Classification], overrides: &OverrideMap) {
    fn rank(v: Verdict) -> u8 {
        match v {
            Verdict::Match => 2,
            Verdict::Candidate => 1,
            Verdict::Rejected => 0,
        }
    }
    for c in classifications.iter_mut() {
        let key = (c.entity.id.clone(), c.concept.clone());
        let Some((verdict, note)) = overrides.get(&key) else {
            continue;
        };
        // Disputes are surfaced: when the asserted verdict differs
        // from the inferred one, the evidence note records both so a
        // reader can see the disagreement rather than a silent swap
        // (2F/F5 dispute/reconciliation surfacing).
        let inferred = c.verdict;
        c.verdict = *verdict;
        let mut description = if inferred != *verdict {
            format!("human override (inferred: {})", inferred.as_str())
        } else {
            "human override".to_string()
        };
        if let Some(n) = note {
            description.push_str(&format!(": {n}"));
        }
        if rank(*verdict) < rank(inferred) {
            c.relation_notes.push(description);
        } else {
            c.supporting.push(EvidenceItem {
                description,
                matched: true,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/vertical-slice")
    }

    fn verdict_of<'a>(cs: &'a [Classification], entity_id: &str) -> &'a Classification {
        cs.iter()
            .find(|c| c.entity.id == entity_id)
            .unwrap_or_else(|| panic!("no classification for {entity_id}"))
    }

    #[test]
    fn disable_removes_builtin_and_frees_name_for_override() {
        // 2F/F5: `[concepts] disable` drops builtin definitions before
        // file definitions merge — a file may then redefine the name.
        let defs_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/concept-defs");
        let all = load_definitions(std::slice::from_ref(&defs_dir)).unwrap();
        assert!(all.iter().any(|d| d.name == "data-transformer"));

        // Disabled builtin is gone; unrelated names (builtin or file)
        // are untouched.
        let disabled = vec!["data-transformer".to_string()];
        let defs = load_definitions_filtered(std::slice::from_ref(&defs_dir), &disabled).unwrap();
        assert!(!defs.iter().any(|d| d.name == "data-transformer"));
        assert!(defs.iter().any(|d| d.name == "pipeline-entry"));

        // Disabling a name no definition uses is a no-op.
        let defs = load_definitions_filtered(
            std::slice::from_ref(&defs_dir),
            &["no-such-concept".to_string()],
        )
        .unwrap();
        assert!(defs.iter().any(|d| d.name == "data-transformer"));
    }

    #[test]
    fn disabled_builtin_name_can_be_redefined_by_file() {
        // The override path: disable the builtin, then a file-defined
        // concept with the same name loads without a duplicate error.
        let dir = std::env::temp_dir().join(format!(
            "strata-concepts-override-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("data-transformer.toml"),
            "name = \"data-transformer\"\nversion = 1\napplies_to = [\"file\"]\nmin_supporting = 0\n",
        )
        .unwrap();
        // Without disable: duplicate-name error.
        assert!(load_definitions_filtered(std::slice::from_ref(&dir), &[]).is_err());
        // With disable: the file definition wins.
        let defs = load_definitions_filtered(
            std::slice::from_ref(&dir),
            &["data-transformer".to_string()],
        )
        .unwrap();
        let dt: Vec<_> = defs
            .iter()
            .filter(|d| d.name == "data-transformer")
            .collect();
        assert_eq!(dt.len(), 1);
        assert_eq!(dt[0].version, 1);
        assert_eq!(dt[0].applies_to, vec!["file".to_string()]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn override_dispute_records_inferred_verdict() {
        // 2F/F5 dispute surfacing: an override disagreeing with the
        // inferred verdict names both in the evidence note.
        let mut cs = vec![Classification {
            entity: EntityRef {
                kind: EntityKind::Function,
                id: "function:x.rs::f".to_string(),
                name: "f".to_string(),
            },
            concept: "data-transformer".to_string(),
            concept_version: 3,
            verdict: Verdict::Candidate,
            supporting_hits: 0,
            min_supporting: 0,
            supporting: Vec::new(),
            absent_supporting: Vec::new(),
            counterevidence: Vec::new(),
            absent_required: Vec::new(),
            required: Vec::new(),
            alternatives: Vec::new(),
            relation_notes: Vec::new(),
            provenance: strata_core::fact_store::Provenance::default(),
        }];
        let mut overrides = OverrideMap::new();
        overrides.insert(
            (
                "function:x.rs::f".to_string(),
                "data-transformer".to_string(),
            ),
            (Verdict::Match, Some("reviewed".to_string())),
        );
        apply_overrides(&mut cs, &overrides);
        assert_eq!(cs[0].verdict, Verdict::Match);
        let note = cs[0]
            .supporting
            .iter()
            .find(|e| e.description.contains("human override"))
            .expect("override evidence note");
        assert!(note.description.contains("inferred: candidate"));
        assert!(note.description.contains("reviewed"));
    }

    #[test]
    fn override_downgrade_records_relation_note_not_supporting() {
        // AUDIT-CONCEPT-001: a downgrading override is a dispute, not
        // evidence for the classification — it lands in
        // `relation_notes`, never in `supporting`.
        let mut cs = vec![Classification {
            entity: EntityRef {
                kind: EntityKind::Function,
                id: "function:x.rs::f".to_string(),
                name: "f".to_string(),
            },
            concept: "data-transformer".to_string(),
            concept_version: 3,
            verdict: Verdict::Match,
            supporting_hits: 0,
            min_supporting: 0,
            supporting: Vec::new(),
            absent_supporting: Vec::new(),
            counterevidence: Vec::new(),
            absent_required: Vec::new(),
            required: Vec::new(),
            alternatives: Vec::new(),
            relation_notes: Vec::new(),
            provenance: strata_core::fact_store::Provenance::default(),
        }];
        let mut overrides = OverrideMap::new();
        overrides.insert(
            (
                "function:x.rs::f".to_string(),
                "data-transformer".to_string(),
            ),
            (
                Verdict::Rejected,
                Some("not actually a transform".to_string()),
            ),
        );
        apply_overrides(&mut cs, &overrides);
        assert_eq!(cs[0].verdict, Verdict::Rejected);
        assert!(cs[0].supporting.is_empty());
        let note = cs[0]
            .relation_notes
            .iter()
            .find(|n| n.contains("human override"))
            .expect("override dispute note");
        assert!(note.contains("inferred: match"));
        assert!(note.contains("not actually a transform"));
    }

    #[test]
    fn classifies_fixture_entities() {
        let (cs, _) = classify_repository(
            &fixture(),
            &concepts::builtin_definitions(),
            &DataflowEvidence::default(),
        )
        .unwrap();

        // The Rust transform function is the clearest data transformer.
        let c = verdict_of(&cs, "function:app/src/lib.rs::transform_record");
        assert_eq!(c.verdict, Verdict::Match);
        assert!(!c.supporting.is_empty());

        // The Python report script consumes the transform output.
        let c = verdict_of(&cs, "file:scripts/report.py");
        assert_eq!(c.verdict, Verdict::Match);

        // Its main function inherits file-level doc/pipeline evidence.
        let c = verdict_of(&cs, "function:scripts/report.py::main");
        assert_eq!(c.verdict, Verdict::Match);

        // Pure formatting helper: required evidence but weak support.
        let c = verdict_of(&cs, "function:app/src/format.rs::format_name");
        assert_eq!(c.verdict, Verdict::Candidate);

        // Pipeline glue and data files are rejected.
        for id in [
            "file:app/src/main.rs",
            "function:app/src/main.rs::main",
            "file:data/records.csv",
            "file:Makefile",
        ] {
            let c = verdict_of(&cs, id);
            assert_eq!(c.verdict, Verdict::Rejected, "{id} should be rejected");
        }
    }

    #[test]
    fn evidence_is_explainable() {
        let (cs, _) = classify_repository(
            &fixture(),
            &concepts::builtin_definitions(),
            &DataflowEvidence::default(),
        )
        .unwrap();
        let c = verdict_of(&cs, "function:app/src/lib.rs::transform_record");
        // Required evidence names the matched role predicate.
        assert!(c
            .required
            .iter()
            .any(|e| e.matched && e.description.contains("transform")));
        // Absent supporting evidence is also reported.
        assert!(!c.absent_supporting.is_empty());
        // Provenance carries the concept's assumptions.
        assert!(!c.provenance.assumptions.is_empty());
        assert_eq!(c.provenance.producer, "concept-engine");
    }

    #[test]
    fn stage_evidence_links_report_to_transform() {
        let ctx = load_context(&fixture()).unwrap();
        let profiles = build_profiles(&ctx, &DataflowEvidence::default());
        let report = profiles
            .iter()
            .find(|p| p.entity.id == "file:scripts/report.py")
            .unwrap();
        assert!(report.stages.iter().any(|s| s == "report"));
        assert!(report.depends_on.iter().any(|s| s == "transform"));

        // Rust sources get stage evidence from the canonical Cargo
        // lowering of app/Cargo.toml (2B) even though no Makefile
        // recipe mentions them literally.
        let lib = profiles
            .iter()
            .find(|p| p.entity.id == "file:app/src/lib.rs")
            .unwrap();
        assert!(lib.stages.iter().any(|s| s == "vertical_slice"));
    }

    #[test]
    fn query_navigates_from_concept_to_source() {
        let filter = QueryFilter {
            concept: Some("data-transformer".to_string()),
            verdict: Some(Verdict::Match),
            entity_kind: None,
        };
        let results = query_repository(
            &fixture(),
            &filter,
            &concepts::builtin_definitions(),
            None,
            &DataflowEvidence::default(),
        )
        .unwrap();
        assert_eq!(results.len(), 4);

        let transform = results
            .iter()
            .find(|r| r.classification.entity.id.contains("transform_record"))
            .expect("transform_record hit");
        let loc = transform.location.as_ref().unwrap();
        assert_eq!(loc.file, "app/src/lib.rs");
        assert!(loc.range.is_some());
        // Evidence chain is present on the hit.
        assert!(transform.classification.required.iter().any(|e| e.matched));
        // Source excerpt is available for drill-down.
        assert!(transform.source.contains("split_once"));

        // Kind filter narrows to functions only.
        let filter = QueryFilter {
            concept: Some("data-transformer".to_string()),
            verdict: Some(Verdict::Match),
            entity_kind: Some("function".to_string()),
        };
        let results = query_repository(
            &fixture(),
            &filter,
            &concepts::builtin_definitions(),
            None,
            &DataflowEvidence::default(),
        )
        .unwrap();
        assert_eq!(results.len(), 2);
        assert!(results
            .iter()
            .all(|r| r.classification.entity.kind == EntityKind::Function));
    }

    #[test]
    fn call_graph_evidence_reaches_profiles() {
        let ctx = load_context(&fixture()).unwrap();
        let profiles = build_profiles(&ctx, &DataflowEvidence::default());

        // transform_record calls format_name (resolved crate path).
        let transform = profiles
            .iter()
            .find(|p| p.entity.id == "function:app/src/lib.rs::transform_record")
            .unwrap();
        assert!(transform.calls.iter().any(|c| c == "format_name"));

        // format_name is called by transform_record.
        let format = profiles
            .iter()
            .find(|p| p.entity.id == "function:app/src/format.rs::format_name")
            .unwrap();
        assert!(format.called_by.iter().any(|c| c == "transform_record"));

        // main.rs's calls are all unresolved (external crate) — no evidence.
        let main = profiles
            .iter()
            .find(|p| p.entity.id == "function:app/src/main.rs::main")
            .unwrap();
        assert!(main.calls.is_empty());

        // The containing file aggregates member call evidence.
        let lib = profiles
            .iter()
            .find(|p| p.entity.id == "file:app/src/lib.rs")
            .unwrap();
        assert!(lib.calls.iter().any(|c| c == "format_name"));
    }

    #[test]
    fn python_call_evidence_reaches_profiles() {
        // Mini Python project: main.py calls helpers.fmt via an
        // `import helpers` binding.
        let dir = std::env::temp_dir().join(format!(
            "strata-concepts-py-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("helpers.py"), "def fmt(x):\n    return x\n").unwrap();
        std::fs::write(
            dir.join("main.py"),
            "import helpers\n\ndef main():\n    helpers.fmt(1)\n",
        )
        .unwrap();

        let ctx = load_context(&dir).unwrap();
        let profiles = build_profiles(&ctx, &DataflowEvidence::default());

        let main = profiles
            .iter()
            .find(|p| p.entity.id == "function:main.py::main")
            .expect("main profile");
        assert!(main.calls.iter().any(|c| c == "fmt"));

        let fmt = profiles
            .iter()
            .find(|p| p.entity.id == "function:helpers.py::fmt")
            .expect("fmt profile");
        assert!(fmt.called_by.iter().any(|c| c == "main"));

        // The containing files aggregate member call evidence.
        let main_file = profiles
            .iter()
            .find(|p| p.entity.id == "file:main.py")
            .unwrap();
        assert!(main_file.calls.iter().any(|c| c == "fmt"));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn module_and_class_entities_become_profiles() {
        // 2F/F1: struct/module/class symbols produce module/class
        // entity profiles with canonical ids, alongside functions.
        let dir = std::env::temp_dir().join(format!(
            "strata-concepts-kinds-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("sample.rs"),
            "struct Point { x: i32 }\nmod inner { pub fn f() {} }\nfn top() {}\n",
        )
        .unwrap();
        std::fs::write(dir.join("sample.py"), "class Greeter:\n    pass\n").unwrap();

        let ctx = load_context(&dir).unwrap();
        let profiles = build_profiles(&ctx, &DataflowEvidence::default());

        for id in [
            "class:sample.rs::Point",
            "module:sample.rs::inner",
            "function:sample.rs::top",
            "class:sample.py::Greeter",
        ] {
            assert!(
                profiles.iter().any(|p| p.entity.id == id),
                "missing profile {id}"
            );
        }
        // Impl blocks are not entity kinds.
        assert!(!profiles.iter().any(|p| p.entity.id.contains("::Point")
            && p.entity.kind == EntityKind::Other("impl".to_string())));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn go_call_evidence_reaches_profiles() {
        // go-sample: main.go calls transform.TransformRecord via an
        // import binding; fmt.Println stays unresolved.
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/go-sample");
        let ctx = load_context(&dir).unwrap();
        let profiles = build_profiles(&ctx, &DataflowEvidence::default());

        let main = profiles
            .iter()
            .find(|p| p.entity.id == "function:main.go::main")
            .expect("main profile");
        assert!(main.calls.iter().any(|c| c == "TransformRecord"));
        assert!(main.calls.iter().any(|c| c == "helper"));
        assert!(!main.calls.iter().any(|c| c == "Println"));

        let transform = profiles
            .iter()
            .find(|p| p.entity.id == "function:internal/transform/transform.go::TransformRecord")
            .expect("TransformRecord profile");
        assert!(transform.called_by.iter().any(|c| c == "main"));

        // File-level aggregation picks up member evidence.
        let main_file = profiles
            .iter()
            .find(|p| p.entity.id == "file:main.go")
            .unwrap();
        assert!(main_file.calls.iter().any(|c| c == "TransformRecord"));
    }

    #[test]
    fn python_module_docstring_is_file_doc() {
        let ctx = load_context(&fixture()).unwrap();
        let profiles = build_profiles(&ctx, &DataflowEvidence::default());
        let report = profiles
            .iter()
            .find(|p| p.entity.id == "file:scripts/report.py")
            .unwrap();
        assert!(report.doc.contains("Summarize"));
    }

    #[test]
    fn entity_variants_cover_go_rust_and_c() {
        let dir = std::env::temp_dir().join(format!(
            "strata-concepts-var-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("gated.go"),
            "//go:build linux\n\npackage p\n\nfunc gated() {}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("gated.rs"),
            "#[cfg(unix)]\nfn gated() {}\nfn plain() {}\n",
        )
        .unwrap();
        std::fs::write(dir.join("moduled.rs"), "#![cfg(unix)]\nfn inner() {}\n").unwrap();
        std::fs::write(
            dir.join("gated.c"),
            "#ifdef LINUX\nint gated(void) { return 0; }\n#endif\nint plain(void) { return 1; }\n",
        )
        .unwrap();

        let ctx = load_context(&dir).unwrap();
        let v = entity_variants(&ctx);

        // Go: file-level build variant applies to file and function
        // entities alike.
        assert_eq!(
            v.get("file:gated.go").and_then(|x| x.platform.as_deref()),
            Some("linux")
        );
        assert_eq!(
            v.get("function:gated.go::gated")
                .and_then(|x| x.platform.as_deref()),
            Some("linux")
        );
        // Rust: per-function #[cfg] atoms; ungated entities absent.
        assert!(v
            .get("function:gated.rs::gated")
            .is_some_and(|x| x.features.contains("unix")));
        assert!(!v.contains_key("function:gated.rs::plain"));
        assert!(!v.contains_key("file:gated.rs"));
        // Rust file-level `#![cfg]` tags the file entity (and is also
        // part of each function's variant via the ancestor walk).
        assert!(v
            .get("file:moduled.rs")
            .is_some_and(|x| x.features.contains("unix")));
        assert!(v
            .get("function:moduled.rs::inner")
            .is_some_and(|x| x.features.contains("unix")));
        // C: per-function preprocessor atoms.
        assert!(v
            .get("function:gated.c::gated")
            .is_some_and(|x| x.features.contains("LINUX")));
        assert!(!v.contains_key("function:gated.c::plain"));

        // build_profiles attaches the same variants to EntityProfiles
        // for variant- applicability predicates (2F/F2).
        let profiles = build_profiles(&ctx, &DataflowEvidence::default());
        let gated = profiles
            .iter()
            .find(|p| p.entity.id == "function:gated.rs::gated")
            .unwrap();
        assert!(gated
            .variant
            .as_ref()
            .is_some_and(|x| x.features.contains("unix")));
        let plain = profiles
            .iter()
            .find(|p| p.entity.id == "function:gated.rs::plain")
            .unwrap();
        assert!(plain.variant.is_none());
        let go_gated = profiles
            .iter()
            .find(|p| p.entity.id == "function:gated.go::gated")
            .unwrap();
        assert_eq!(
            go_gated
                .variant
                .as_ref()
                .and_then(|x| x.platform.as_deref()),
            Some("linux")
        );

        // A compile_commands.json entry defining LINUX resolves the
        // atom: the gated function becomes agnostic and drops out of
        // the map entirely.
        std::fs::write(
            dir.join("compile_commands.json"),
            r#"[{"directory": ".", "file": "gated.c",
                 "arguments": ["cc", "-DLINUX", "-c", "gated.c"]}]"#,
        )
        .unwrap();
        let v = entity_variants(&load_context(&dir).unwrap());
        assert!(!v.contains_key("function:gated.c::gated"));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_defined_concept_covers_all_verdicts() {
        // 2F/F3: the pipeline-entry fixture concept exercises positive
        // (Match), ambiguous (Candidate), negative (Rejected via absent
        // required evidence is impossible — required is kind_is — so
        // Rejected comes from counterevidence), and counterexample
        // (a #[test]-annotated main) cases.
        let dir = std::env::temp_dir().join(format!(
            "strata-concepts-verdicts-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        // Counterexample: a test function whose name contains "main"
        // satisfies the required `kind_is` and supporting
        // `name_contains` predicates, but the `def test_` signature
        // triggers counterevidence -> Rejected.
        std::fs::write(dir.join("sample.py"), "def test_main():\n    pass\n").unwrap();
        // Negative: a plain helper with no entry-point or name signal
        // -> Candidate at best (required kind_is still holds), never
        // Match; a non-function entity is not classified at all.
        std::fs::write(dir.join("lib.rs"), "fn helper() {}\npub struct S;\n").unwrap();

        let defs_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/concept-defs");
        let defs = load_definitions(&[defs_dir]).unwrap();
        let (cs, _) = classify_repository(&dir, &defs, &DataflowEvidence::default()).unwrap();

        let counter = cs
            .iter()
            .find(|c| {
                c.concept == "pipeline-entry" && c.entity.id == "function:sample.py::test_main"
            })
            .expect("pipeline-entry classification for sample.py::test_main");
        assert_eq!(counter.verdict, Verdict::Rejected);
        assert!(!counter.counterevidence.is_empty());

        let helper = cs
            .iter()
            .find(|c| c.concept == "pipeline-entry" && c.entity.id == "function:lib.rs::helper")
            .expect("pipeline-entry classification for lib.rs::helper");
        assert_eq!(helper.verdict, Verdict::Candidate);

        // The struct entity is outside `applies_to = ["function"]`.
        assert!(!cs
            .iter()
            .any(|c| c.entity.id == "class:lib.rs::S" && c.concept == "pipeline-entry"));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn semantic_file_artifact_cache_round_trips() {
        // 2E/E6: `--cache` stores the lowered SemanticFile + diagnostics;
        // a second lookup returns identical content from the cache.
        let dir = std::env::temp_dir().join(format!("strata-sem-cache-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sample.py");
        std::fs::write(&file, "def main():\n    return 1\n").unwrap();
        let cache = strata_core::cache::ContentCache::open(&dir).unwrap();

        let (sf1, d1) =
            semantic_file_and_diagnostics_cached(&file, Language::Python, Some(&cache)).unwrap();
        let (sf2, d2) =
            semantic_file_and_diagnostics_cached(&file, Language::Python, Some(&cache)).unwrap();
        assert_eq!(
            serde_json::to_string(&sf1).unwrap(),
            serde_json::to_string(&sf2).unwrap()
        );
        assert_eq!(d1.len(), d2.len());

        // Content change -> different key -> fresh parse (no stale hit).
        std::fs::write(
            &file,
            "def main():\n    return 1\n\ndef extra():\n    pass\n",
        )
        .unwrap();
        let (sf3, _) =
            semantic_file_and_diagnostics_cached(&file, Language::Python, Some(&cache)).unwrap();
        assert_ne!(
            serde_json::to_string(&sf1).unwrap(),
            serde_json::to_string(&sf3).unwrap()
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dataflow_evidence_flows_from_fact_store_to_profiles() {
        // 2F/F2: persisted analysis findings become profile evidence.
        let root = fixture();
        let store = FactStore::open(Path::new(":memory:")).unwrap();
        let prov = |src: &Path| strata_core::fact_store::Provenance {
            source: src.display().to_string(),
            producer: "dead-stores".to_string(),
            ..Default::default()
        };
        store
            .insert(&Fact::DeadStore {
                analysis: "dead-stores".to_string(),
                function: "transform_record".to_string(),
                variable: "tmp".to_string(),
                row: 3,
                col: 4,
                provenance: prov(&root.join("app/src/lib.rs")),
            })
            .unwrap();
        store
            .insert(&Fact::UnusedVariable {
                analysis: "unused-variables".to_string(),
                function: "format_name".to_string(),
                variable: "x".to_string(),
                row: 1,
                col: 2,
                provenance: prov(&root.join("app/src/format.rs")),
            })
            .unwrap();
        // The remaining finding families count too — `null_use` was
        // fetched-but-skipped and `none_use`/`err_use`/
        // `uninitialized_use` were absent from the family list
        // (planning-session defect, 2026-12-19).
        for fact in [
            Fact::NullUse {
                analysis: "null-analysis".to_string(),
                function: "transform_record".to_string(),
                variable: "p".to_string(),
                use_row: 5,
                use_col: 6,
                call_context: vec![],
                provenance: prov(&root.join("app/src/lib.rs")),
            },
            Fact::NoneUse {
                analysis: "option-none-analysis".to_string(),
                function: "transform_record".to_string(),
                variable: "opt".to_string(),
                use_row: 7,
                use_col: 8,
                call_context: vec![],
                provenance: prov(&root.join("app/src/lib.rs")),
            },
            Fact::ErrUse {
                analysis: "result-err-analysis".to_string(),
                function: "transform_record".to_string(),
                variable: "res".to_string(),
                use_row: 9,
                use_col: 10,
                call_context: vec![],
                provenance: prov(&root.join("app/src/lib.rs")),
            },
            Fact::UninitializedUse {
                analysis: "uninitialized-uses".to_string(),
                function: "transform_record".to_string(),
                variable: "u".to_string(),
                use_row: 11,
                use_col: 12,
                definite: true,
                provenance: prov(&root.join("app/src/lib.rs")),
            },
        ] {
            store.insert(&fact).unwrap();
        }
        // A fact sourced outside the repo root is skipped.
        store
            .insert(&Fact::DeadStore {
                analysis: "dead-stores".to_string(),
                function: "elsewhere".to_string(),
                variable: "y".to_string(),
                row: 0,
                col: 0,
                provenance: prov(Path::new("/nonexistent/outside.rs")),
            })
            .unwrap();

        let evidence = load_dataflow_evidence(&store, &root, &Variant::default()).unwrap();
        let key = ("app/src/lib.rs".to_string(), "transform_record".to_string());
        assert_eq!(
            evidence
                .functions
                .get(&key)
                .and_then(|m| m.get("dead_store")),
            Some(&1)
        );
        assert_eq!(
            evidence
                .files
                .get("app/src/lib.rs")
                .and_then(|m| m.get("dead_store")),
            Some(&1)
        );
        assert_eq!(
            evidence
                .functions
                .get(&("app/src/format.rs".to_string(), "format_name".to_string()))
                .and_then(|m| m.get("unused_variable")),
            Some(&1)
        );
        // Every finding family contributes — regression coverage for the
        // fetched-but-skipped `null_use` and the missing
        // `none_use`/`err_use`/`uninitialized_use` families.
        for family in ["null_use", "none_use", "err_use", "uninitialized_use"] {
            assert_eq!(
                evidence.functions.get(&key).and_then(|m| m.get(family)),
                Some(&1),
                "{family} should count for transform_record"
            );
            assert_eq!(
                evidence
                    .files
                    .get("app/src/lib.rs")
                    .and_then(|m| m.get(family)),
                Some(&1),
                "{family} should count for app/src/lib.rs"
            );
        }

        let ctx = load_context(&root).unwrap();
        let profiles = build_profiles(&ctx, &evidence);
        let func = profiles
            .iter()
            .find(|p| p.entity.id == "function:app/src/lib.rs::transform_record")
            .unwrap();
        assert_eq!(func.dataflow.get("dead_store"), Some(&1));
        let file = profiles
            .iter()
            .find(|p| p.entity.id == "file:app/src/lib.rs")
            .unwrap();
        assert_eq!(file.dataflow.get("dead_store"), Some(&1));
        // Functions without findings carry no evidence.
        let other = profiles
            .iter()
            .find(|p| p.entity.id == "function:app/src/main.rs::main")
            .unwrap();
        assert!(other.dataflow.is_empty());

        // A file-defined concept gated on the predicate classifies on it.
        let def = concept_file::parse_text(
            "smelly.toml",
            r##"
name = "has-dead-store"
version = 1
applies_to = ["function"]
min_supporting = 0

[[required]]
op = "dataflow_evidence"
analysis = "dead_store"
min = 1
"##,
        )
        .unwrap();
        let cs = concepts::classify(&[def], &profiles);
        let hit = cs
            .iter()
            .find(|c| c.entity.id == "function:app/src/lib.rs::transform_record")
            .expect("classification for transform_record");
        assert_eq!(hit.verdict, Verdict::Match);
    }
}
