//! C++ project-level (Tier 3-lite) resolution: translation-unit
//! clusters via `#include "..."` resolution and call-graph extraction.
//!
//! [`CppProject::load`] takes an entry `.cpp`/`.cc`/`.cxx`/`.hpp`/
//! `.hh`/`.hxx` file. The project scope is the entry file's directory
//! `.cpp`/`.cc`/`.cxx` files — the "link cluster", mirroring the C
//! frontend's one-cluster-per-directory convention — plus every file
//! reachable through quoted `#include` directives, transitively.
//!
//! # Documented resolution subset
//!
//! - `#include "path"` resolves relative to the including file's
//!   directory, then that file's `compile_commands.json` include
//!   directories (`-I`/`-isystem`/`-iquote`), then each ancestor
//!   directory, then each ancestor `include`/`includes` directory
//!   (shared with [`crate::c_project`]). `#include <...>` system
//!   headers are never resolved.
//! - `#include_next` and preprocessor conditionals are not modeled; all
//!   branches parse unconditionally.
//! - Function identity is the `::`-joined qualified name
//!   (`container::name` — e.g. `ns::clamp`, `Widget::compute`), matching
//!   [`crate::model::Symbol::container`] and the entity ids produced by
//!   `strata symbols`/`entities`.
//! - Qualified callees (`ns::f(...)`, `Widget::compute(...)`) resolve by
//!   exact qualified-name match: a same-file definition wins, else the
//!   name must be declared in the caller's include closure and resolve
//!   to a unique loaded definition (closure members preferred).
//! - Bare callees (`f(...)`, incl. template-stripped `f<T>(...)`) match
//!   definitions by leaf name whose container is *visible* from the
//!   caller: the global scope and any container that is a prefix of the
//!   caller's own container (`ns::Widget::m` sees `ns::f` and `::g`,
//!   not `other::h`). Same-file definitions are preferred, then
//!   include-closure declarations, then a single project-wide
//!   candidate; anything else is unresolved. Using-directives,
//!   argument-dependent lookup, and friend injection are not modeled.
//! - `s.f()`/`p->f()` receiver calls, function pointers, and
//!   parenthesized callees are unresolved (no type information).
//! - Linkage is not modeled: `static`/anonymous-namespace functions may
//!   resolve across translation units, and a header's definitions are
//!   shared by all includers rather than duplicated per TU.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};

use strata_core::build::compile_commands::CompileCommandResolver;
use strata_core::semantic_model::TextRange;
use strata_core::variant::Variant;

use crate::c_project::resolve_include;
use crate::callgraph::{CallEdge, CallGraph};
use crate::cpp::CppFile;
use crate::model::{Callee, SymbolKind};

/// Extensions that seed the link cluster (compiled sources). Header
/// extensions (`.hpp`/`.hh`/`.hxx`, shared `.h`) enter the project only
/// through quoted `#include`s or as the entry file itself.
const SOURCE_EXTENSIONS: &[&str] = &["cpp", "cc", "cxx"];

/// A loaded C++ project: the link-cluster sources plus the transitive
/// quoted-include closure.
pub struct CppProject {
    /// Entry file the project was loaded from (canonicalized).
    pub root: PathBuf,
    /// Directory of the entry file — the link-cluster scope.
    pub dir: PathBuf,
    /// All loaded files keyed by canonicalized absolute path.
    pub files: BTreeMap<PathBuf, CppFile>,
    /// Compile-command include directories per loaded file. Files
    /// without a `compile_commands.json` entry have no entry here and
    /// use only the heuristic search path.
    include_dirs: BTreeMap<PathBuf, Vec<PathBuf>>,
}

/// One resolved-or-candidate function definition: the file it lives in
/// and its `::`-joined qualified name (`name` at file scope).
type DefSite = (PathBuf, String);

impl CppProject {
    /// Load a C++ project from an entry source/header file. The entry's
    /// directory contributes its `.cpp`/`.cc`/`.cxx` files as the link
    /// cluster; quoted includes are followed transitively from every
    /// seed.
    pub fn load(entry: &Path) -> io::Result<Self> {
        let entry = entry.canonicalize()?;
        let dir = entry
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));

        // Link cluster: sibling source files; the entry itself is
        // always included (it may be a header or live outside the set).
        let mut seeds: BTreeSet<PathBuf> = BTreeSet::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let path = e.path();
                let is_source = path
                    .extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| SOURCE_EXTENSIONS.contains(&x));
                if is_source && path.is_file() {
                    seeds.insert(path.canonicalize().unwrap_or(path));
                }
            }
        }
        seeds.insert(entry.clone());

        // Breadth-first include closure over quoted includes only.
        let mut files: BTreeMap<PathBuf, CppFile> = BTreeMap::new();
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
            let cppfile = CppFile::parse(&path)?;
            for inc in cppfile.include_directives() {
                if !inc.quoted {
                    continue;
                }
                let dirs = include_dirs.get(&path).map(Vec::as_slice).unwrap_or(&[]);
                if let Some(target) = resolve_include(&inc.path, &path, dirs) {
                    if !visited.contains(&target) {
                        queue.push_back(target);
                    }
                }
            }
            files.insert(path, cppfile);
        }

        Ok(CppProject {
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

        // Function definitions per file, indexed by qualified name and
        // by leaf name (leaf -> file -> qualified names defined there).
        // `symbols()` walks the whole tree, so each file's declared
        // function names (definitions AND prototypes — the `declared`
        // pass below needs both) are collected once up front rather
        // than recomputed per include-closure member.
        let mut file_defs: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
        let mut defs_by_qualified: BTreeMap<String, BTreeSet<PathBuf>> = BTreeMap::new();
        let mut defs_by_leaf: BTreeMap<String, BTreeMap<PathBuf, BTreeSet<String>>> =
            BTreeMap::new();
        let mut decl_qualified: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
        let mut decl_leaf: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
        // Definition-site ranges per (file, qualified name) for
        // `detail.is_empty()` function symbols — lets
        // `cpp_entity_variant` skip a `symbols()` tree walk per
        // resolved call edge.
        let mut entity_ranges: BTreeMap<PathBuf, BTreeMap<String, Vec<TextRange>>> =
            BTreeMap::new();
        for (path, file) in &self.files {
            let mut names = BTreeSet::new();
            let mut qual_names = BTreeSet::new();
            let mut leaf_names = BTreeSet::new();
            for sym in file.symbols() {
                if sym.kind != SymbolKind::Function {
                    continue;
                }
                let qualified = qualified_name(&sym.name, sym.container.as_deref());
                leaf_names.insert(leaf_name(&qualified).to_string());
                qual_names.insert(qualified.clone());
                if sym.detail.is_empty() {
                    entity_ranges
                        .entry(path.clone())
                        .or_default()
                        .entry(qualified.clone())
                        .or_default()
                        .push(sym.range);
                }
                if sym.detail == "prototype" {
                    continue;
                }
                names.insert(qualified.clone());
                defs_by_qualified
                    .entry(qualified.clone())
                    .or_default()
                    .insert(path.clone());
                graph.functions.insert(entity_id(path, &qualified));
                defs_by_leaf
                    .entry(leaf_name(&qualified).to_string())
                    .or_default()
                    .entry(path.clone())
                    .or_default()
                    .insert(qualified);
            }
            file_defs.insert(path.clone(), names);
            decl_qualified.insert(path.clone(), qual_names);
            decl_leaf.insert(path.clone(), leaf_names);
        }

        // Quoted-`#include` adjacency per file. `include_directives()`
        // walks the whole tree, so collect each file's targets once
        // up front; the per-file closures below then traverse this
        // cheap adjacency instead of re-walking trees per closure
        // member.
        let mut include_edges: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
        for (path, cppfile) in &self.files {
            let dirs = self
                .include_dirs
                .get(path)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let mut targets = Vec::new();
            for inc in cppfile.include_directives() {
                if !inc.quoted {
                    continue;
                }
                if let Some(target) = resolve_include(&inc.path, path, dirs) {
                    targets.push(target);
                }
            }
            include_edges.insert(path.clone(), targets);
        }

        // Per-file include closure plus the function names (qualified
        // and leaf) declared — prototype or definition — anywhere in it.
        let mut closures: BTreeMap<PathBuf, BTreeSet<PathBuf>> = BTreeMap::new();
        let mut declared_qualified: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
        let mut declared_leaf: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
        for path in self.files.keys() {
            let closure = self.include_closure(path, &include_edges);
            let mut qual = BTreeSet::new();
            let mut leaf = BTreeSet::new();
            for member in &closure {
                if let Some(q) = decl_qualified.get(member) {
                    qual.extend(q.iter().cloned());
                }
                if let Some(l) = decl_leaf.get(member) {
                    leaf.extend(l.iter().cloned());
                }
            }
            declared_qualified.insert(path.clone(), qual);
            declared_leaf.insert(path.clone(), leaf);
            closures.insert(path.clone(), closure);
        }

        // Callee-variant cache: `cpp_entity_variant` resolves the
        // definition node per (file, qualified name) — many call
        // sites share the same target, so compute each once.
        let mut callee_variants: HashMap<(PathBuf, String), Variant> = HashMap::new();
        for (path, file) in &self.files {
            for fc in file.call_sites() {
                if fc.name == "<anonymous>" {
                    continue;
                }
                let caller_qualified = qualified_name(&fc.name, fc.container.as_deref());
                let caller_id = entity_id(path, &caller_qualified);
                // The caller's preprocessor variant is per-function,
                // not per-call-site.
                let caller_variant = file
                    .function_node(&fc.range)
                    .map(|n| cpp_variant_for(file, path, &n, defines))
                    .unwrap_or_default();
                for site in &fc.calls {
                    let callee_text = match &site.callee {
                        Callee::Path(p) => p.clone(),
                        Callee::Method { receiver, name } => {
                            format!("{receiver}.{name}")
                        }
                    };
                    let resolved = match &site.callee {
                        Callee::Path(p) if is_qualified_path(p) => self.resolve_path(
                            path,
                            fc.container.as_deref(),
                            p,
                            &file_defs,
                            &defs_by_qualified,
                            &defs_by_leaf,
                            &declared_qualified,
                            &declared_leaf,
                            &closures,
                        ),
                        _ => None,
                    };
                    let (callee, callee_file) = match &resolved {
                        Some((file, qualified)) => {
                            (Some(entity_id(file, qualified)), Some(file.clone()))
                        }
                        None => (None, None),
                    };
                    // An edge holds only where both endpoint functions
                    // are compiled under their preprocessor conditionals;
                    // unresolved edges depend on the caller alone.
                    let callee_variant = match &resolved {
                        Some((file, qualified)) => callee_variants
                            .entry((file.clone(), qualified.clone()))
                            .or_insert_with(|| {
                                cpp_entity_variant(
                                    &self.files,
                                    &entity_ranges,
                                    file,
                                    qualified,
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

    /// Resolve a `Callee::Path` text (`f`, `ns::f`, `Widget::compute`)
    /// for `caller_file`/`caller_container` — see the module docs for
    /// the resolution rules.
    #[allow(clippy::too_many_arguments)]
    fn resolve_path(
        &self,
        caller_file: &Path,
        caller_container: Option<&str>,
        text: &str,
        file_defs: &BTreeMap<PathBuf, BTreeSet<String>>,
        defs_by_qualified: &BTreeMap<String, BTreeSet<PathBuf>>,
        defs_by_leaf: &BTreeMap<String, BTreeMap<PathBuf, BTreeSet<String>>>,
        declared_qualified: &BTreeMap<PathBuf, BTreeSet<String>>,
        declared_leaf: &BTreeMap<PathBuf, BTreeSet<String>>,
        closures: &BTreeMap<PathBuf, BTreeSet<PathBuf>>,
    ) -> Option<DefSite> {
        let text = text.strip_prefix("::").unwrap_or(text);
        if text.contains("::") {
            // Qualified callee: exact qualified-name match.
            if file_defs
                .get(caller_file)
                .is_some_and(|defs| defs.contains(text))
            {
                return Some((caller_file.to_path_buf(), text.to_string()));
            }
            if !declared_qualified
                .get(caller_file)
                .is_some_and(|names| names.contains(text))
            {
                return None;
            }
            let candidates = defs_by_qualified.get(text)?;
            return pick_unique(candidates, caller_file, closures)
                .map(|file| (file, text.to_string()));
        }

        // Bare callee: leaf-name match restricted to containers
        // visible from the caller's scope.
        let mut visible: Vec<DefSite> = Vec::new();
        if let Some(by_file) = defs_by_leaf.get(text) {
            for (file, qualifieds) in by_file {
                for qualified in qualifieds {
                    if scope_visible(container_of(qualified), caller_container) {
                        visible.push((file.clone(), qualified.clone()));
                    }
                }
            }
        }
        if visible.is_empty() {
            return None;
        }

        // Same-file definitions win; among several, the innermost
        // visible container (exact caller scope, then longest prefix,
        // then global) is preferred and ties stay unresolved.
        let same_file: Vec<&DefSite> = visible
            .iter()
            .filter(|(f, _)| f.as_path() == caller_file)
            .collect();
        if !same_file.is_empty() {
            return best_same_file(same_file, caller_container)
                .map(|(_, q)| (caller_file.to_path_buf(), q.clone()));
        }

        // Cross-file: the leaf must be declared in the caller's
        // include closure, then resolve uniquely (closure members
        // preferred over the rest of the link cluster). A file
        // contributing several visible qualified names for the leaf is
        // ambiguous and excluded.
        if !declared_leaf
            .get(caller_file)
            .is_some_and(|names| names.contains(text))
        {
            return None;
        }
        let mut candidate_files: BTreeSet<PathBuf> = BTreeSet::new();
        for (file, _) in &visible {
            let count = visible.iter().filter(|(f, _)| f == file).count();
            if count == 1 {
                candidate_files.insert(file.clone());
            }
        }
        if candidate_files.len() > 1 {
            let closure = closures.get(caller_file);
            let in_closure: Vec<&PathBuf> = candidate_files
                .iter()
                .filter(|f| closure.is_some_and(|c| c.contains(*f)))
                .collect();
            if in_closure.len() == 1 {
                candidate_files = BTreeSet::from([(*in_closure[0]).clone()]);
            } else {
                return None;
            }
        }
        let file = candidate_files.into_iter().next()?;
        let qualified = visible
            .iter()
            .find(|(f, _)| *f == file)
            .map(|(_, q)| q.clone())?;
        Some((file, qualified))
    }

    /// The transitive quoted-include closure of `file`, including the
    /// file itself. Only files loaded into the project are returned.
    /// Transitive quoted-`#include` closure of `file` over `edges`
    /// (precomputed per-file include targets — see
    /// [`CppProject::call_graph_inner`]).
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

/// `container::name` qualified function name (`name` when
/// `container` is `None`/empty).
fn qualified_name(name: &str, container: Option<&str>) -> String {
    match container {
        Some(c) if !c.is_empty() => format!("{c}::{name}"),
        _ => name.to_string(),
    }
}

/// The leaf (last `::` segment) of a qualified name.
fn leaf_name(qualified: &str) -> &str {
    qualified.rsplit("::").next().unwrap_or(qualified)
}

/// The container portion of a qualified name (`""` at global scope).
fn container_of(qualified: &str) -> &str {
    qualified.rfind("::").map(|i| &qualified[..i]).unwrap_or("")
}

/// Whether `container` (a candidate definition's scope) is visible
/// from `caller_container`: the global scope always is; otherwise the
/// candidate's scope must be a prefix of the caller's scope chain —
/// approximating C++ unqualified lookup without using-directives or
/// ADL.
fn scope_visible(container: &str, caller_container: Option<&str>) -> bool {
    if container.is_empty() {
        return true;
    }
    let Some(caller) = caller_container else {
        return false;
    };
    caller == container || caller.starts_with(&format!("{container}::"))
}

/// Pick the best same-file bare-name candidate: exact caller-container
/// match first, then the longest visible prefix container, then global
/// scope. Returns `None` on ties (ambiguous).
fn best_same_file<'a>(
    candidates: Vec<&'a DefSite>,
    caller_container: Option<&str>,
) -> Option<&'a DefSite> {
    let caller = caller_container.unwrap_or("");
    // Rank: (tier, container depth). Exact scope match wins outright;
    // among visible prefix containers the deepest (innermost) wins.
    let rank = |qualified: &str| -> (u8, usize) {
        let container = container_of(qualified);
        if container == caller {
            (2, usize::MAX)
        } else if scope_visible(container, caller_container) {
            (1, container.split("::").count())
        } else {
            (0, 0)
        }
    };
    let mut ranked: Vec<(&DefSite, (u8, usize))> =
        candidates.iter().map(|d| (*d, rank(&d.1))).collect();
    ranked.sort_by_key(|(_, r)| std::cmp::Reverse(*r));
    let best = ranked.first()?.1;
    if ranked.iter().filter(|(_, r)| *r == best).count() > 1 {
        return None;
    }
    Some(ranked.first().unwrap().0)
}

/// Choose one file from `candidates`: a single candidate wins;
/// multiple candidates resolve only when exactly one lies inside the
/// caller's include closure.
fn pick_unique(
    candidates: &BTreeSet<PathBuf>,
    caller_file: &Path,
    closures: &BTreeMap<PathBuf, BTreeSet<PathBuf>>,
) -> Option<PathBuf> {
    if candidates.len() == 1 {
        return candidates.iter().next().cloned();
    }
    let closure = closures.get(caller_file);
    let in_closure: Vec<&PathBuf> = candidates
        .iter()
        .filter(|f| closure.is_some_and(|c| c.contains(*f)))
        .collect();
    if in_closure.len() == 1 {
        return Some((*in_closure[0]).clone());
    }
    None
}

/// The preprocessor-conditional [`Variant`] of the function `qualified`
/// defined in `file`, or the agnostic variant when no definition or
/// function node is found.
fn cpp_entity_variant(
    files: &BTreeMap<PathBuf, CppFile>,
    entity_ranges: &BTreeMap<PathBuf, BTreeMap<String, Vec<TextRange>>>,
    file: &Path,
    qualified: &str,
    defines: Option<&BTreeMap<PathBuf, BTreeSet<String>>>,
) -> Variant {
    let Some(cppfile) = files.get(file) else {
        return Variant::agnostic();
    };
    let Some(ranges) = entity_ranges.get(file).and_then(|m| m.get(qualified)) else {
        return Variant::agnostic();
    };
    ranges
        .iter()
        .find_map(|r| cppfile.function_node(r))
        .map(|node| cpp_variant_for(cppfile, file, &node, defines))
        .unwrap_or_default()
}

/// [`CppFile::variant_for`] for `node` in `path`, evaluated against the
/// file's compile-command defines when present.
fn cpp_variant_for(
    file: &CppFile,
    path: &Path,
    node: &tree_sitter::Node,
    defines: Option<&BTreeMap<PathBuf, BTreeSet<String>>>,
) -> Variant {
    match defines.and_then(|d| d.get(path)) {
        Some(set) => file.variant_for_with_defines(node, set),
        None => file.variant_for(node),
    }
}

/// Whether `text` is a `::`-separated path of C++ identifiers — the
/// only `Path` callees eligible for resolution (leading `::` allowed).
fn is_qualified_path(text: &str) -> bool {
    let text = text.strip_prefix("::").unwrap_or(text);
    !text.is_empty()
        && text.split("::").all(|seg| {
            let mut chars = seg.chars();
            match chars.next() {
                Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
                _ => return false,
            }
            chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

fn entity_id(file: &Path, entity: &str) -> String {
    strata_core::entity::function_entity_id(file, entity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn fixture(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/cpp-sample")
            .join(rel)
    }

    fn temp_project(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "strata-cppproj-{tag}-{}-{}",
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
        let project = CppProject::load(&fixture("src/main.cpp")).unwrap();
        // The single sibling .cpp plus the quoted header reached via
        // the ancestor `include/` fallback.
        assert_eq!(project.files.len(), 2);
        assert!(project
            .files
            .contains_key(&fixture("src/main.cpp").canonicalize().unwrap()));
        assert!(project
            .files
            .contains_key(&fixture("include/util.h").canonicalize().unwrap()));
    }

    #[test]
    fn quoted_include_uses_compile_command_include_dirs() {
        let dir = temp_project("include-dirs");
        let third_party = dir.join("third_party");
        std::fs::create_dir_all(&third_party).unwrap();
        std::fs::write(
            dir.join("src").join("main.cpp"),
            "#include \"foo.hpp\"\nint main() { return foo(); }\n",
        )
        .unwrap();
        std::fs::write(
            third_party.join("foo.hpp"),
            "inline int foo() { return 1; }\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("compile_commands.json"),
            r#"[{"directory": ".", "file": "src/main.cpp",
                 "arguments": ["c++", "-Ithird_party", "-c", "src/main.cpp"]}]"#,
        )
        .unwrap();

        let project = CppProject::load(&dir.join("src").join("main.cpp")).unwrap();
        let header = third_party.join("foo.hpp").canonicalize().unwrap();
        assert!(
            project.files.contains_key(&header),
            "compile-command -I directory should resolve the quoted include"
        );
        let graph = project.call_graph();
        let e = edge(&graph, "main.cpp::main", "foo");
        assert!(e.callee.as_deref().unwrap().ends_with("foo.hpp::foo"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_template_and_qualified_calls() {
        let project = CppProject::load(&fixture("src/main.cpp")).unwrap();
        let graph = project.call_graph();
        // `identity<int>(LIMIT)` records `identity` and resolves to the
        // template definition in the same file.
        let e = edge(&graph, "main.cpp::main", "identity");
        assert!(e.callee.as_deref().unwrap().ends_with("main.cpp::identity"));
        // `ns::clamp(...)` resolves by qualified name to the namespace
        // definition in the same file.
        let e = edge(&graph, "main.cpp::main", "ns::clamp");
        assert!(e
            .callee
            .as_deref()
            .unwrap()
            .ends_with("main.cpp::ns::clamp"));
        // `w.compute(...)` is a receiver call — unresolved without
        // type information.
        let e = edge(&graph, "main.cpp::main", "w.compute");
        assert_eq!(e.callee, None);
    }

    #[test]
    fn resolves_out_of_line_method_and_namespace_calls() {
        let dir = std::env::temp_dir().join(format!("strata-cppproj-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("include")).unwrap();
        std::fs::write(
            dir.join("src/widget.cpp"),
            "#include \"widget.h\"\nint Widget::compute(int x) { return helper(x) + ns::util(x); }\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("include/widget.h"),
            "#pragma once\nnamespace ns { int util(int); }\nstruct Widget { int compute(int); };\nint helper(int);\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("src/util.cpp"),
            "#include \"widget.h\"\nnamespace ns { int util(int x) { return x * 2; } }\nint helper(int x) { return x + 1; }\n",
        )
        .unwrap();

        let project = CppProject::load(&dir.join("src/widget.cpp")).unwrap();
        let graph = project.call_graph();

        // Bare `helper` resolves across the link cluster via the
        // header declaration; `ns::util` resolves by qualified name.
        let e = edge(&graph, "widget.cpp::Widget::compute", "helper");
        assert!(e.callee.as_deref().unwrap().ends_with("util.cpp::helper"));
        let e = edge(&graph, "widget.cpp::Widget::compute", "ns::util");
        assert!(e.callee.as_deref().unwrap().ends_with("util.cpp::ns::util"));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bare_call_respects_container_visibility() {
        let dir = std::env::temp_dir().join(format!("strata-cppvis-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("lib.cpp"),
            "int glob() { return 0; }\nnamespace ns { int inner() { return glob(); } }\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("other.cpp"),
            "namespace other { int hidden() { return 1; } }\nint caller() { return hidden(); }\n",
        )
        .unwrap();

        let project = CppProject::load(&dir.join("lib.cpp")).unwrap();
        let graph = project.call_graph();
        // `glob` is global: visible from `ns::inner`.
        let e = edge(&graph, "lib.cpp::ns::inner", "glob");
        assert!(e.callee.is_some());

        let project = CppProject::load(&dir.join("other.cpp")).unwrap();
        let graph = project.call_graph();
        // `hidden` lives in `other::`, invisible to global `caller`.
        let e = edge(&graph, "other.cpp::caller", "hidden");
        assert_eq!(e.callee, None);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn ambiguous_definitions_stay_unresolved() {
        let dir = std::env::temp_dir().join(format!("strata-cppamb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.cpp"), "int dup() { return 1; }\n").unwrap();
        std::fs::write(dir.join("b.cpp"), "int dup() { return 2; }\n").unwrap();
        std::fs::write(
            dir.join("c.cpp"),
            "int dup();\nint caller() { return dup(); }\n",
        )
        .unwrap();

        let project = CppProject::load(&dir.join("c.cpp")).unwrap();
        let graph = project.call_graph();
        let e = edge(&graph, "c.cpp::caller", "dup");
        // Two candidate definitions, neither in the caller's include
        // closure: ambiguous, so unresolved rather than guessed.
        assert_eq!(e.callee, None);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edges_carry_merged_preproc_variants() {
        let dir = std::env::temp_dir().join(format!("strata-cppvar-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("lib.cpp"),
            "#ifdef LINUX\nint gated() { return plain(); }\n#endif\nint plain() { return 1; }\nint caller() { return gated() + plain(); }\n",
        )
        .unwrap();

        let project = CppProject::load(&dir.join("lib.cpp")).unwrap();
        let graph = project.call_graph();

        let e = edge(&graph, "lib.cpp::caller", "gated");
        assert!(e.variant.features.contains("LINUX"));
        let e = edge(&graph, "lib.cpp::gated", "plain");
        assert!(e.variant.features.contains("LINUX"));
        let e = edge(&graph, "lib.cpp::caller", "plain");
        assert!(e.variant.is_agnostic());

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edges_with_defines_resolve_preproc_atoms() {
        let dir = std::env::temp_dir().join(format!("strata-cppdefs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("lib.cpp"),
            "#ifdef LINUX\nint gated() { return plain(); }\n#else\nint gated() { return 0; }\n#endif\nint plain() { return 1; }\nint caller() { return gated() + plain(); }\n",
        )
        .unwrap();

        let entry = dir.join("lib.cpp");
        let project = CppProject::load(&entry).unwrap();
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
