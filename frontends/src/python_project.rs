//! Python project-level (Tier 3-lite) resolution: module map, import
//! bindings, and call-graph extraction.
//!
//! [`PythonProject::load`] takes an entry script, treats its parent
//! directory as the project root, and discovers every `.py` file beneath
//! it (skipping dot-directories and `__pycache__`). Each file maps to a
//! dotted module name from its relative path (`pkg/mod.py` -> `pkg.mod`,
//! `pkg/__init__.py` -> `pkg`).
//!
//! # Documented resolution subset
//!
//! - `import a.b [as x]` binds `a` (or `x`) to a module path.
//! - `from a.b import c [as d]` binds `d` to submodule `a.b.c` when it
//!   exists, else to symbol `c` in module `a.b`.
//! - Relative `from . import x` / `from ..pkg import y` resolve against
//!   the importing file's package (`__init__.py` files are their own
//!   package).
//! - Calls resolve through those bindings plus same-file functions,
//!   `self.`/`cls.` methods, and `Class.method(...)` paths.
//!
//! Everything else — external/stdlib modules, `importlib`/`__import__`,
//! star imports, class constructors, calls on arbitrary receivers — is
//! recorded as unresolved rather than guessed. The whole directory is
//! treated as one module namespace (a `sys.path` approximation): a
//! script in a subdirectory can resolve top-level modules that would
//! not be importable at runtime.

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};

use strata_core::variant::Variant;

use crate::callgraph::{CallEdge, CallGraph};
use crate::model::{Callee, SymbolKind};
use crate::python::PythonFile;

/// A name bound by an import statement in one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Binding {
    /// Local name refers to a module (dotted path).
    Module(String),
    /// Local name refers to `name` inside module `module`.
    Symbol { module: String, name: String },
}

/// A loaded Python project: all discovered `.py` files plus the module
/// map and per-file import bindings.
pub struct PythonProject {
    /// Entry script the project was loaded from.
    pub root: PathBuf,
    /// Project root directory (the script's parent).
    pub dir: PathBuf,
    /// All discovered files keyed by canonicalized absolute path.
    pub files: BTreeMap<PathBuf, PythonFile>,
    /// Dotted module name -> file (`""` is never a key).
    pub modules: BTreeMap<String, PathBuf>,
}

impl PythonProject {
    /// Load a Python project from an entry script. The script's parent
    /// directory is scanned recursively for `.py` files.
    pub fn load(script: &Path) -> io::Result<Self> {
        let script = script.canonicalize()?;
        let dir = script
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));

        let mut files = BTreeMap::new();
        let mut modules = BTreeMap::new();
        let mut queue = VecDeque::from([dir.clone()]);
        let mut py_files = Vec::new();
        while let Some(d) = queue.pop_front() {
            let entries = match std::fs::read_dir(&d) {
                Ok(e) => e,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if path.is_dir() {
                    if !name.starts_with('.') && name != "__pycache__" {
                        queue.push_back(path);
                    }
                } else if name.ends_with(".py") {
                    py_files.push(path);
                }
            }
        }
        py_files.sort();

        for path in py_files {
            let canon = path.canonicalize().unwrap_or(path);
            let module = module_name(&dir, &canon);
            if module.is_empty() {
                continue;
            }
            modules.entry(module).or_insert_with(|| canon.clone());
            if let std::collections::btree_map::Entry::Vacant(entry) = files.entry(canon.clone()) {
                entry.insert(PythonFile::parse(&canon)?);
            }
        }

        Ok(PythonProject {
            root: script,
            dir,
            files,
            modules,
        })
    }

    /// Dotted module name for a file, or `None` if outside the project.
    pub fn module_of(&self, file: &Path) -> Option<&str> {
        let canon = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
        self.modules
            .iter()
            .find(|(_, p)| **p == canon)
            .map(|(m, _)| m.as_str())
    }

    /// Import bindings for one file: local name -> [`Binding`].
    /// Star imports and unresolvable relative levels produce no
    /// bindings (calls through them stay unresolved).
    #[doc(hidden)]
    pub fn bindings(&self, file: &Path) -> BTreeMap<String, Binding> {
        let mut out = BTreeMap::new();
        let py_file = match self.files.get(file) {
            Some(f) => f,
            None => return out,
        };
        for import in py_file.imports() {
            if import.wildcard {
                continue;
            }
            if import.names.is_empty() && import.level == 0 {
                // Plain `import a.b [as x]`: binds the alias or the first
                // dotted segment to the module.
                if let Some(a) = &import.alias {
                    out.insert(a.clone(), Binding::Module(import.module.clone()));
                } else if let Some(top) = import.module.split('.').next() {
                    out.insert(top.to_string(), Binding::Module(top.to_string()));
                }
                continue;
            }
            // `from <dots><module> import ...`: an empty module with a
            // nonzero level is a bare relative import (`from . import x`).
            let module = if import.module.is_empty() {
                None
            } else {
                Some(import.module.as_str())
            };
            let Some(base) = self.resolve_from_base(file, import.level, module) else {
                continue;
            };
            for n in &import.names {
                let candidate = join_module(&base, &n.name);
                let binding = if self.modules.contains_key(&candidate) {
                    Binding::Module(candidate)
                } else {
                    Binding::Symbol {
                        module: base.clone(),
                        name: n.name.clone(),
                    }
                };
                let bound = n.alias.clone().unwrap_or_else(|| n.name.clone());
                out.insert(bound, binding);
            }
        }
        out
    }

    /// Absolute module path targeted by a `from` import: `level` dots
    /// ascend from the importing file's package, then `module` is
    /// appended. `None` when the relative level escapes the package.
    fn resolve_from_base(&self, file: &Path, level: usize, module: Option<&str>) -> Option<String> {
        if level == 0 {
            return module.map(str::to_string).or_else(|| Some(String::new()));
        }
        let mod_name = self.module_of(file)?;
        let mut parts: Vec<&str> = mod_name.split('.').filter(|s| !s.is_empty()).collect();
        // `__init__.py` files are their own package; other modules drop
        // their last segment.
        let is_init = file
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == "__init__.py");
        if !is_init {
            parts.pop();
        }
        // `level` dots: 1 = current package, each extra dot ascends one.
        let ascend = level.saturating_sub(1);
        if ascend > parts.len() {
            return None;
        }
        parts.truncate(parts.len() - ascend);
        let mut base = parts.join(".");
        if let Some(m) = module {
            if !m.is_empty() {
                if !base.is_empty() {
                    base.push('.');
                }
                base.push_str(m);
            }
        }
        Some(base)
    }

    /// Build the project call graph: resolve every call site in every
    /// discovered file against import bindings and same-file scopes.
    pub fn call_graph(&self) -> CallGraph {
        let mut graph = CallGraph::default();
        let mut per_file: BTreeMap<PathBuf, (Vec<FuncInfo>, BTreeMap<String, Binding>)> =
            BTreeMap::new();

        for (path, file) in &self.files {
            let funcs: Vec<FuncInfo> = file
                .call_sites()
                .iter()
                .map(|fc| FuncInfo {
                    name: fc.name.clone(),
                    entity: entity_name(fc.container.as_deref(), &fc.name),
                    container: fc.container.clone(),
                })
                .collect();
            for f in &funcs {
                graph.functions.insert(entity_id(path, &f.entity));
            }
            per_file.insert(path.clone(), (funcs, self.bindings(path)));
        }

        for (path, file) in &self.files {
            let Some((funcs, file_bindings)) = per_file.get(path) else {
                continue;
            };
            for fc in file.call_sites() {
                let entity = entity_name(fc.container.as_deref(), &fc.name);
                let caller_id = entity_id(path, &entity);
                for site in &fc.calls {
                    let callee_text = match &site.callee {
                        Callee::Path(p) => p.clone(),
                        Callee::Method { receiver, name } => format!("{receiver}.{name}"),
                    };
                    let resolved = match &site.callee {
                        Callee::Path(p) => self.resolve_path(path, funcs, file_bindings, p),
                        Callee::Method { receiver, name } => {
                            if receiver == "self" || receiver == "cls" {
                                self.resolve_self_method(path, funcs, &fc.container, name)
                            } else {
                                None
                            }
                        }
                    };
                    let (callee, callee_file) = match resolved {
                        Some((file, entity)) => (Some(entity_id(&file, &entity)), Some(file)),
                        None => (None, None),
                    };
                    graph.edges.push(CallEdge {
                        caller: caller_id.clone(),
                        caller_file: path.clone(),
                        callee_text,
                        callee,
                        callee_file,
                        row: site.range.start_row,
                        col: site.range.start_col,
                        variant: Variant::agnostic(),
                        candidates: Vec::new(),
                    });
                }
            }
        }
        graph.attach_unresolved_candidates();
        graph
    }

    /// Resolve a path callee (`name`, `mod.func`, `a.b.c.func`,
    /// `Class.method`) to a function entity in some project file.
    fn resolve_path(
        &self,
        from_file: &Path,
        funcs: &[FuncInfo],
        bindings: &BTreeMap<String, Binding>,
        path: &str,
    ) -> Option<(PathBuf, String)> {
        let segments: Vec<&str> = path.split('.').filter(|s| !s.is_empty()).collect();
        if segments.is_empty() {
            return None;
        }

        if segments.len() == 1 {
            let name = segments[0];
            // Same-file free function first, then `from X import name`.
            if let Some(f) = funcs.iter().find(|f| f.entity == name) {
                return Some((from_file.to_path_buf(), f.entity.clone()));
            }
            if let Some(Binding::Symbol { module, name: sym }) = bindings.get(name) {
                return self.function_in_module(module, sym);
            }
            return None;
        }

        // Dotted path: the first segment must be an imported module
        // binding; remaining segments (minus the called name) form the
        // module path.
        if let Some(Binding::Module(module)) = bindings.get(segments[0]) {
            let mut module_path = module.clone();
            for seg in &segments[1..segments.len() - 1] {
                module_path.push('.');
                module_path.push_str(seg);
            }
            let called = segments[segments.len() - 1];
            if let Some(file) = self.modules.get(&module_path) {
                if let Some(entity) = function_entity(self, file, called) {
                    return Some((file.clone(), entity));
                }
            }
            return None;
        }

        // `Class.method(...)` where `Class` is declared in this file.
        if segments.len() == 2 {
            let class = segments[0];
            let method = segments[1];
            let is_class = self.files.get(from_file).is_some_and(|f| {
                f.symbols()
                    .iter()
                    .any(|s| s.kind == SymbolKind::Class && s.name == class)
            });
            if is_class {
                let entity = format!("{class}::{method}");
                if funcs.iter().any(|f| f.entity == entity) {
                    return Some((from_file.to_path_buf(), entity));
                }
            }
        }
        None
    }

    /// Resolve `self.name(...)` / `cls.name(...)` to a method of the
    /// caller's enclosing class.
    fn resolve_self_method(
        &self,
        from_file: &Path,
        funcs: &[FuncInfo],
        caller_container: &Option<String>,
        name: &str,
    ) -> Option<(PathBuf, String)> {
        let container = caller_container.as_ref()?;
        funcs
            .iter()
            .find(|f| f.container.as_ref() == Some(container) && f.name == name)
            .map(|f| (from_file.to_path_buf(), f.entity.clone()))
    }

    /// Find a bare (module-level) function `name` in module `module`.
    fn function_in_module(&self, module: &str, name: &str) -> Option<(PathBuf, String)> {
        let file = self.modules.get(module)?.clone();
        function_entity(self, &file, name).map(|e| (file, e))
    }
}

/// A function (free, method, or nested) known within one file.
#[derive(Debug, Clone)]
struct FuncInfo {
    name: String,
    /// `name`, `Class::name`, or `Class::method::nested`.
    entity: String,
    container: Option<String>,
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

fn join_module(base: &str, seg: &str) -> String {
    if base.is_empty() {
        seg.to_string()
    } else {
        format!("{base}.{seg}")
    }
}

/// Dotted module name for `file` relative to project `dir`.
/// `pkg/__init__.py` maps to `pkg`; a root-level `__init__.py` maps to
/// `""` (skipped by the caller).
fn module_name(dir: &Path, file: &Path) -> String {
    let rel = match file.strip_prefix(dir) {
        Ok(r) => r,
        Err(_) => return String::new(),
    };
    let mut parts: Vec<String> = rel
        .iter()
        .filter_map(|c| c.to_str().map(str::to_string))
        .collect();
    if let Some(last) = parts.last_mut() {
        if let Some(stem) = last.strip_suffix(".py") {
            *last = stem.to_string();
        }
    }
    if parts.last().is_some_and(|p| p == "__init__") {
        parts.pop();
    }
    parts.join(".")
}

/// Whether `file` declares a module-level function named `name`;
/// returns its entity name (`name`) when it does.
fn function_entity(project: &PythonProject, file: &Path, name: &str) -> Option<String> {
    let py_file = project.files.get(file)?;
    py_file
        .call_sites()
        .iter()
        .any(|fc| fc.name == name && fc.container.is_none())
        .then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Write `files` (relative path -> contents) under a fresh tempdir
    /// and return the project loaded from `entry`.
    fn project(files: &[(&str, &str)], entry: &str) -> (PathBuf, PythonProject) {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("strata-pyproj-{unique}"));
        let _ = fs::remove_dir_all(&dir);
        for (rel, src) in files {
            let path = dir.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, src).unwrap();
        }
        let script = dir.join(entry);
        let project = PythonProject::load(&script).unwrap();
        (dir, project)
    }

    #[test]
    fn discovers_modules_from_paths() {
        let (_dir, p) = project(
            &[
                ("main.py", "import helpers\n"),
                ("helpers.py", "def fmt():\n    pass\n"),
                ("pkg/__init__.py", ""),
                ("pkg/mod.py", "def run():\n    pass\n"),
                ("pkg/core.py", "def transform():\n    pass\n"),
            ],
            "main.py",
        );
        for m in ["main", "helpers", "pkg", "pkg.mod", "pkg.core"] {
            assert!(p.modules.contains_key(m), "missing module {m}");
        }
        assert_eq!(p.files.len(), 5);
    }

    #[test]
    fn resolves_absolute_and_from_imports() {
        let (_dir, p) = project(
            &[
                (
                    "main.py",
                    "import helpers\nimport pkg.mod as pm\nfrom helpers import fmt as f\nfrom pkg import mod\n",
                ),
                ("helpers.py", "def fmt():\n    pass\n"),
                ("pkg/__init__.py", ""),
                ("pkg/mod.py", "def run():\n    pass\n"),
            ],
            "main.py",
        );
        let main = p.root.clone();
        let b = p.bindings(&main);
        assert_eq!(b["helpers"], Binding::Module("helpers".into()));
        assert_eq!(b["pm"], Binding::Module("pkg.mod".into()));
        assert_eq!(
            b["f"],
            Binding::Symbol {
                module: "helpers".into(),
                name: "fmt".into()
            }
        );
        // `from pkg import mod` prefers the submodule over a symbol.
        assert_eq!(b["mod"], Binding::Module("pkg.mod".into()));
    }

    #[test]
    fn resolves_relative_imports() {
        let (_dir, p) = project(
            &[
                ("main.py", "import pkg.mod\n"),
                ("pkg/__init__.py", ""),
                (
                    "pkg/mod.py",
                    "from . import core\nfrom .core import transform\nfrom .. import helpers\n",
                ),
                ("pkg/core.py", "def transform():\n    pass\n"),
                ("helpers.py", "def help():\n    pass\n"),
            ],
            "main.py",
        );
        let mod_file = p.modules["pkg.mod"].clone();
        let b = p.bindings(&mod_file);
        assert_eq!(b["core"], Binding::Module("pkg.core".into()));
        assert_eq!(
            b["transform"],
            Binding::Symbol {
                module: "pkg.core".into(),
                name: "transform".into()
            }
        );
        // `..` from package `pkg` ascends to the project root.
        assert_eq!(b["helpers"], Binding::Module("helpers".into()));
    }

    #[test]
    fn call_graph_resolves_python_edges() {
        let (_dir, p) = project(
            &[
                (
                    "main.py",
                    "import helpers\nfrom helpers import fmt\nimport json\n\n\
                     def main():\n    helpers.fmt(1)\n    fmt(2)\n    json.loads('x')\n",
                ),
                ("helpers.py", "def fmt(x):\n    return x\n"),
            ],
            "main.py",
        );
        let graph = p.call_graph();
        let edge = |text: &str| {
            graph
                .edges
                .iter()
                .find(|e| e.callee_text == text)
                .unwrap_or_else(|| panic!("no edge for {text}"))
        };

        let e = edge("helpers.fmt");
        assert!(e.callee.as_deref().unwrap().ends_with("helpers.py::fmt"));
        let e = edge("fmt");
        assert!(e.callee.as_deref().unwrap().ends_with("helpers.py::fmt"));
        // stdlib module attribute call stays unresolved.
        let e = edge("json.loads");
        assert_eq!(e.callee, None);
    }

    #[test]
    fn call_graph_resolves_methods_and_self_calls() {
        let (_dir, p) = project(
            &[(
                "app.py",
                "class Greeter:\n    def hello(self):\n        self.helper()\n        Greeter.static()\n\n    def helper(self):\n        pass\n\n    @staticmethod\n    def static():\n        pass\n",
            )],
            "app.py",
        );
        let graph = p.call_graph();
        assert!(graph
            .functions
            .iter()
            .any(|f| f.ends_with("Greeter::hello")));
        let self_edge = graph
            .edges
            .iter()
            .find(|e| e.callee_text == "self.helper")
            .unwrap();
        assert!(self_edge
            .callee
            .as_deref()
            .unwrap()
            .ends_with("app.py::Greeter::helper"));
        let static_edge = graph
            .edges
            .iter()
            .find(|e| e.callee_text == "Greeter.static")
            .unwrap();
        assert!(static_edge
            .callee
            .as_deref()
            .unwrap()
            .ends_with("app.py::Greeter::static"));
    }

    #[test]
    fn call_graph_leaves_unknown_receivers_unresolved() {
        let (_dir, p) = project(
            &[
                (
                    "app.py",
                    "import helpers\n\ndef run(obj):\n    obj.method()\n    helpers.missing()\n",
                ),
                ("helpers.py", "def fmt():\n    pass\n"),
            ],
            "app.py",
        );
        let graph = p.call_graph();
        assert!(graph.unresolved().count() >= 2);
        assert!(graph
            .edges
            .iter()
            .any(|e| e.callee_text == "obj.method" && e.callee.is_none()));
        assert!(graph
            .edges
            .iter()
            .any(|e| e.callee_text == "helpers.missing" && e.callee.is_none()));
    }

    #[test]
    fn star_imports_stay_unresolved() {
        let (_dir, p) = project(
            &[
                (
                    "main.py",
                    "from helpers import *\n\ndef run():\n    fmt()\n",
                ),
                ("helpers.py", "def fmt():\n    pass\n"),
            ],
            "main.py",
        );
        let graph = p.call_graph();
        let e = graph.edges.iter().find(|e| e.callee_text == "fmt").unwrap();
        assert_eq!(e.callee, None);
    }
}
