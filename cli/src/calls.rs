//! `strata calls`: call-graph extraction and queries.
//!
//! For `.rs` paths, loads a Rust crate from its root (`lib.rs`/`main.rs`)
//! via `strata_frontends::project::RustProject`. For `.py` paths, loads a
//! Python project from the script's directory via
//! `strata_frontends::python_project::PythonProject`. For `.go` paths,
//! loads the module containing the file via
//! `strata_frontends::go_project::GoProject`. For `.c`/`.h` paths, loads
//! the link cluster and include closure via
//! `strata_frontends::c_project::CProject`. For C++ paths, loads the
//! link cluster and include closure via
//! `strata_frontends::cpp_project::CppProject`. For `.java` paths, loads
//! the package source root via
//! `strata_frontends::java_project::JavaProject`. For
//! `.js`/`.jsx`/`.mjs`/`.cjs`
//! paths, loads the module tree via `strata_frontends::js_project::JsProject`.
//! Prints edges,
//! optionally stores them as `call_edge` facts, and supports
//! `--callers-of` traversal queries.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use rayon::prelude::*;

use strata_core::build::compile_commands;
use strata_core::cache::ContentCache;
use strata_core::config::ProjectConfig;
use strata_core::fact_store::{Certainty, Fact, FactStore, Provenance};
use strata_core::variant::Variant;
use strata_frontends::c_project::CProject;
use strata_frontends::callgraph::CallGraph;
use strata_frontends::cpp_project::CppProject;
use strata_frontends::go_project::GoProject;
use strata_frontends::java_project::JavaProject;
use strata_frontends::js_project::{JsProject, TsProject};
use strata_frontends::project::RustProject;
use strata_frontends::python_project::PythonProject;

/// Assumptions attached to stored Rust call-edge facts.
pub const CALL_GRAPH_ASSUMPTIONS: &[&str] = &[
    "syntax-directed resolution, not type-checked",
    "calls inside closures are attributed to the enclosing function",
    "macro invocations are not recorded as calls",
    "glob imports and `use ... as` aliases are not resolved",
    "method calls on receivers other than `self` are unresolved",
    "enum-variant and tuple-struct constructor calls are unresolved",
];

/// Assumptions attached to stored Python call-edge facts.
pub const PYTHON_CALL_GRAPH_ASSUMPTIONS: &[&str] = &[
    "syntax-directed resolution, not type-checked",
    "the script's directory is treated as a single module namespace",
    "dynamic imports (importlib, __import__) are not resolved",
    "star imports are not expanded",
    "calls on receivers other than self/cls or imported modules are unresolved",
    "class constructors and arbitrary attribute calls are unresolved",
    "calls in class bodies outside methods are not recorded",
];

/// Assumptions attached to stored Go call-edge facts.
pub const GO_CALL_GRAPH_ASSUMPTIONS: &[&str] = &[
    "syntax-directed resolution, not type-checked",
    "each directory is treated as a single package",
    "stdlib and external module imports are not resolved",
    "method calls on variables are unresolved (no type information)",
    "dot and blank imports bind no callable name",
    "function values, builtins, and conversions are unresolved",
];

/// Assumptions attached to stored C call-edge facts.
pub const C_CALL_GRAPH_ASSUMPTIONS: &[&str] = &[
    "syntax-directed resolution, not type-checked",
    "the entry directory's .c files form one link cluster; quoted includes add headers",
    "quoted includes resolve relative to the including file, its ancestors, and ancestor include/ dirs",
    "angle-bracket system includes, #include_next, and preprocessor conditionals are not modeled",
    "receiver/field calls (s.f(), p->f()) and function pointers are unresolved",
    "linkage is not modeled: static functions may resolve across translation units; ambiguous names stay unresolved",
    "compile-command -D/-U defines are applied per file where a compile_commands.json entry exists",
];

/// Assumptions attached to stored C++ call-edge facts.
pub const CPP_CALL_GRAPH_ASSUMPTIONS: &[&str] = &[
    "syntax-directed resolution, not type-checked",
    "the entry directory's .cpp/.cc/.cxx files form one link cluster; quoted includes add headers",
    "function identity is the ::-joined qualified name (container::name); bare callees match leaf names only in visible scopes (global or caller-container prefixes)",
    "quoted includes resolve relative to the including file, its ancestors, and ancestor include/ dirs",
    "angle-bracket system includes, #include_next, and preprocessor conditionals are not modeled",
    "receiver/field calls (s.f(), p->f()), using-directives, ADL, and function pointers are unresolved",
    "linkage is not modeled: static functions may resolve across translation units; ambiguous names stay unresolved",
    "compile-command -D/-U defines are applied per file where a compile_commands.json entry exists",
];

/// Assumptions attached to stored Java call-edge facts.
pub const JAVA_CALL_GRAPH_ASSUMPTIONS: &[&str] = &[
    "syntax-directed resolution, not type-checked",
    "the source root is derived from the entry file's package declaration (Maven/Gradle src layouts)",
    "stdlib/JDK and external (Maven/Gradle) types are not resolved",
    "inheritance, interfaces, and super calls are not modeled",
    "method calls on variables/expressions (list.add(), getX().run()) are unresolved",
    "implicit default constructors and method references (x::y) are unresolved",
    "overloaded methods and constructors share one entity id",
];

/// Assumptions attached to stored TypeScript call-edge facts.
pub const TS_CALL_GRAPH_ASSUMPTIONS: &[&str] = &[
    "syntax-directed resolution, not type-checked",
    "the entry file's directory is the project root; the whole tree is one module namespace",
    "bare specifiers (node_modules, package.json exports/imports) are not resolved",
    "dynamic import() and export = assignments are not modeled",
    "type-only imports/exports and interfaces contribute no call targets",
    "calls on receivers other than this, classes, and imported namespaces are unresolved",
    "constructor (new) calls are recorded but unresolved",
];

/// Assumptions attached to stored JavaScript call-edge facts.
pub const JS_CALL_GRAPH_ASSUMPTIONS: &[&str] = &[
    "syntax-directed resolution, not type-checked",
    "the entry file's directory is the project root; the whole tree is one module namespace",
    "bare specifiers (node_modules, package.json exports/imports) are not resolved",
    "dynamic import() and module.exports/exports.x CommonJS exports are not modeled",
    "calls on receivers other than this, classes, and imported namespaces are unresolved",
    "constructor (new) calls are recorded but unresolved",
    "object-literal methods share the bare method name as their entity",
];

/// Content-cache key for a `strata calls` project graph (roadmap 2.3):
/// FNV-1a over the entry path plus every loader-relevant source file
/// under the project root(s). Roots mirror each loader's discovery
/// scope: Python/JS use the entry directory tree; Go uses the module
/// root (nearest `go.mod` ancestor); Rust uses the crate root (nearest
/// `Cargo.toml` ancestor, else the entry directory); C uses the entry
/// directory plus ancestor directories up to the enclosing `.git`
/// root (quoted includes resolve against ancestor directories).
/// Extension filters match what each loader reads, so unrelated file
/// changes do not invalidate.
pub fn call_graph_cache_key(cache: &ContentCache, path: &Path) -> String {
    let (ext, roots, exts) = call_graph_key_scope(path);
    let mut key = cache.tree_key(&format!("calls:{ext}:{}", path.display()), &roots, exts);
    // Compile-command defines feed C/C++ edge variants; fingerprint the
    // databases `find_for_file` could consult so `--cache` entries
    // invalidate when build flags change.
    if matches!(ext, "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx") {
        key.push_str(&compile_commands_fingerprint(&roots));
    }
    key
}

/// `(ext, roots, exts)` fingerprint scope shared by
/// [`call_graph_cache_key`] and [`concept_call_graph_cache_key`]: the
/// extension tag, the directories the project loader could read, and
/// the source extensions it loads.
pub(crate) fn call_graph_key_scope(path: &Path) -> (&str, Vec<PathBuf>, &'static [&'static str]) {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let parent = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let (roots, exts): (Vec<PathBuf>, &'static [&'static str]) = match ext {
        "py" => (vec![parent], &["py"]),
        "go" => {
            let root = path
                .ancestors()
                .skip(1)
                .find(|a| a.join("go.mod").is_file())
                .map(Path::to_path_buf)
                .unwrap_or(parent);
            (vec![root], &["go"])
        }
        "c" | "h" => (c_project_roots(&parent), &["c", "h"]),
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => (
            c_project_roots(&parent),
            &["c", "h", "cpp", "cc", "cxx", "hpp", "hh", "hxx"],
        ),
        "js" | "jsx" | "mjs" | "cjs" => (vec![parent], &["js", "jsx", "mjs", "cjs"]),
        "ts" | "tsx" | "mts" | "cts" => (vec![parent], &["ts", "tsx", "mts", "cts"]),
        // Java source roots are derived from package declarations and
        // can sit several levels above the entry file; fingerprint the
        // entry directory plus ancestors up to `.git` (bounded), like C.
        "java" => (c_project_roots(&parent), &["java"]),
        _ => {
            let root = path
                .ancestors()
                .skip(1)
                .find(|a| a.join("Cargo.toml").is_file())
                .map(Path::to_path_buf)
                .unwrap_or(parent);
            (vec![root], &["rs"])
        }
    };
    (ext, roots, exts)
}

/// Fingerprint of every `compile_commands.json` a C/C++ project could
/// consult: `<dir>/compile_commands.json` and
/// `<dir>/build/compile_commands.json` under each project root
/// (mirroring `compile_commands::find_for_file`'s probe locations).
pub(crate) fn compile_commands_fingerprint(roots: &[PathBuf]) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for root in roots {
        for candidate in [
            root.join("compile_commands.json"),
            root.join("build").join("compile_commands.json"),
        ] {
            if let Ok(bytes) = std::fs::read(&candidate) {
                candidate.to_string_lossy().hash(&mut h);
                bytes.hash(&mut h);
            }
        }
    }
    format!("|cc={:016x}", h.finish())
}

/// Roots fingerprinted for a C/C++-style project: the entry directory
/// (the link cluster) plus every ancestor directory up to and
/// including the nearest `.git` root — quoted `#include`s resolve
/// relative to including files' ancestors, so headers can live
/// outside the entry tree. Without a `.git` marker, ancestors are
/// capped at eight levels to bound the walk.
fn c_project_roots(entry_dir: &Path) -> Vec<PathBuf> {
    let mut roots = vec![entry_dir.to_path_buf()];
    for (i, anc) in entry_dir.ancestors().enumerate() {
        if i > 8 {
            break;
        }
        if anc != entry_dir {
            roots.push(anc.to_path_buf());
        }
        if anc.join(".git").exists() {
            break;
        }
    }
    roots
}

/// `input_digests` scope for whole-pass analyze call-graph runs
/// (roadmap 4.1 digest-skip extension). `call_edge`/`call_candidate`
/// facts are stored per seed with replace-on-rerun, so the digest is
/// whole-pass: one row keyed by the canonical analysis root records
/// "the call graphs for this root were last stored under these
/// inputs". [`store_call_edges`] deletes the row on every
/// store-backed rewrite so other writers (`strata calls --db`)
/// invalidate correctly.
pub const ANALYZE_DIGEST_SCOPE: &str = "callgraph.analyze";

/// Compute the whole-pass input digest for `analyze --with-callgraph`
/// — the skip check `analyze` runs before paying for per-seed
/// `tree_key` walks, cache deserialization, project loads, and fact
/// rewrites. The digest hashes every input the pass can observe:
///
/// - every scanned file's path, language, `generated` flag, and
///   content bytes (the plain scan `run_callgraph` seeds from), minus
///   `excluded_paths` (the fact store + its SQLite sidecars and the
///   artifact cache dir — pass outputs, not inputs),
/// - every corpus call-graph seed plus its loader scope tag and, for
///   C/C++ seeds, the `compile_commands.json` fingerprint mirroring
///   [`call_graph_cache_key`],
/// - files under each seed's loader scope roots ([`call_graph_key_scope`])
///   that the scan does *not* cover — loaders follow `mod` declarations,
///   package trees, and quoted includes on the raw filesystem and can
///   read gitignored/generated/otherwise-unscanned files. Scanned files
///   are skipped here (already fingerprinted above); everything else
///   matching the scope's extension filter is hashed by content,
/// - the invocation variant, canonical root (`rel_base`, which lands
///   in fact provenance), the discovered + caller project-config
///   provenance fingerprints, and the crate version.
///
/// The artifact cache needs no input: `calls`/`calls-concepts` entries
/// are content-addressed, so hits and misses produce identical graphs.
///
/// Known residual (same boundary [`ContentCache::tree_key`] draws):
/// loader reads outside every scope root — e.g. Rust `#[path]` escapes,
/// cargo registry sources, or manifests above the scan root — are not
/// covered; the digest treats the loader scope roots as the analysis
/// boundary.
///
/// Returns `None` on any read failure — callers treat it as a forced
/// miss so the normal pass reports the error.
pub fn analyze_pass_input_digest(
    root: &Path,
    rel_base: &Path,
    repo: &strata_core::scan::Repository,
    variant: &Variant,
    config: Option<&ProjectConfig>,
    excluded_paths: &[PathBuf],
) -> Option<String> {
    let discovered = ProjectConfig::discover(root).ok().flatten();
    let (excluded_files, excluded_dirs) = crate::concepts::pass_exclusion_sets(excluded_paths);
    let file_fps = crate::concepts::scanned_file_fps(repo, &excluded_files, &excluded_dirs)?;

    // Canonical-form absolute paths of scanned files: loader-scope
    // files already fingerprinted above are not re-read. Walked paths
    // are built from canonicalized scope roots and the scanner
    // canonicalizes its root, so the forms match without per-file
    // canonicalization; any mismatch only over-hashes (conservative).
    let scanned: BTreeSet<PathBuf> = repo.files.iter().map(|f| f.absolute_path.clone()).collect();

    let mut seed_fps: Vec<String> = Vec::new();
    // (canonical scope root, extension filter) pairs deduplicated
    // across seeds — Rust seeds typically share one crate root.
    let mut scope_roots: BTreeMap<PathBuf, BTreeSet<&'static str>> = BTreeMap::new();
    for seed in crate::corpus::callgraph_seeds(&repo.files) {
        let (ext, roots, exts) = call_graph_key_scope(&seed);
        let mut seed_fp = format!("S\x1f{}\x1f{}", seed.display(), ext);
        if matches!(ext, "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx") {
            seed_fp.push_str(&compile_commands_fingerprint(&roots));
        }
        seed_fps.push(seed_fp);
        for scope_root in roots {
            let canon_root = scope_root
                .canonicalize()
                .unwrap_or_else(|_| scope_root.clone());
            scope_roots
                .entry(canon_root)
                .or_default()
                .extend(exts.iter().copied());
        }
    }
    seed_fps.sort();

    // Non-scanned files under the loader scopes, hashed by content.
    let mut extra_paths: BTreeSet<PathBuf> = BTreeSet::new();
    for (scope_root, exts) in &scope_roots {
        let exts: Vec<&str> = exts.iter().copied().collect();
        let mut files = Vec::new();
        collect_loader_files(scope_root, &exts, &mut files);
        for path in files {
            if !scanned.contains(&path) {
                extra_paths.insert(path);
            }
        }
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

    let vocab = env!("CARGO_PKG_VERSION");
    let variant_string = variant.to_canonical_string();
    let root_string = root.display().to_string();
    let rel_base_string = rel_base.display().to_string();
    let discovered_prov = discovered
        .as_ref()
        .map(|c| c.provenance_assumption())
        .unwrap_or_default();
    let caller_prov = config
        .map(|c| c.provenance_assumption())
        .unwrap_or_default();
    let mut s = String::with_capacity(8192);
    s.push_str("callgraph-input-v1");
    for field in [
        vocab,
        variant_string.as_str(),
        root_string.as_str(),
        rel_base_string.as_str(),
        discovered_prov.as_str(),
        caller_prov.as_str(),
    ] {
        s.push('\x1f');
        s.push_str(field);
    }
    for fp in file_fps
        .iter()
        .chain(seed_fps.iter())
        .chain(extra_fps.iter())
    {
        s.push('\x1e');
        s.push_str(fp);
    }
    Some(format!(
        "{:016x}",
        strata_core::config::fnv1a64(s.as_bytes())
    ))
}

/// Recursively collect regular files under `dir` whose extension is
/// in `exts` (`exts` empty matches all files), pruning hidden
/// directories and [`strata_core::cache::SKIP_DIRS`] — the same walk
/// [`ContentCache::tree_key`] performs. Shared by the pass-level
/// input digests to fingerprint loader-scope files the repository
/// scan does not cover (roadmap 4.1).
pub(crate) fn collect_loader_files(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with('.') && !strata_core::cache::SKIP_DIRS.contains(&name.as_ref()) {
                collect_loader_files(&path, exts, out);
            }
        } else if ft.is_file()
            && (exts.is_empty()
                || path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| exts.contains(&e)))
        {
            out.push(path);
        }
    }
}

/// Build the call graph for `path`, consulting `cache` first and
/// storing the result on a miss. Cache failures are non-fatal: a
/// corrupt or unwritable entry falls back to a fresh build.
pub fn cached_call_graph(cache: &ContentCache, path: &Path) -> std::io::Result<CallGraph> {
    let key = call_graph_cache_key(cache, path);
    if let Some(graph) = cache.get_entry::<CallGraph>("calls", &key) {
        return Ok(graph);
    }
    let graph = build_call_graph(path)?;
    if let Err(e) = cache.put_entry("calls", &key, &graph) {
        eprintln!("warning: call-graph cache write failed: {e}");
    }
    Ok(graph)
}

/// Concepts-style project call graph plus the Java source root the
/// concepts evidence pass needs for seed dedup (`.java` seeds only).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ConceptCallGraph {
    /// The project call graph (never compile-command-define aware).
    pub graph: CallGraph,
    /// `JavaProject::src_root` for `.java` seeds, `None` otherwise.
    pub java_src_root: Option<PathBuf>,
}

/// Cache key for a concepts-style project graph (roadmap 4.1): same
/// fingerprint scope as [`call_graph_cache_key`] but under a
/// `calls-concepts:` seed, so entries never collide with `strata
/// calls --cache` graphs — those may carry compile-command defines
/// for C/C++ while concepts evidence always uses plain `call_graph()`.
pub fn concept_call_graph_cache_key(cache: &ContentCache, path: &Path) -> String {
    let (ext, roots, exts) = call_graph_key_scope(path);
    cache.tree_key(
        &format!("calls-concepts:{ext}:{}", path.display()),
        &roots,
        exts,
    )
}

/// Build the concepts-style call graph for `path`: the same project
/// loaders as [`build_call_graph`] but C/C++ graphs never apply
/// compile-command defines (concepts call evidence consumes
/// `call_graph()`, matching the pre-cache behavior). Returns the
/// graph plus the Java source root for `.java` seeds.
pub fn build_concept_call_graph(path: &Path) -> std::io::Result<ConceptCallGraph> {
    let plain = |project_graph: CallGraph| ConceptCallGraph {
        graph: project_graph,
        java_src_root: None,
    };
    match path.extension().and_then(|e| e.to_str()) {
        Some("py") => PythonProject::load(path).map(|p| plain(p.call_graph())),
        Some("go") => GoProject::load(path).map(|p| plain(p.call_graph())),
        Some("c") | Some("h") => CProject::load(path).map(|p| plain(p.call_graph())),
        Some("cpp") | Some("cc") | Some("cxx") | Some("hpp") | Some("hh") | Some("hxx") => {
            CppProject::load(path).map(|p| plain(p.call_graph()))
        }
        Some("js") | Some("jsx") | Some("mjs") | Some("cjs") => {
            JsProject::load(path).map(|p| plain(p.call_graph()))
        }
        Some("ts") | Some("tsx") | Some("mts") | Some("cts") => {
            TsProject::load(path).map(|p| plain(p.call_graph()))
        }
        Some("java") => {
            let project = JavaProject::load(path)?;
            let src_root = project.src_root.clone();
            Ok(ConceptCallGraph {
                graph: project.call_graph(),
                java_src_root: Some(src_root),
            })
        }
        _ => RustProject::load(path).map(|p| plain(p.call_graph())),
    }
}

/// [`build_concept_call_graph`] with optional content caching under
/// the `calls` artifact kind. Cache failures are non-fatal: a corrupt
/// or unwritable entry falls back to a fresh build.
pub fn cached_concept_call_graph(
    cache: Option<&ContentCache>,
    path: &Path,
) -> std::io::Result<ConceptCallGraph> {
    let Some(cache) = cache else {
        return build_concept_call_graph(path);
    };
    let key = concept_call_graph_cache_key(cache, path);
    if let Some(graph) = cache.get_entry::<ConceptCallGraph>("calls", &key) {
        return Ok(graph);
    }
    let graph = build_concept_call_graph(path)?;
    if let Err(e) = cache.put_entry("calls", &key, &graph) {
        eprintln!("warning: call-graph cache write failed: {e}");
    }
    Ok(graph)
}

/// Load a crate, Go package, Python project, or JavaScript project and
/// build its call graph.
pub fn build_call_graph(root: &Path) -> std::io::Result<CallGraph> {
    match root.extension().and_then(|e| e.to_str()) {
        Some("py") => PythonProject::load(root).map(|p| p.call_graph()),
        Some("go") => GoProject::load(root).map(|p| p.call_graph()),
        Some("c") | Some("h") => {
            let project = CProject::load(root)?;
            let defines = compile_defines(project.files.keys());
            Ok(if defines.is_empty() {
                project.call_graph()
            } else {
                project.call_graph_with_defines(&defines)
            })
        }
        Some("cpp") | Some("cc") | Some("cxx") | Some("hpp") | Some("hh") | Some("hxx") => {
            let project = CppProject::load(root)?;
            let defines = compile_defines(project.files.keys());
            Ok(if defines.is_empty() {
                project.call_graph()
            } else {
                project.call_graph_with_defines(&defines)
            })
        }
        Some("js") | Some("jsx") | Some("mjs") | Some("cjs") => {
            JsProject::load(root).map(|p| p.call_graph())
        }
        Some("ts") | Some("tsx") | Some("mts") | Some("cts") => {
            TsProject::load(root).map(|p| p.call_graph())
        }
        Some("java") => JavaProject::load(root).map(|p| p.call_graph()),
        _ => RustProject::load(root).map(|p| p.call_graph()),
    }
}

/// Per-file compile-command macro sets for C/C++ call graphs: each
/// loaded file's `compile_commands.json` entry contributes its
/// `defined_macros()`; files without an entry (or with an empty define
/// set, which is variant-equivalent) are absent from the map.
fn compile_defines<'a>(
    files: impl Iterator<Item = &'a PathBuf>,
) -> BTreeMap<PathBuf, BTreeSet<String>> {
    files
        .filter_map(|p| {
            compile_commands::find_for_file(p).map(|(_, e)| (p.clone(), e.defined_macros()))
        })
        .filter(|(_, set)| !set.is_empty())
        .collect()
}

/// Producer name and assumption set for `call_edge` facts built from
/// `path`, keyed on file extension (same mapping the `strata calls`
/// command arm uses).
pub fn call_graph_producer(path: &Path) -> (&'static str, &'static [&'static str]) {
    match path.extension().and_then(|e| e.to_str()) {
        Some("py") => ("python-call-graph", PYTHON_CALL_GRAPH_ASSUMPTIONS),
        Some("go") => ("go-call-graph", GO_CALL_GRAPH_ASSUMPTIONS),
        Some("c") | Some("h") => ("c-call-graph", C_CALL_GRAPH_ASSUMPTIONS),
        Some("cpp") | Some("cc") | Some("cxx") | Some("hpp") | Some("hh") | Some("hxx") => {
            ("cpp-call-graph", CPP_CALL_GRAPH_ASSUMPTIONS)
        }
        Some("js") | Some("jsx") | Some("mjs") | Some("cjs") => {
            ("js-call-graph", JS_CALL_GRAPH_ASSUMPTIONS)
        }
        Some("ts") | Some("tsx") | Some("mts") | Some("cts") => {
            ("ts-call-graph", TS_CALL_GRAPH_ASSUMPTIONS)
        }
        Some("java") => ("java-call-graph", JAVA_CALL_GRAPH_ASSUMPTIONS),
        _ => ("rust-call-graph", CALL_GRAPH_ASSUMPTIONS),
    }
}

/// Store every call edge as a `call_edge` fact. Each edge's derived
/// `variant` (e.g. merged Go file build constraints) is conjoined with
/// the invocation `variant`; edges whose constraints conflict with the
/// invocation are skipped. When `config` is present, its path and
/// content fingerprint are recorded in each fact's provenance
/// assumptions.
///
/// Storing is replace-on-rerun (roadmap 2.3 incremental invalidation):
/// prior `call_edge` facts for the same producer and root are deleted
/// first, so re-running `strata calls --db` does not accumulate
/// duplicates.
///
/// `rel_base` is the directory entity ids are relativized against
/// before storage: project loaders canonicalize file paths, so raw
/// edge endpoints embed absolute paths, while `strata entities` /
/// `strata concepts` emit ids relative to the analysis root.
/// Relativizing keeps `call_edge` endpoints joinable with the other
/// fact families (`callers`/`callees`/`reach`, `facts --function`,
/// future query consumers) and keeps fact stores portable. Pass the
/// canonicalized analysis root (for `strata analyze`) or the
/// canonicalized working directory (for `strata calls`); endpoints
/// outside the base keep their absolute ids.
#[allow(clippy::too_many_arguments)]
pub fn store_call_edges(
    store: &FactStore,
    root: &Path,
    rel_base: &Path,
    graph: &CallGraph,
    producer: &str,
    assumptions: &[&str],
    variant: &Variant,
    config: Option<&ProjectConfig>,
) -> Result<(), rusqlite::Error> {
    // One transaction per call graph collapses the per-edge
    // autocommits into a single commit (roadmap 4.1).
    store.transact(|_| {
        store_call_edges_inner(
            store,
            root,
            rel_base,
            graph,
            producer,
            assumptions,
            variant,
            config,
        )
    })?
}

#[allow(clippy::too_many_arguments)]
fn store_call_edges_inner(
    store: &FactStore,
    root: &Path,
    rel_base: &Path,
    graph: &CallGraph,
    producer: &str,
    assumptions: &[&str],
    variant: &Variant,
    config: Option<&ProjectConfig>,
) -> Result<(), rusqlite::Error> {
    store.delete_for_source(producer, &root.display().to_string())?;
    // Any store-backed call-edge rewrite invalidates the analyze
    // whole-pass input digest (roadmap 4.1): `analyze` re-records it
    // after `run_callgraph`. The whole scope is cleared — not just
    // the `rel_base` key — because `strata calls --db` rewrites the
    // same per-seed fact rows from any working directory, and a
    // surviving row could otherwise justify skipping over facts this
    // command just rewrote under different provenance.
    store.clear_input_digests(ANALYZE_DIGEST_SCOPE)?;
    let mut all_assumptions: Vec<String> = assumptions.iter().map(|s| s.to_string()).collect();
    if let Some(cfg) = config {
        all_assumptions.push(cfg.provenance_assumption());
    }
    let provenance = Provenance {
        source: root.display().to_string(),
        producer: producer.to_string(),
        configuration: None,
        assumptions: all_assumptions,
        certainty: Certainty::Likely,
        ..Default::default()
    };
    for edge in &graph.edges {
        let Some(edge_variant) = variant.merge(&edge.variant) else {
            continue;
        };
        let rel = |id: &str| strata_core::entity::relativize_entity_id(id, rel_base);
        let callee = edge.callee.as_deref().map(rel);
        store.insert_with_variant(
            &Fact::CallEdge {
                caller: rel(&edge.caller),
                callee_text: edge.callee_text.clone(),
                callee,
                row: edge.row,
                col: edge.col,
                provenance: provenance.clone(),
            },
            &edge_variant,
        )?;
        // Unresolved-target candidates persist as separate
        // `call_candidate` facts (2E/E2): name-match hints, never
        // resolutions. They share the edge's variant since they are
        // derived from the same call site.
        for candidate in &edge.candidates {
            store.insert_with_variant(
                &Fact::CallCandidate {
                    caller: rel(&edge.caller),
                    callee_text: edge.callee_text.clone(),
                    candidate: rel(candidate),
                    row: edge.row,
                    col: edge.col,
                    provenance: provenance.clone(),
                },
                &edge_variant,
            )?;
        }
    }
    Ok(())
}

/// Print `call_edge` facts returned by [`FactStore::callers_of`] or
/// [`FactStore::callees_of`] for the `strata callers`/`strata callees`
/// commands. `callers` selects the "who calls entity" direction.
pub fn print_stored_call_edges(entity: &str, edges: &[Fact], callers: bool) {
    use strata_core::fact_store::Fact;
    let mut lines = Vec::new();
    for fact in edges {
        if let Fact::CallEdge {
            caller,
            callee_text,
            callee,
            row,
            col,
            provenance,
        } = fact
        {
            let pos = format!("{}:{}:{}", provenance.source, row + 1, col + 1);
            if callers {
                lines.push(format!("  {caller}  (calls {callee_text} at {pos})"));
            } else {
                let target = callee.as_deref().unwrap_or(callee_text);
                let marker = if callee.is_some() {
                    ""
                } else {
                    " (unresolved)"
                };
                lines.push(format!("  {caller} -> {target}{marker}  (at {pos})"));
            }
        }
    }
    if lines.is_empty() {
        if callers {
            println!("no resolved callers of {entity}");
        } else {
            println!("no stored call edges from {entity}");
        }
    } else {
        if callers {
            println!("{} caller(s) of {entity}:", lines.len());
        } else {
            println!("{} callee(s) of {entity}:", lines.len());
        }
        for line in lines {
            println!("{line}");
        }
    }
}

/// Print the call graph. When `callers_of` is set, print only the
/// resolved callers of that entity instead.
pub fn print_call_graph(root: &Path, graph: &CallGraph, callers_of: Option<&str>) {
    if let Some(target) = callers_of {
        let callers = graph.callers_of(target);
        if callers.is_empty() {
            println!("no resolved callers of {target}");
        } else {
            println!("{} caller(s) of {target}:", callers.len());
            for e in callers {
                println!(
                    "  {}  (calls {} at {}:{})",
                    e.caller,
                    e.callee_text,
                    e.row + 1,
                    e.col + 1
                );
            }
        }
        return;
    }

    let resolved = graph.resolved().count();
    let unresolved = graph.unresolved().count();
    println!("call graph for {}", root.display());
    println!(
        "{} functions, {} call sites ({resolved} resolved, {unresolved} unresolved)",
        graph.functions.len(),
        graph.edges.len()
    );
    for e in &graph.edges {
        match &e.callee {
            Some(callee) => println!(
                "  {} -> {}  ({} at {}:{})",
                e.caller,
                callee,
                e.callee_text,
                e.caller_file.display(),
                e.row + 1
            ),
            None => println!(
                "  {} -> ?{}  (unresolved at {}:{})",
                e.caller,
                e.callee_text,
                e.caller_file.display(),
                e.row + 1
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::cache::ContentCache;

    fn temp_project(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("strata-calls-cache-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn cache_key_tracks_project_files() {
        let dir = temp_project("key");
        let script = dir.join("main.py");
        std::fs::write(&script, "def f():\n    g()\n").unwrap();
        std::fs::write(dir.join("mod.py"), "def g():\n    pass\n").unwrap();

        let cache_dir = dir.join("cache");
        let cache = ContentCache::open(&cache_dir).unwrap();
        // A second cache instance sees content changes (the tree-key
        // memo is per instance, matching one command invocation).
        let key1 = call_graph_cache_key(&cache, &script);
        assert_eq!(call_graph_cache_key(&cache, &script), key1);

        // Editing a project file changes the key.
        std::fs::write(dir.join("mod.py"), "def g():\n    return 1\n").unwrap();
        let fresh = ContentCache::open(&cache_dir).unwrap();
        assert_ne!(call_graph_cache_key(&fresh, &script), key1);

        // Non-source files are filtered out.
        let key2 = call_graph_cache_key(&fresh, &script);
        std::fs::write(dir.join("notes.txt"), "hello").unwrap();
        let fresh2 = ContentCache::open(&cache_dir).unwrap();
        assert_eq!(call_graph_cache_key(&fresh2, &script), key2);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn cached_call_graph_roundtrip() {
        let dir = temp_project("rt");
        let script = dir.join("main.py");
        std::fs::write(&script, "def f():\n    g()\n").unwrap();
        std::fs::write(dir.join("mod.py"), "def g():\n    pass\n").unwrap();

        let cache_dir = dir.join("cache");
        let cache = ContentCache::open(&cache_dir).unwrap();
        let fresh = build_call_graph(&script).unwrap();
        let cached = cached_call_graph(&cache, &script).unwrap();
        assert_eq!(fresh.edges.len(), cached.edges.len());
        assert!(!cached.edges.is_empty());
        // Second call is a cache hit and yields the same graph.
        let again = cached_call_graph(&cache, &script).unwrap();
        assert_eq!(cached.edges.len(), again.edges.len());

        std::fs::remove_dir_all(&dir).ok();
    }
}
