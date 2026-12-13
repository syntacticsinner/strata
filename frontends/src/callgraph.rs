//! Crate-level call-graph extraction (roadmap item 1.6, call half).
//!
//! [`RustFile::call_sites`](crate::rust::RustFile::call_sites) finds call
//! expressions per function; this module resolves them against the
//! [`RustProject`] module tree and `use` imports to produce a
//! [`CallGraph`] of function-entity edges.
//!
//! # Resolution rules (syntax-directed, not type-checked)
//!
//! - `name(...)`: resolves to a same-file free function, else to a
//!   function imported by a `use` declaration in the calling file.
//! - `a::b::name(...)`: resolved like a `use` path (`crate::`, `self::`,
//!   `super::`, crate-relative plain paths). Only resolutions to
//!   `function` symbols produce edges.
//! - `Type::name(...)`: resolves when `Type` is an impl self-type in the
//!   calling file and `name` is one of its methods.
//! - `self.name(...)`: resolves to a method of the caller's own impl
//!   type in the same file.
//! - `use path as alias` function imports resolve under their alias;
//!   `use module::*` glob imports bind the module's free functions.
//! - Everything else — external crates (`io::stdin()`, `use std::io::*`),
//!   receivers other than `self`, module aliases, and macro invocations —
//!   is recorded as an unresolved call site.
//!
//! Function entities are named `name` for free functions and
//! `SelfType::name` for impl methods; entity ids are the canonical
//! `function:{file}::{entity}` form from `core::entity`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use strata_core::variant::Variant;

use crate::model::SymbolKind;
use crate::project::RustProject;
use crate::rust::{Callee, RustFile, TextRange};

/// A resolved or unresolved call site in the crate.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CallEdge {
    /// Caller entity id: `function:{file}::{name}` or
    /// `function:{file}::{Type}::{method}` (canonical form per
    /// `core::entity`).
    pub caller: String,
    pub caller_file: PathBuf,
    /// Callee as written at the call site (e.g. `crate::format::format_name`).
    pub callee_text: String,
    /// Resolved callee entity id, or `None` when unresolved.
    pub callee: Option<String>,
    /// File containing the resolved callee, when resolved.
    pub callee_file: Option<PathBuf>,
    /// Call-site position (zero-based row/col of the call expression).
    pub row: usize,
    pub col: usize,
    /// For unresolved edges (`callee: None`): entity ids of same-named
    /// functions in the project — low-confidence target candidates for
    /// consumers doing name-based disambiguation (roadmap 2A/A4).
    /// Populated by [`CallGraph::attach_unresolved_candidates`]; empty
    /// for resolved edges and when no name matches exist.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
    /// Configuration constraints under which this edge holds, derived
    /// from the caller's and (when resolved) callee's build
    /// constraints: Rust edges merge the endpoint functions' `#[cfg]`
    /// variants, Go edges merge the endpoint files' `//go:build`/
    /// filename variants, and C edges merge the endpoint functions'
    /// preprocessor-conditional variants. Python edges remain agnostic.
    /// Conflicting endpoint constraints yield an unsatisfiable atom.
    pub variant: Variant,
}

impl CallEdge {
    /// Entity portion of the caller id (`name` or `Type::method`).
    pub fn caller_entity(&self) -> Option<&str> {
        strata_core::entity::entity_qualifier(&self.caller, &self.caller_file)
    }

    /// Entity portion of the resolved callee id, when resolved.
    pub fn callee_entity(&self) -> Option<&str> {
        let file = self.callee_file.as_ref()?;
        self.callee
            .as_deref()
            .and_then(|c| strata_core::entity::entity_qualifier(c, file))
    }
}

/// The crate call graph: all function entities plus one edge per call
/// site. Edges with `callee: None` are unresolved (external, method on
/// an unknown receiver, or unresolvable path).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CallGraph {
    /// All known function entity ids.
    pub functions: BTreeSet<String>,
    /// Call edges in deterministic order (file order, then source order).
    pub edges: Vec<CallEdge>,
}

impl CallGraph {
    /// Edges whose callee resolved to a known function.
    pub fn resolved(&self) -> impl Iterator<Item = &CallEdge> {
        self.edges.iter().filter(|e| e.callee.is_some())
    }

    /// Call sites that could not be resolved to a crate function.
    pub fn unresolved(&self) -> impl Iterator<Item = &CallEdge> {
        self.edges.iter().filter(|e| e.callee.is_none())
    }

    /// All callers of a function entity. `callee` may be a full entity
    /// id (`function:{file}::{entity}`) or an entity suffix (`name`,
    /// `Type::method`) matched against the id's `::{suffix}` tail.
    pub fn callers_of(&self, callee: &str) -> Vec<&CallEdge> {
        let suffix = format!("::{callee}");
        self.edges
            .iter()
            .filter(|e| {
                e.callee
                    .as_deref()
                    .is_some_and(|c| c == callee || c.ends_with(&suffix))
            })
            .collect()
    }

    /// Populate [`CallEdge::candidates`] on every unresolved edge:
    /// function entities whose leaf name matches the callee text's last
    /// `::`/`.` segment, capped at [`MAX_UNRESOLVED_CANDIDATES`] in
    /// sorted order. This is a name-match heuristic only — candidates
    /// are hints for consumers, never resolutions.
    pub fn attach_unresolved_candidates(&mut self) {
        // Leaf name -> entity ids, from `function:{file}::{qualified}`
        // ids. Paths cannot contain `::` (see `core::entity`), so the
        // leaf is the text after the last `::`.
        let mut by_leaf: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for id in &self.functions {
            if let Some(leaf) = id.rsplit("::").next() {
                if !leaf.is_empty() {
                    by_leaf
                        .entry(leaf.to_string())
                        .or_default()
                        .push(id.clone());
                }
            }
        }
        for edge in &mut self.edges {
            if edge.callee.is_some() {
                continue;
            }
            let leaf = edge.callee_text.rsplit([':', '.']).next().unwrap_or("");
            if let Some(ids) = by_leaf.get(leaf) {
                edge.candidates = ids
                    .iter()
                    .take(MAX_UNRESOLVED_CANDIDATES)
                    .cloned()
                    .collect();
            }
        }
    }
}

/// Cap on target candidates recorded per unresolved call edge.
pub const MAX_UNRESOLVED_CANDIDATES: usize = 8;

/// A function (free or method) known within one file.
pub(crate) struct FuncInfo {
    pub(crate) name: String,
    /// `name` for free functions, `SelfType::name` for impl methods.
    pub(crate) entity: String,
    pub(crate) range: TextRange,
    pub(crate) impl_type: Option<String>,
}

impl RustProject {
    /// Build the crate call graph: resolve every call site in every
    /// loaded file against the module tree and `use` imports.
    pub fn call_graph(&self) -> CallGraph {
        let mut graph = CallGraph::default();
        let mut imports: BTreeMap<PathBuf, BTreeMap<String, (PathBuf, String)>> = BTreeMap::new();
        // Per-file function tables computed once: `file_functions`
        // walks symbols and impl ranges, and resolution queries it per
        // call edge — recomputing it made edge resolution quadratic in
        // crate size (roadmap 4.1).
        let funcs_map: BTreeMap<PathBuf, Vec<FuncInfo>> = self
            .files
            .iter()
            .map(|(path, file)| (path.clone(), file_functions(file)))
            .collect();

        for (path, file) in &self.files {
            for f in &funcs_map[path.as_path()] {
                graph.functions.insert(entity_id(path, &f.entity));
            }
            // Local name -> (file, entity) for `use`-imported functions.
            let mut map = BTreeMap::new();
            for sym in file.symbols() {
                if sym.kind != SymbolKind::Use {
                    continue;
                }
                for single in crate::project::split_use_paths(&sym.name) {
                    let single = single.trim();
                    if let Some(base) = single.strip_suffix("::*") {
                        self.import_glob(path, base, &mut map, &funcs_map);
                        continue;
                    }
                    for r in self.resolve_use(path, single) {
                        if r.symbol_kind == Some(SymbolKind::Function) {
                            if let Some(name) = &r.symbol {
                                // `use path as alias` binds the alias; `as _`
                                // imports are unnameable and skipped.
                                let local = match &r.alias {
                                    Some(a) if a == "_" => continue,
                                    Some(a) => a.clone(),
                                    None => name.clone(),
                                };
                                if let Some(entity) = function_entity(&funcs_map, &r.file, name) {
                                    map.insert(local, (r.file.clone(), entity));
                                }
                            }
                        }
                    }
                }
            }
            imports.insert(path.clone(), map);
        }

        let empty_imports = BTreeMap::new();
        for (path, file) in &self.files {
            let funcs = &funcs_map[path.as_path()];
            let file_imports = imports.get(path).unwrap_or(&empty_imports);
            for fc in file.call_sites() {
                let Some(caller) = funcs
                    .iter()
                    .find(|f| f.name == fc.name && f.range == fc.range)
                else {
                    continue;
                };
                let caller_id = entity_id(path, &caller.entity);
                for site in &fc.calls {
                    let callee_text = callee_text(&site.callee);
                    let resolved = match &site.callee {
                        Callee::Path(p) => self.resolve_path_callee(
                            path,
                            funcs,
                            file_imports,
                            &strip_generics(p),
                            &funcs_map,
                        ),
                        Callee::Method { receiver, name } => {
                            if receiver == "self" {
                                self.resolve_self_method(path, funcs, caller, name)
                            } else {
                                None
                            }
                        }
                    };
                    let (callee, callee_file, callee_entity) = match resolved {
                        Some((file, entity)) => {
                            (Some(entity_id(&file, &entity)), Some(file), Some(entity))
                        }
                        None => (None, None, None),
                    };
                    // An edge holds only where both endpoint functions
                    // are compiled; unresolved edges depend on the
                    // caller alone.
                    let caller_variant = file
                        .function_node(&caller.range)
                        .map(|n| crate::rust::cfg::function_variant(file, &n))
                        .unwrap_or_default();
                    let callee_variant = match (&callee_file, &callee_entity) {
                        (Some(cf), Some(ce)) => entity_variant(&self.files, &funcs_map, cf, ce),
                        _ => Variant::agnostic(),
                    };
                    let edge_variant = caller_variant
                        .merge(&callee_variant)
                        .unwrap_or_else(|| Variant::agnostic().with_feature("cfg:unsatisfiable"));
                    graph.edges.push(CallEdge {
                        caller: caller_id.clone(),
                        caller_file: path.clone(),
                        callee_text,
                        callee,
                        callee_file,
                        row: site.range.start_row,
                        col: site.range.start_col,
                        variant: edge_variant,
                        candidates: Vec::new(),
                    });
                }
            }
        }
        graph.attach_unresolved_candidates();
        graph
    }

    /// Resolve a path callee (`name`, `a::b::name`, `Type::name`,
    /// `self::name`, ...) to a function entity id.
    fn resolve_path_callee(
        &self,
        from_file: &Path,
        funcs: &[FuncInfo],
        imports: &BTreeMap<String, (PathBuf, String)>,
        path: &str,
        funcs_map: &BTreeMap<PathBuf, Vec<FuncInfo>>,
    ) -> Option<(PathBuf, String)> {
        let segments: Vec<&str> = path.split("::").filter(|s| !s.is_empty()).collect();
        if segments.is_empty() {
            return None;
        }

        if segments.len() == 1 {
            let name = segments[0];
            // Same-file free function first (methods are not callable
            // unqualified), then `use` imports.
            if let Some(f) = funcs
                .iter()
                .find(|f| f.name == name && f.impl_type.is_none())
            {
                return Some((from_file.to_path_buf(), f.entity.clone()));
            }
            return imports.get(name).cloned();
        }

        // `Type::method(...)` associated-function call.
        if segments.len() == 2 {
            if let Some(f) = funcs
                .iter()
                .find(|f| f.impl_type.as_deref() == Some(segments[0]) && f.name == segments[1])
            {
                return Some((from_file.to_path_buf(), f.entity.clone()));
            }
        }

        // General path: reuse `use`-path resolution.
        for r in self.resolve_use(from_file, path) {
            if r.symbol_kind == Some(SymbolKind::Function) {
                if let Some(name) = &r.symbol {
                    if let Some(entity) = function_entity(funcs_map, &r.file, name) {
                        return Some((r.file.clone(), entity));
                    }
                }
            }
        }
        None
    }

    /// Import every free function of a glob-imported module
    /// (`use a::*`) into the call graph's import map under its own name.
    /// Visibility is not checked — resolution is syntax-directed.
    fn import_glob(
        &self,
        from_file: &Path,
        base: &str,
        map: &mut BTreeMap<String, (PathBuf, String)>,
        funcs_map: &BTreeMap<PathBuf, Vec<FuncInfo>>,
    ) {
        for r in self.resolve_use(from_file, base) {
            // External/unresolved paths resolve back to the importing
            // file; only real module files contribute functions, and a
            // path ending in a symbol cannot be globbed.
            if r.file == from_file || r.symbol.is_some() {
                continue;
            }
            let Some(funcs) = funcs_map.get(&r.file) else {
                continue;
            };
            for f in funcs {
                if f.impl_type.is_none() {
                    map.insert(f.name.clone(), (r.file.clone(), f.entity.clone()));
                }
            }
        }
    }

    /// Resolve `self.name(...)` to a method of the caller's impl type.
    fn resolve_self_method(
        &self,
        from_file: &Path,
        funcs: &[FuncInfo],
        caller: &FuncInfo,
        name: &str,
    ) -> Option<(PathBuf, String)> {
        let ty = caller.impl_type.as_ref()?;
        funcs
            .iter()
            .find(|f| f.impl_type.as_deref() == Some(ty.as_str()) && f.name == name)
            .map(|f| (from_file.to_path_buf(), f.entity.clone()))
    }
}

fn entity_id(file: &Path, entity: &str) -> String {
    strata_core::entity::function_entity_id(file, entity)
}

fn callee_text(callee: &Callee) -> String {
    match callee {
        Callee::Path(p) => p.clone(),
        Callee::Method { receiver, name } => format!("{receiver}.{name}"),
    }
}

/// All functions in a file, with impl-method qualification.
pub(crate) fn file_functions(file: &RustFile) -> Vec<FuncInfo> {
    let symbols = file.symbols();
    let impls: Vec<(TextRange, String)> = symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::Impl)
        .map(|s| (s.range, s.detail.clone()))
        .collect();
    symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::Function)
        .map(|s| {
            let impl_type = impls
                .iter()
                .find(|(r, _)| r.start_byte <= s.range.start_byte && s.range.end_byte <= r.end_byte)
                .map(|(_, t)| t.clone());
            let entity = match &impl_type {
                Some(t) => format!("{t}::{}", s.name),
                None => s.name.clone(),
            };
            FuncInfo {
                name: s.name.clone(),
                entity,
                range: s.range,
                impl_type,
            }
        })
        .collect()
}

/// Entity name (`name` or `Type::name`) of function `name` in `file`,
/// or `None` if the file has no such function.
fn function_entity(
    funcs_map: &BTreeMap<PathBuf, Vec<FuncInfo>>,
    file: &Path,
    name: &str,
) -> Option<String> {
    funcs_map
        .get(file)?
        .iter()
        .find(|f| f.name == name)
        .map(|f| f.entity.clone())
}

/// The `#[cfg]`-derived [`Variant`] of function entity `entity` in
/// `file`, or the agnostic variant when the entity or its function
/// node cannot be found.
fn entity_variant(
    files: &BTreeMap<PathBuf, RustFile>,
    funcs_map: &BTreeMap<PathBuf, Vec<FuncInfo>>,
    file: &Path,
    entity: &str,
) -> Variant {
    let Some(rust_file) = files.get(file) else {
        return Variant::agnostic();
    };
    let Some(funcs) = funcs_map.get(file) else {
        return Variant::agnostic();
    };
    funcs
        .iter()
        .find(|f| f.entity == entity)
        .and_then(|f| rust_file.function_node(&f.range))
        .map(|node| crate::rust::cfg::function_variant(rust_file, &node))
        .unwrap_or_default()
}

/// Remove turbofish generic arguments (`::<T>`) from a call path so
/// `foo::<u8>` resolves as `foo` and `Vec::<T>::new` as `Vec::new`.
fn strip_generics(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut chars = path.chars().peekable();
    while let Some(c) = chars.next() {
        if c == ':' && chars.peek() == Some(&':') {
            // Look ahead: `::<` starts a turbofish.
            let mut lookahead = chars.clone();
            lookahead.next(); // second ':'
            if lookahead.peek() == Some(&'<') {
                chars.next(); // consume second ':'
                              // Skip balanced <...>.
                let mut depth = 0i32;
                for c2 in chars.by_ref() {
                    match c2 {
                        '<' => depth += 1,
                        '>' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                continue;
            }
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn fixture(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/vertical-slice")
            .join(rel)
    }

    fn edge<'a>(graph: &'a CallGraph, caller_suffix: &str, callee_text: &str) -> &'a CallEdge {
        graph
            .edges
            .iter()
            .find(|e| e.caller.ends_with(caller_suffix) && e.callee_text == callee_text)
            .unwrap_or_else(|| panic!("no edge {caller_suffix} -> {callee_text}"))
    }

    #[test]
    fn resolves_crate_path_call_across_files() {
        let project = RustProject::load(&fixture("app/src/lib.rs")).unwrap();
        let graph = project.call_graph();
        let e = edge(
            &graph,
            "lib.rs::transform_record",
            "crate::format::format_name",
        );
        let expected = strata_core::entity::function_entity_id(
            fixture("app/src/format.rs").canonicalize().unwrap(),
            "format_name",
        );
        assert_eq!(e.callee.as_deref(), Some(expected.as_str()));
    }

    #[test]
    fn records_unresolved_external_and_method_calls() {
        let project = RustProject::load(&fixture("app/src/main.rs")).unwrap();
        let graph = project.call_graph();
        // `io::stdin()`, `stdin.lock()`, `writeln!`-adjacent calls, etc.
        assert!(graph.unresolved().count() > 0);
        let e = edge(&graph, "main.rs::main", "io::stdin");
        assert_eq!(e.callee, None);
        let e = edge(&graph, "main.rs::main", "stdin.lock");
        assert_eq!(e.callee, None);
    }

    #[test]
    fn resolves_same_file_and_self_calls() {
        let src = r#"
struct Foo;
impl Foo {
    fn new() -> Foo { Foo }
    fn helper(&self) {}
    fn run(&self) {
        self.helper();
        Foo::new();
        let _ = make();
    }
}
fn make() -> i32 { 1 }
fn caller() { make(); }
"#;
        // Exercise file-level extraction + method resolution via a temp
        // crate: write files under a tempdir.
        let dir = std::env::temp_dir().join(format!("strata-cg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lib = dir.join("lib.rs");
        std::fs::write(&lib, src).unwrap();
        let project = RustProject::load(&lib).unwrap();
        let graph = project.call_graph();

        let run = edge(&graph, "lib.rs::Foo::run", "self.helper");
        assert!(run.callee.as_deref().unwrap().ends_with("Foo::helper"));
        let new = edge(&graph, "lib.rs::Foo::run", "Foo::new");
        assert!(new.callee.as_deref().unwrap().ends_with("Foo::new"));
        let make_in_run = edge(&graph, "lib.rs::Foo::run", "make");
        assert!(make_in_run
            .callee
            .as_deref()
            .unwrap()
            .ends_with("lib.rs::make"));
        let make_in_caller = edge(&graph, "lib.rs::caller", "make");
        assert!(make_in_caller.callee.is_some());

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn callers_of_finds_incoming_edges() {
        let project = RustProject::load(&fixture("app/src/lib.rs")).unwrap();
        let graph = project.call_graph();
        let target = strata_core::entity::function_entity_id(
            fixture("app/src/format.rs").canonicalize().unwrap(),
            "format_name",
        );
        let callers = graph.callers_of(&target);
        assert_eq!(callers.len(), 1);
        assert!(callers[0].caller.ends_with("lib.rs::transform_record"));
    }

    #[test]
    fn resolves_aliased_use_imports() {
        let dir = std::env::temp_dir().join(format!("strata-cg-alias-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("m.rs"), "pub fn f() {}\n").unwrap();
        std::fs::write(
            dir.join("lib.rs"),
            "mod m;\nuse crate::m::f as g;\nuse crate::m::f as _;\nfn caller() { g(); f(); f2(); }\nfn f2() {}\n",
        )
        .unwrap();
        let project = RustProject::load(&dir.join("lib.rs")).unwrap();
        let graph = project.call_graph();

        // `g()` resolves through the `as g` alias to `m.rs::f`.
        let e = edge(&graph, "lib.rs::caller", "g");
        assert!(e.callee.as_deref().unwrap().ends_with("m.rs::f"));
        // `f()` does not resolve: `as _` binds no name.
        let e = edge(&graph, "lib.rs::caller", "f");
        assert_eq!(e.callee, None);
        // Same-file `f2()` still resolves directly.
        let e = edge(&graph, "lib.rs::caller", "f2");
        assert!(e.callee.is_some());

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn resolves_glob_imports() {
        let dir = std::env::temp_dir().join(format!("strata-cg-glob-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("m.rs"), "pub fn f() {}\nfn hidden() {}\n").unwrap();
        std::fs::write(
            dir.join("lib.rs"),
            "mod m;\nuse crate::m::*;\nfn caller() { f(); hidden(); missing(); }\n",
        )
        .unwrap();
        let project = RustProject::load(&dir.join("lib.rs")).unwrap();
        let graph = project.call_graph();

        // `f()` resolves through the glob import (visibility unchecked).
        let e = edge(&graph, "lib.rs::caller", "f");
        assert!(e.callee.as_deref().unwrap().ends_with("m.rs::f"));
        // `hidden()` also resolves — syntax-directed, no visibility check.
        let e = edge(&graph, "lib.rs::caller", "hidden");
        assert!(e.callee.is_some());
        // `missing()` stays unresolved.
        let e = edge(&graph, "lib.rs::caller", "missing");
        assert_eq!(e.callee, None);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn resolves_super_glob_imports() {
        let dir = std::env::temp_dir().join(format!("strata-cg-super-glob-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("lib.rs"), "pub fn root_fn() {}\nmod child;\n").unwrap();
        std::fs::write(
            dir.join("child.rs"),
            "use super::*;\npub fn caller() { root_fn(); }\n",
        )
        .unwrap();
        let project = RustProject::load(&dir.join("lib.rs")).unwrap();
        let graph = project.call_graph();

        let e = edge(&graph, "child.rs::caller", "root_fn");
        assert!(e.callee.as_deref().unwrap().ends_with("lib.rs::root_fn"));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn unresolved_edges_record_name_candidates() {
        let dir = std::env::temp_dir().join(format!("strata-cg-cand-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("lib.rs"),
            "fn helper() {}\nfn caller() { let _ = recv.helper(); missing(); helper(); }\n",
        )
        .unwrap();
        let project = RustProject::load(&dir.join("lib.rs")).unwrap();
        let graph = project.call_graph();

        // Unresolved `recv.helper` records `helper` as a name-match
        // candidate; resolved `helper()` has none.
        let e = edge(&graph, "lib.rs::caller", "recv.helper");
        assert_eq!(e.callee, None);
        assert!(e.candidates.iter().any(|c| c.ends_with("lib.rs::helper")));
        // `missing` has no same-named function: no candidates.
        let e = edge(&graph, "lib.rs::caller", "missing");
        assert!(e.candidates.is_empty());
        // Resolved edges never carry candidates.
        let e = edge(&graph, "lib.rs::caller", "helper");
        assert!(e.callee.is_some());
        assert!(e.candidates.is_empty());

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn strips_turbofish_from_call_paths() {
        assert_eq!(strip_generics("foo::<u8>"), "foo");
        assert_eq!(strip_generics("Vec::<T>::new"), "Vec::new");
        assert_eq!(strip_generics("a::b::c"), "a::b::c");
    }

    #[test]
    fn edges_carry_merged_cfg_variants() {
        let dir = std::env::temp_dir().join(format!("strata-cg-var-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("lib.rs"),
            r#"
#[cfg(unix)]
fn gated() { plain(); }

#[cfg(windows)]
fn winonly() {}

fn plain() {}

fn caller() { gated(); winonly(); plain(); missing(); }
"#,
        )
        .unwrap();
        let project = RustProject::load(&dir.join("lib.rs")).unwrap();
        let graph = project.call_graph();

        // Ungated caller -> gated callee: callee's cfg atoms.
        let e = edge(&graph, "lib.rs::caller", "gated");
        assert!(e.variant.features.contains("unix"));
        // Ungated caller -> windows-gated callee.
        let e = edge(&graph, "lib.rs::caller", "winonly");
        assert!(e.variant.features.contains("windows"));
        // Gated caller -> ungated callee: caller's cfg atoms.
        let e = edge(&graph, "lib.rs::gated", "plain");
        assert!(e.variant.features.contains("unix"));
        // Ungated -> ungated stays agnostic; unresolved -> caller only.
        let e = edge(&graph, "lib.rs::caller", "plain");
        assert!(e.variant.is_agnostic());
        let e = edge(&graph, "lib.rs::caller", "missing");
        assert!(e.variant.is_agnostic());

        std::fs::remove_dir_all(&dir).ok();
    }
}
