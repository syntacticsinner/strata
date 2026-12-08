//! Go project-level (Tier 3-lite) resolution: package discovery via
//! `go.mod`, import bindings, and call-graph extraction.
//!
//! [`GoProject::load`] takes an entry `.go` file and treats its parent
//! directory as the entry package. It walks upward to find the nearest
//! `go.mod` (parsing only the `module <path>` line) and maps import
//! paths under that module path to directories, loading every `.go`
//! file in each resolved package. Imports are followed transitively
//! until no new packages are found.
//!
//! # Documented resolution subset
//!
//! - Each directory is treated as a single package (Go's convention);
//!   `_test.go` files and external `foo_test` packages are not
//!   distinguished.
//! - `import "path"` binds the target package's declared name (its
//!   `package` clause), or the explicit alias when one is written.
//!   Dot (`.`) and blank (`_`) imports bind no usable name.
//! - Bare `f()` calls resolve to a same-package function (any file in
//!   the caller's directory).
//! - `pkg.F()` resolves when `pkg` is an import binding and `F` is a
//!   function in that package.
//! - `Type.M()` resolves as a method expression when `Type` is declared
//!   in the caller's package; `pkg.Type.M()` resolves likewise through
//!   an import binding.
//!
//! Everything else — stdlib/external imports, method calls on
//! variables (`x.M()`, no type information), dot-imported names,
//! function values, and builtins — is recorded as unresolved rather
//! than guessed.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};

use crate::callgraph::{CallEdge, CallGraph};
use crate::go::build;
use crate::go::GoFile;
use crate::model::{Callee, Import, SymbolKind};

/// A loaded Go project: all discovered `.go` files plus the module
/// mapping and per-package file groups.
pub struct GoProject {
    /// Entry file the project was loaded from (canonicalized).
    pub root: PathBuf,
    /// Directory of the entry file — the entry package.
    pub dir: PathBuf,
    /// Module path declared by the nearest `go.mod`, when found.
    pub module_path: Option<String>,
    /// Directory containing that `go.mod`.
    pub module_root: Option<PathBuf>,
    /// All loaded files keyed by canonicalized absolute path.
    pub files: BTreeMap<PathBuf, GoFile>,
    /// Package directory -> member file paths (canonicalized).
    pub packages: BTreeMap<PathBuf, Vec<PathBuf>>,
}

impl GoProject {
    /// Load a Go project from an entry `.go` file. The file's parent
    /// directory is the entry package; imports under the enclosing
    /// module are followed transitively.
    pub fn load(entry: &Path) -> io::Result<Self> {
        let entry = entry.canonicalize()?;
        let dir = entry
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));

        let (module_path, module_root) = find_module(&dir);

        let mut files: BTreeMap<PathBuf, GoFile> = BTreeMap::new();
        let mut packages: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
        let mut visited_dirs: BTreeSet<PathBuf> = BTreeSet::new();
        let mut queue = VecDeque::from([dir.clone()]);

        while let Some(pkg_dir) = queue.pop_front() {
            let canon_dir = pkg_dir.canonicalize().unwrap_or(pkg_dir);
            if !visited_dirs.insert(canon_dir.clone()) {
                continue;
            }
            let mut members = Vec::new();
            let entries = match std::fs::read_dir(&canon_dir) {
                Ok(e) => e,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let is_go = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e == "go");
                if !is_go || !path.is_file() {
                    continue;
                }
                let canon = path.canonicalize().unwrap_or(path);
                members.push(canon.clone());
                if !files.contains_key(&canon) {
                    files.insert(canon.clone(), GoFile::parse(&canon)?);
                }
            }
            members.sort();
            if members.is_empty() {
                continue;
            }
            // Follow imports of every file in this package.
            let mut next = Vec::new();
            for member in &members {
                if let Some(file) = files.get(member) {
                    for import in file.imports() {
                        if let Some(target) =
                            resolve_import(&import, module_path.as_deref(), module_root.as_deref())
                        {
                            next.push(target);
                        }
                    }
                }
            }
            packages.insert(canon_dir, members);
            for target in next {
                queue.push_back(target);
            }
        }

        // The entry file itself may live outside any discovered dir if
        // it was not a .go sibling — ensure it is loaded.
        if !files.contains_key(&entry) {
            files.insert(entry.clone(), GoFile::parse(&entry)?);
            packages
                .entry(dir.canonicalize().unwrap_or_else(|_| dir.clone()))
                .or_default()
                .push(entry.clone());
        }

        Ok(GoProject {
            root: entry,
            dir,
            module_path,
            module_root,
            files,
            packages,
        })
    }

    /// Build the project call graph: resolve every call site in every
    /// loaded file against package/import bindings.
    pub fn call_graph(&self) -> CallGraph {
        let mut graph = CallGraph::default();
        // package dir -> [(file, FuncInfo)]
        let mut pkg_funcs: BTreeMap<PathBuf, Vec<(PathBuf, FuncInfo)>> = BTreeMap::new();
        // file -> import bindings: local name -> package dir
        let mut per_file: BTreeMap<PathBuf, BTreeMap<String, PathBuf>> = BTreeMap::new();

        for (path, file) in &self.files {
            let pkg_dir = package_dir(path);
            let funcs: Vec<FuncInfo> = file
                .call_sites()
                .iter()
                .map(|fc| FuncInfo {
                    entity: entity_name(fc.container.as_deref(), &fc.name),
                })
                .collect();
            for f in &funcs {
                graph.functions.insert(entity_id(path, &f.entity));
                pkg_funcs
                    .entry(pkg_dir.clone())
                    .or_default()
                    .push((path.clone(), f.clone()));
            }
            per_file.insert(path.clone(), self.import_bindings(path));
        }

        for (path, file) in &self.files {
            let Some(bindings) = per_file.get(path) else {
                continue;
            };
            let pkg_dir = package_dir(path);
            for fc in file.call_sites() {
                let entity = entity_name(fc.container.as_deref(), &fc.name);
                let caller_id = entity_id(path, &entity);
                for site in &fc.calls {
                    let callee_text = match &site.callee {
                        Callee::Path(p) => p.clone(),
                        Callee::Method { receiver, name } => format!("{receiver}.{name}"),
                    };
                    let resolved = match &site.callee {
                        Callee::Path(name) => self.resolve_path(&pkg_dir, &pkg_funcs, name),
                        Callee::Method { receiver, name } => {
                            self.resolve_selector(&pkg_dir, &pkg_funcs, bindings, receiver, name)
                        }
                    };
                    let (callee, callee_file) = match resolved {
                        Some((file, entity)) => (Some(entity_id(&file, &entity)), Some(file)),
                        None => (None, None),
                    };
                    // An edge holds only where both endpoint files are
                    // built; unresolved edges depend on the caller alone.
                    let caller_variant = self
                        .files
                        .get(path)
                        .map(|f| f.build_variant())
                        .unwrap_or_default();
                    let callee_variant = callee_file
                        .as_ref()
                        .and_then(|f| self.files.get(f))
                        .map(|f| f.build_variant())
                        .unwrap_or_default();
                    let edge_variant = caller_variant
                        .merge(&callee_variant)
                        .unwrap_or_else(build::unsatisfiable);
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

    /// Local name -> package directory bindings for one file's imports.
    /// Aliased imports bind the alias; unaliased imports bind the target
    /// package's declared name. Dot and blank imports bind nothing.
    fn import_bindings(&self, file: &Path) -> BTreeMap<String, PathBuf> {
        let mut out = BTreeMap::new();
        let Some(go_file) = self.files.get(file) else {
            return out;
        };
        for import in go_file.imports() {
            let Some(dir) = resolve_import(
                &import,
                self.module_path.as_deref(),
                self.module_root.as_deref(),
            ) else {
                continue;
            };
            let canon = dir.canonicalize().unwrap_or(dir);
            let local = match &import.alias {
                Some(a) if a != "." && a != "_" => a.clone(),
                Some(_) => continue,
                None => self
                    .package_name(&canon)
                    .unwrap_or_else(|| package_name_from_path(&import.module)),
            };
            out.insert(local, canon);
        }
        out
    }

    /// Declared `package` name of the package in `dir`, if loaded.
    fn package_name(&self, dir: &Path) -> Option<String> {
        self.packages
            .get(dir)?
            .iter()
            .find_map(|f| self.files.get(f).and_then(|gf| gf.package_name()))
    }

    /// Resolve a bare call `name(...)` to a same-package function.
    fn resolve_path(
        &self,
        pkg_dir: &Path,
        pkg_funcs: &BTreeMap<PathBuf, Vec<(PathBuf, FuncInfo)>>,
        name: &str,
    ) -> Option<(PathBuf, String)> {
        let members = pkg_funcs.get(pkg_dir)?;
        for (file, f) in members {
            // Only free functions are callable unqualified; methods
            // have a `Type::` entity prefix.
            if f.entity == name {
                return Some((file.clone(), f.entity.clone()));
            }
        }
        None
    }

    /// Resolve `recv.name(...)`:
    ///
    /// 1. `pkg.F()` — `recv` is an import binding, `F` a package function.
    /// 2. `pkg.Type.M()` — `recv` is `pkg.Type`, a method in that package.
    /// 3. `Type.M()` — `recv` is a type declared in the caller's package
    ///    (method expression).
    fn resolve_selector(
        &self,
        pkg_dir: &Path,
        pkg_funcs: &BTreeMap<PathBuf, Vec<(PathBuf, FuncInfo)>>,
        bindings: &BTreeMap<String, PathBuf>,
        receiver: &str,
        name: &str,
    ) -> Option<(PathBuf, String)> {
        // `pkg.Type.M(...)`: receiver is `pkg.Type`.
        if let Some((pkg, ty)) = receiver.split_once('.') {
            if let Some(dir) = bindings.get(pkg) {
                return self.find_method(dir, pkg_funcs, ty, name);
            }
            return None;
        }

        // `pkg.F(...)`: receiver is an imported package name/alias.
        if let Some(dir) = bindings.get(receiver) {
            return self.find_function(dir, pkg_funcs, name);
        }

        // `Type.M(...)`: method expression on a same-package type.
        self.find_method(pkg_dir, pkg_funcs, receiver, name)
            .filter(|_| self.type_declared(pkg_dir, receiver))
    }

    /// Find free function `name` in package `dir`.
    fn find_function(
        &self,
        dir: &Path,
        pkg_funcs: &BTreeMap<PathBuf, Vec<(PathBuf, FuncInfo)>>,
        name: &str,
    ) -> Option<(PathBuf, String)> {
        let canon = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        let members = pkg_funcs.get(&canon).or_else(|| pkg_funcs.get(dir))?;
        for (file, f) in members {
            if f.entity == name {
                return Some((file.clone(), f.entity.clone()));
            }
        }
        None
    }

    /// Find method `Type::name` in package `dir`.
    fn find_method(
        &self,
        dir: &Path,
        pkg_funcs: &BTreeMap<PathBuf, Vec<(PathBuf, FuncInfo)>>,
        ty: &str,
        name: &str,
    ) -> Option<(PathBuf, String)> {
        let canon = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        let members = pkg_funcs.get(&canon).or_else(|| pkg_funcs.get(dir))?;
        let entity = format!("{ty}::{name}");
        for (file, f) in members {
            if f.entity == entity {
                return Some((file.clone(), f.entity.clone()));
            }
        }
        None
    }

    /// Whether `name` is a type declared in package `dir`.
    fn type_declared(&self, dir: &Path, name: &str) -> bool {
        self.packages.get(dir).is_some_and(|members| {
            members.iter().any(|f| {
                self.files.get(f).is_some_and(|gf| {
                    gf.symbols().iter().any(|s| {
                        matches!(
                            s.kind,
                            SymbolKind::Struct | SymbolKind::Trait | SymbolKind::TypeAlias
                        ) && s.name == name
                    })
                })
            })
        })
    }
}

/// A function (free or method) known within one file.
#[derive(Debug, Clone)]
struct FuncInfo {
    /// `name` for functions, `Type::name` for methods.
    entity: String,
}

fn entity_name(container: Option<&str>, name: &str) -> String {
    match container {
        Some(c) if !c.is_empty() => format!("{c}::{name}"),
        _ => name.to_string(),
    }
}

fn entity_id(file: &Path, entity: &str) -> String {
    strata_core::entity::function_entity_id(file, entity)
}

fn package_dir(file: &Path) -> PathBuf {
    file.parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
        .canonicalize()
        .unwrap_or_else(|_| {
            file.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."))
        })
}

/// Walk upward from `dir` to find the nearest `go.mod`; return its
/// module path and directory.
fn find_module(dir: &Path) -> (Option<String>, Option<PathBuf>) {
    let mut cur = Some(dir);
    while let Some(d) = cur {
        let gomod = d.join("go.mod");
        if gomod.is_file() {
            if let Ok(text) = std::fs::read_to_string(&gomod) {
                for line in text.lines() {
                    let line = line.trim();
                    if let Some(rest) = line.strip_prefix("module") {
                        let path = rest.trim().trim_matches('"');
                        if !path.is_empty() {
                            return (Some(path.to_string()), Some(d.to_path_buf()));
                        }
                    }
                }
            }
            return (None, Some(d.to_path_buf()));
        }
        cur = d.parent();
    }
    (None, None)
}

/// Map an import path to a directory under the module root. Returns
/// `None` for stdlib/external paths and when no module was found.
fn resolve_import(
    import: &Import,
    module_path: Option<&str>,
    module_root: Option<&Path>,
) -> Option<PathBuf> {
    let (mp, root) = (module_path?, module_root?);
    let path = import.module.as_str();
    let rel = if path == mp {
        ""
    } else {
        path.strip_prefix(mp)?.strip_prefix('/')?
    };
    let dir = if rel.is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    };
    dir.is_dir().then_some(dir)
}

/// Fallback binding name: last path segment of the import path.
fn package_name_from_path(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn fixture(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/go-sample")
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
    fn loads_module_and_packages() {
        let project = GoProject::load(&fixture("main.go")).unwrap();
        assert_eq!(project.module_path.as_deref(), Some("example.com/gosample"));
        // Entry package + the imported internal/transform package.
        assert_eq!(project.packages.len(), 2);
        assert!(project.files.len() >= 2);
    }

    #[test]
    fn resolves_cross_package_call() {
        let project = GoProject::load(&fixture("main.go")).unwrap();
        let graph = project.call_graph();
        let e = edge(&graph, "main.go::main", "transform.TransformRecord");
        let expected = strata_core::entity::function_entity_id(
            fixture("internal/transform/transform.go")
                .canonicalize()
                .unwrap(),
            "TransformRecord",
        );
        assert_eq!(e.callee.as_deref(), Some(expected.as_str()));
    }

    #[test]
    fn resolves_same_package_call() {
        let project = GoProject::load(&fixture("main.go")).unwrap();
        let graph = project.call_graph();
        let e = edge(&graph, "main.go::main", "helper");
        assert!(e.callee.as_deref().unwrap().ends_with("main.go::helper"));
    }

    #[test]
    fn records_unresolved_stdlib_and_method_on_var() {
        let project = GoProject::load(&fixture("main.go")).unwrap();
        let graph = project.call_graph();
        let e = edge(&graph, "main.go::helper", "fmt.Println");
        assert_eq!(e.callee, None);
        // transform.go's `r.Format()`-style receiver calls: `strings.ToUpper`
        // is stdlib -> unresolved.
        let e2 = edge(&graph, "transform.go::Record::Format", "strings.ToUpper");
        assert_eq!(e2.callee, None);
    }

    #[test]
    fn resolves_method_expression_on_local_type() {
        let src =
            "package p\n\ntype R struct{}\n\nfunc (r R) M() {}\n\nfunc caller() {\n\tR.M(R{})\n}\n";
        let dir = std::env::temp_dir().join(format!("strata-go-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("lib.go");
        std::fs::write(&file, src).unwrap();
        let project = GoProject::load(&file).unwrap();
        let graph = project.call_graph();
        let e = edge(&graph, "lib.go::caller", "R.M");
        assert!(e.callee.as_deref().unwrap().ends_with("lib.go::R::M"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edges_carry_merged_file_variants() {
        let dir = std::env::temp_dir().join(format!("strata-go-var-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("a_linux.go"),
            "//go:build linux\n\npackage p\n\nfunc caller() {\n\thelper()\n\twinonly()\n}\n",
        )
        .unwrap();
        std::fs::write(dir.join("b.go"), "package p\n\nfunc helper() {}\n").unwrap();
        std::fs::write(
            dir.join("c_windows.go"),
            "//go:build windows\n\npackage p\n\nfunc winonly() {}\n\nfunc other() {\n\twinonly()\n\thelper()\n}\n",
        )
        .unwrap();
        let project = GoProject::load(&dir.join("a_linux.go")).unwrap();
        let graph = project.call_graph();

        // linux caller -> unconstrained callee: platform linux.
        let e = edge(&graph, "a_linux.go::caller", "helper");
        assert_eq!(e.variant.platform.as_deref(), Some("linux"));
        // windows caller -> unconstrained callee: platform windows.
        let e = edge(&graph, "c_windows.go::other", "helper");
        assert_eq!(e.variant.platform.as_deref(), Some("windows"));
        // linux caller -> windows callee: constraints conflict.
        let e = edge(&graph, "a_linux.go::caller", "winonly");
        assert!(e.variant.features.contains("go:build:unsatisfiable"));
        // windows caller -> windows callee: platform windows.
        let e = edge(&graph, "c_windows.go::other", "winonly");
        assert_eq!(e.variant.platform.as_deref(), Some("windows"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
