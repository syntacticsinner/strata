//! C project-level (Tier 3-lite) resolution: translation-unit clusters
//! via `#include "..."` resolution and call-graph extraction.
//!
//! [`CProject::load`] takes an entry `.c`/`.h` file. The project scope
//! is the entry file's directory `.c` files — the "link cluster",
//! mirroring Go's one-package-per-directory convention — plus every
//! file reachable through quoted `#include` directives, transitively.
//!
//! # Documented resolution subset
//!
//! - `#include "path"` resolves relative to the including file's
//!   directory, then that file's `compile_commands.json` include
//!   directories (`-I`/`-isystem`/`-iquote`, resolved against the
//!   entry's working directory), then each ancestor directory, then
//!   each ancestor `include`/`includes` directory (this is what lets
//!   `src/foo.c` find `include/foo.h` without build-system knowledge).
//!   `#include <...>` system headers are never resolved.
//! - `#include_next` and preprocessor conditionals are not modeled; all
//!   branches parse unconditionally.
//! - Bare `f()` calls resolve to a same-file function *definition*,
//!   else to a function defined in a loaded file when the name is
//!   declared (prototype or definition) somewhere in the caller's
//!   include closure. Candidates inside the caller's closure are
//!   preferred; remaining ambiguity is left unresolved rather than
//!   guessed.
//! - `s.f()`/`p->f()` receiver calls, function pointers, and
//!   parenthesized callees are unresolved (no type information).
//! - Linkage is not modeled: `static` functions may resolve across
//!   translation units, and a header's definitions are shared by all
//!   includers rather than duplicated per TU.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};

use strata_core::build::compile_commands::CompileCommandResolver;
use strata_core::semantic_model::TextRange;
use strata_core::variant::Variant;

use crate::c::CFile;
use crate::callgraph::{CallEdge, CallGraph};
use crate::model::{Callee, SymbolKind};

/// A loaded C project: the link-cluster `.c` files plus the transitive
/// quoted-include closure.
pub struct CProject {
    /// Entry file the project was loaded from (canonicalized).
    pub root: PathBuf,
    /// Directory of the entry file — the link-cluster scope.
    pub dir: PathBuf,
    /// All loaded files keyed by canonicalized absolute path.
    pub files: BTreeMap<PathBuf, CFile>,
    /// Compile-command include directories per loaded file. Files
    /// without a `compile_commands.json` entry have no entry here and
    /// use only the heuristic search path.
    include_dirs: BTreeMap<PathBuf, Vec<PathBuf>>,
}

impl CProject {
    /// Load a C project from an entry `.c`/`.h` file. The entry's
    /// directory contributes its `.c` files as the link cluster; quoted
    /// includes are followed transitively from every seed.
    pub fn load(entry: &Path) -> io::Result<Self> {
        let entry = entry.canonicalize()?;
        let dir = entry
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));

        // Link cluster: sibling .c files; the entry itself is always
        // included (it may be a .h or live outside the .c set).
        let mut seeds: BTreeSet<PathBuf> = BTreeSet::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let path = e.path();
                let is_c = path
                    .extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| x == "c");
                if is_c && path.is_file() {
                    seeds.insert(path.canonicalize().unwrap_or(path));
                }
            }
        }
        seeds.insert(entry.clone());

        // Breadth-first include closure over quoted includes only.
        let mut files: BTreeMap<PathBuf, CFile> = BTreeMap::new();
        let mut include_dirs: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
        let mut visited: BTreeSet<PathBuf> = BTreeSet::new();
        let mut queue: VecDeque<PathBuf> = seeds.into_iter().collect();
        let mut compile_commands = CompileCommandResolver::new();
        while let Some(path) = queue.pop_front() {
            if !visited.insert(path.clone()) {
                continue;
            }
            let dirs = compile_commands
                .find_for_file(&path)
                .map(|(_, entry)| entry.include_directories())
                .unwrap_or_default();
            include_dirs.insert(path.clone(), dirs);
            let cfile = CFile::parse(&path)?;
            for inc in cfile.include_directives() {
                if !inc.quoted {
                    continue;
                }
                if let Some(target) = resolve_include(
                    &inc.path,
                    &path,
                    include_dirs.get(&path).map(Vec::as_slice).unwrap_or(&[]),
                ) {
                    if !visited.contains(&target) {
                        queue.push_back(target);
                    }
                }
            }
            files.insert(path, cfile);
        }

        Ok(CProject {
            root: entry,
            dir,
            files,
            include_dirs,
        })
    }

    /// Build the project call graph: resolve every call site in every
    /// loaded file against same-file definitions, include-closure
    /// declarations, and link-cluster definitions.
    pub fn call_graph(&self) -> CallGraph {
        self.call_graph_inner(None)
    }

    /// [`Self::call_graph`] with compile-command defines applied per
    /// file: `defines` maps canonical file paths to the macro-name set
    /// from that file's `compile_commands.json` entry (see
    /// `strata_core::build::compile_commands::CompileEntry::defined_macros`).
    /// Files absent from the map use the syntactic variant derivation.
    pub fn call_graph_with_defines(
        &self,
        defines: &BTreeMap<PathBuf, BTreeSet<String>>,
    ) -> CallGraph {
        self.call_graph_inner(Some(defines))
    }

    fn call_graph_inner(&self, defines: Option<&BTreeMap<PathBuf, BTreeSet<String>>>) -> CallGraph {
        let mut graph = CallGraph::default();

        // Function definitions per file and per name across the
        // project. `symbols()` walks the whole tree, so each file's
        // function names (definitions AND prototypes — the `declared`
        // pass below needs both) are collected once up front rather
        // than recomputed per include-closure member.
        let mut file_defs: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
        let mut fn_names: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
        let mut defs_by_name: BTreeMap<String, BTreeSet<PathBuf>> = BTreeMap::new();
        // Definition-site ranges per (file, name) for `detail.is_empty()`
        // function symbols — lets `c_entity_variant` skip a `symbols()`
        // tree walk per resolved call edge.
        let mut entity_ranges: BTreeMap<PathBuf, BTreeMap<String, Vec<TextRange>>> =
            BTreeMap::new();
        for (path, file) in &self.files {
            let mut names = BTreeSet::new();
            let mut all_names = BTreeSet::new();
            for sym in file.symbols() {
                if sym.kind != SymbolKind::Function {
                    continue;
                }
                all_names.insert(sym.name.clone());
                if sym.detail.is_empty() {
                    entity_ranges
                        .entry(path.clone())
                        .or_default()
                        .entry(sym.name.clone())
                        .or_default()
                        .push(sym.range);
                }
                if sym.detail == "prototype" {
                    continue;
                }
                names.insert(sym.name.clone());
                defs_by_name
                    .entry(sym.name.clone())
                    .or_default()
                    .insert(path.clone());
                graph.functions.insert(entity_id(path, &sym.name));
            }
            file_defs.insert(path.clone(), names);
            fn_names.insert(path.clone(), all_names);
        }

        // Quoted-`#include` adjacency per file. `include_directives()`
        // walks the whole tree, so collect each file's targets once
        // up front; the per-file closures below then traverse this
        // cheap adjacency instead of re-walking trees per closure
        // member.
        let mut include_edges: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
        for (path, cfile) in &self.files {
            let dirs = self
                .include_dirs
                .get(path)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let mut targets = Vec::new();
            for inc in cfile.include_directives() {
                if !inc.quoted {
                    continue;
                }
                if let Some(target) = resolve_include(&inc.path, path, dirs) {
                    targets.push(target);
                }
            }
            include_edges.insert(path.clone(), targets);
        }

        // Per-file include closure and the function names declared
        // (prototype or definition) anywhere in it.
        let mut closures: BTreeMap<PathBuf, BTreeSet<PathBuf>> = BTreeMap::new();
        let mut declared: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
        for path in self.files.keys() {
            let closure = self.include_closure(path, &include_edges);
            let mut names = BTreeSet::new();
            for member in &closure {
                if let Some(member_names) = fn_names.get(member) {
                    names.extend(member_names.iter().cloned());
                }
            }
            declared.insert(path.clone(), names);
            closures.insert(path.clone(), closure);
        }

        // Callee-variant cache: `c_entity_variant` resolves the
        // definition node per (file, name) — many call sites share
        // the same target, so compute each once.
        let mut callee_variants: HashMap<(PathBuf, String), Variant> = HashMap::new();
        for (path, file) in &self.files {
            for fc in file.call_sites() {
                if fc.name == "<anonymous>" {
                    continue;
                }
                let caller_id = entity_id(path, &fc.name);
                // The caller's preprocessor variant is per-function,
                // not per-call-site.
                let caller_variant = file
                    .function_node(&fc.range)
                    .map(|n| c_variant_for(file, path, &n, defines))
                    .unwrap_or_default();
                for site in &fc.calls {
                    let callee_text = match &site.callee {
                        Callee::Path(p) => p.clone(),
                        Callee::Method { receiver, name } => {
                            format!("{receiver}.{name}")
                        }
                    };
                    let resolved = match &site.callee {
                        Callee::Path(p) if is_identifier(p) => self.resolve_bare(
                            path,
                            p,
                            &file_defs,
                            &defs_by_name,
                            &declared,
                            &closures,
                        ),
                        _ => None,
                    };
                    // Only `Callee::Path` identifier callees resolve, so
                    // the entity name is the callee text itself.
                    let (callee, callee_file) = match resolved {
                        Some(file) => (Some(entity_id(&file, &callee_text)), Some(file)),
                        None => (None, None),
                    };
                    // An edge holds only where both endpoint functions
                    // are compiled under their preprocessor conditionals;
                    // unresolved edges depend on the caller alone.
                    let callee_variant = match &callee_file {
                        Some(cf) => callee_variants
                            .entry((cf.clone(), callee_text.clone()))
                            .or_insert_with(|| {
                                c_entity_variant(
                                    &self.files,
                                    &entity_ranges,
                                    cf,
                                    &callee_text,
                                    defines,
                                )
                            })
                            .clone(),
                        None => Variant::agnostic(),
                    };
                    let edge_variant = caller_variant
                        .merge(&callee_variant)
                        .unwrap_or_else(|| Variant::agnostic().with_feature("c:if:unsatisfiable"));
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

    /// Resolve a bare `name(...)` call for `caller_file`:
    ///
    /// 1. A definition in the caller's own file wins.
    /// 2. Otherwise the name must be declared (prototype or definition)
    ///    in the caller's include closure, and resolve to a unique
    ///    loaded definition — preferring definitions inside the
    ///    closure, then requiring a single project-wide candidate.
    ///    Anything else is unresolved.
    #[allow(clippy::too_many_arguments)]
    fn resolve_bare(
        &self,
        caller_file: &Path,
        name: &str,
        file_defs: &BTreeMap<PathBuf, BTreeSet<String>>,
        defs_by_name: &BTreeMap<String, BTreeSet<PathBuf>>,
        declared: &BTreeMap<PathBuf, BTreeSet<String>>,
        closures: &BTreeMap<PathBuf, BTreeSet<PathBuf>>,
    ) -> Option<PathBuf> {
        if file_defs
            .get(caller_file)
            .is_some_and(|defs| defs.contains(name))
        {
            return Some(caller_file.to_path_buf());
        }
        if !declared
            .get(caller_file)
            .is_some_and(|names| names.contains(name))
        {
            return None;
        }
        let candidates = defs_by_name.get(name)?;
        let closure = closures.get(caller_file);
        let in_closure: Vec<&PathBuf> = candidates
            .iter()
            .filter(|f| closure.is_some_and(|c| c.contains(*f)))
            .collect();
        if in_closure.len() == 1 {
            return Some((*in_closure[0]).clone());
        }
        if candidates.len() == 1 {
            return Some(candidates.iter().next().unwrap().clone());
        }
        None
    }

    /// The transitive quoted-include closure of `file`, including the
    /// file itself. Only files loaded into the project are returned.
    /// Transitive quoted-`#include` closure of `file` over `edges`
    /// (precomputed per-file include targets — see
    /// [`CProject::call_graph_inner`]).
    fn include_closure(
        &self,
        file: &Path,
        edges: &BTreeMap<PathBuf, Vec<PathBuf>>,
    ) -> BTreeSet<PathBuf> {
        let mut seen: BTreeSet<PathBuf> = BTreeSet::new();
        let mut queue = VecDeque::new();
        if let Ok(canon) = file.canonicalize() {
            seen.insert(canon.clone());
            queue.push_back(canon);
        }
        while let Some(path) = queue.pop_front() {
            for target in edges.get(&path).into_iter().flatten() {
                if seen.insert(target.clone()) {
                    queue.push_back(target.clone());
                }
            }
        }
        seen
    }
}

/// The preprocessor-conditional [`Variant`] of the function `name`
/// defined in `file`, or the agnostic variant when no definition or
/// function node is found. `defines` optionally carries per-file
/// compile-command macro sets (see [`CProject::call_graph_with_defines`]).
fn c_entity_variant(
    files: &BTreeMap<PathBuf, CFile>,
    entity_ranges: &BTreeMap<PathBuf, BTreeMap<String, Vec<TextRange>>>,
    file: &Path,
    name: &str,
    defines: Option<&BTreeMap<PathBuf, BTreeSet<String>>>,
) -> Variant {
    let Some(cfile) = files.get(file) else {
        return Variant::agnostic();
    };
    let Some(ranges) = entity_ranges.get(file).and_then(|m| m.get(name)) else {
        return Variant::agnostic();
    };
    ranges
        .iter()
        .find_map(|r| cfile.function_node(r))
        .map(|node| c_variant_for(cfile, file, &node, defines))
        .unwrap_or_default()
}

/// [`CFile::variant_for`] for `node` in `path`, evaluated against the
/// file's compile-command defines when present.
fn c_variant_for(
    file: &CFile,
    path: &Path,
    node: &tree_sitter::Node,
    defines: Option<&BTreeMap<PathBuf, BTreeSet<String>>>,
) -> Variant {
    match defines.and_then(|d| d.get(path)) {
        Some(set) => file.variant_for_with_defines(node, set),
        None => file.variant_for(node),
    }
}

fn entity_id(file: &Path, entity: &str) -> String {
    strata_core::entity::function_entity_id(file, entity)
}

/// Whether `text` is a plain C identifier — the only `Path` callees
/// eligible for bare-name resolution.
fn is_identifier(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Resolve a quoted `#include` path: the including file's directory,
/// then `include_dirs` (compile-command `-I`/`-isystem`/`-iquote`
/// directories for the including file), then each ancestor directory,
/// then each ancestor `include`/`includes` directory. Returns the
/// canonicalized file, or `None`.
pub(crate) fn resolve_include(
    path: &str,
    from_file: &Path,
    include_dirs: &[PathBuf],
) -> Option<PathBuf> {
    let rel = Path::new(path);
    if rel.as_os_str().is_empty() {
        return None;
    }
    let from_dir = from_file.parent()?;
    let mut candidates = vec![from_dir.join(rel)];
    candidates.extend(include_dirs.iter().map(|dir| dir.join(rel)));
    for anc in from_dir.ancestors().skip(1) {
        candidates.push(anc.join(rel));
        for sub in ["include", "includes"] {
            candidates.push(anc.join(sub).join(rel));
        }
    }
    candidates
        .into_iter()
        .find(|c| c.is_file())
        .map(|c| c.canonicalize().unwrap_or(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn fixture(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/c-sample")
            .join(rel)
    }

    fn temp_project(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "strata-cproj-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        dir
    }

    fn edge<'a>(graph: &'a CallGraph, caller_suffix: &str, callee_text: &str) -> &'a CallEdge {
        graph
            .edges
            .iter()
            .find(|e| e.caller.ends_with(caller_suffix) && e.callee_text == callee_text)
            .unwrap_or_else(|| panic!("no edge {caller_suffix} -> {callee_text}"))
    }

    #[test]
    fn loads_link_cluster_and_include_closure() {
        let project = CProject::load(&fixture("src/main.c")).unwrap();
        // Both sibling .c files plus the header reached via the
        // ancestor `include/` fallback.
        assert_eq!(project.files.len(), 3);
        assert!(project
            .files
            .contains_key(&fixture("src/main.c").canonicalize().unwrap()));
        assert!(project
            .files
            .contains_key(&fixture("src/transform.c").canonicalize().unwrap()));
        assert!(project
            .files
            .contains_key(&fixture("include/transform.h").canonicalize().unwrap()));
    }

    #[test]
    fn quoted_include_uses_compile_command_include_dirs() {
        let dir = temp_project("include-dirs");
        let third_party = dir.join("third_party");
        std::fs::create_dir_all(&third_party).unwrap();
        std::fs::write(
            dir.join("src").join("main.c"),
            "#include \"foo.h\"\nint main(void) { return foo(); }\n",
        )
        .unwrap();
        std::fs::write(
            third_party.join("foo.h"),
            "static int foo(void) { return 1; }\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("compile_commands.json"),
            r#"[{"directory": ".", "file": "src/main.c",
                 "arguments": ["cc", "-Ithird_party", "-c", "src/main.c"]}]"#,
        )
        .unwrap();

        let project = CProject::load(&dir.join("src").join("main.c")).unwrap();
        let header = third_party.join("foo.h").canonicalize().unwrap();
        assert!(
            project.files.contains_key(&header),
            "compile-command -I directory should resolve the quoted include"
        );
        let graph = project.call_graph();
        let e = edge(&graph, "main.c::main", "foo");
        assert!(e.callee.as_deref().unwrap().ends_with("foo.h::foo"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_cross_translation_unit_call_via_header() {
        let project = CProject::load(&fixture("src/main.c")).unwrap();
        let graph = project.call_graph();
        // `transform_record` is declared by transform.h (in main.c's
        // include closure) and defined in transform.c.
        let e = edge(&graph, "main.c::main", "transform_record");
        assert!(e
            .callee
            .as_deref()
            .unwrap()
            .ends_with("transform.c::transform_record"));
    }

    #[test]
    fn resolves_same_file_static_call() {
        let project = CProject::load(&fixture("src/main.c")).unwrap();
        let graph = project.call_graph();
        let e = edge(&graph, "main.c::main", "helper");
        assert!(e.callee.as_deref().unwrap().ends_with("main.c::helper"));
    }

    #[test]
    fn records_unresolved_libc_and_receiver_calls() {
        let project = CProject::load(&fixture("src/main.c")).unwrap();
        let graph = project.call_graph();
        // `<stdio.h>` is an angle include: never resolved, so `printf`
        // stays unresolved.
        let e = edge(&graph, "main.c::main", "printf");
        assert_eq!(e.callee, None);
    }

    #[test]
    fn ambiguous_definitions_stay_unresolved() {
        let dir = std::env::temp_dir().join(format!("strata-cproj-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.c"), "int dup(void) { return 1; }\n").unwrap();
        std::fs::write(dir.join("b.c"), "int dup(void) { return 2; }\n").unwrap();
        std::fs::write(
            dir.join("c.c"),
            "#include \"h.h\"\nint caller(void) { return dup(); }\n",
        )
        .unwrap();
        std::fs::write(dir.join("h.h"), "int dup(void);\n").unwrap();

        let project = CProject::load(&dir.join("c.c")).unwrap();
        let graph = project.call_graph();
        let e = edge(&graph, "c.c::caller", "dup");
        // Two candidate definitions outside the caller's closure:
        // ambiguous, so unresolved rather than guessed.
        assert_eq!(e.callee, None);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn undeclared_and_function_pointer_calls_unresolved() {
        let dir = std::env::temp_dir().join(format!("strata-cproj-fp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("lib.c"),
            "int apply(int (*fp)(int), int x) { return fp(x); }\nint caller(void) { return apply(0, 0) + missing(); }\n",
        )
        .unwrap();

        let project = CProject::load(&dir.join("lib.c")).unwrap();
        let graph = project.call_graph();
        // `apply` resolves same-file; `fp(x)` is a parenthesized callee
        // and `missing` is undeclared — both unresolved.
        assert!(graph
            .edges
            .iter()
            .any(|e| e.callee_text == "fp" && e.callee.is_none()));
        let e = edge(&graph, "lib.c::caller", "missing");
        assert_eq!(e.callee, None);
        let e = edge(&graph, "lib.c::caller", "apply");
        assert!(e.callee.is_some());

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edges_carry_merged_preproc_variants() {
        let dir = std::env::temp_dir().join(format!("strata-cproj-var-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("lib.c"),
            "#ifdef LINUX\nint gated(void) { return plain(); }\n#endif\nint plain(void) { return 1; }\nint caller(void) { return gated() + plain(); }\n",
        )
        .unwrap();

        let project = CProject::load(&dir.join("lib.c")).unwrap();
        let graph = project.call_graph();

        // Ungated caller -> gated callee: callee's `LINUX` atom.
        let e = edge(&graph, "lib.c::caller", "gated");
        assert!(e.variant.features.contains("LINUX"));
        // Gated caller -> ungated callee: caller's `LINUX` atom.
        let e = edge(&graph, "lib.c::gated", "plain");
        assert!(e.variant.features.contains("LINUX"));
        // Ungated -> ungated stays agnostic.
        let e = edge(&graph, "lib.c::caller", "plain");
        assert!(e.variant.is_agnostic());

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edges_with_defines_resolve_preproc_atoms() {
        let dir = std::env::temp_dir().join(format!("strata-cproj-defs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("lib.c"),
            "#ifdef LINUX\nint gated(void) { return plain(); }\n#else\nint gated(void) { return 0; }\n#endif\nint plain(void) { return 1; }\nint caller(void) { return gated() + plain(); }\n",
        )
        .unwrap();

        let entry = dir.join("lib.c");
        let project = CProject::load(&entry).unwrap();
        let lib = entry.canonicalize().unwrap();
        let defines = BTreeMap::from([(lib, BTreeSet::from(["LINUX".to_string()]))]);
        let graph = project.call_graph_with_defines(&defines);

        // `-DLINUX` satisfies the `#ifdef` branch: `gated` is
        // unconditional, so every edge touching it is agnostic.
        for e in &graph.edges {
            assert!(
                e.variant.is_agnostic(),
                "edge {} not agnostic",
                e.callee_text
            );
        }

        std::fs::remove_dir_all(&dir).ok();
    }
}
