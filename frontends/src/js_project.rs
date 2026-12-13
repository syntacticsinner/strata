//! JavaScript project-level (Tier 3-lite) resolution: module map,
//! import/require bindings, and call-graph extraction.
//!
//! [`JsProject::load`] takes an entry file (`.js`/`.jsx`/`.mjs`/`.cjs`),
//! treats its parent directory as the project root, and discovers every
//! JavaScript file beneath it (skipping dot-directories and
//! `node_modules`).
//!
//! # Documented resolution subset
//!
//! - Relative specifiers (`'./mod.js'`, `'../lib/util'`) resolve
//!   against the importing file's directory, trying the literal path,
//!   then `+ .js/.jsx/.mjs/.cjs`, then `/index.*`.
//! - Bare specifiers (`'react'`, `'pkg/sub'`) are external and never
//!   resolve — `node_modules` and `package.json` `exports`/`imports`
//!   maps are not modeled.
//! - `import def, { a as b, c } from 'm'`, `import * as ns from 'm'`,
//!   and CommonJS `const m = require('x')` /
//!   `const {f} = require('x')` / `const f = require('x').f` bind
//!   local names for call resolution.
//! - `export ... from 'm'` re-exports (named, `* as ns`, and `*`)
//!   are followed transitively when resolving an imported name.
//! - Calls resolve through those bindings plus same-file functions,
//!   `this.m()`/`K.sm()` method paths, and `ns.f()` namespace calls.
//!
//! Everything else — dynamic `import()`, computed member calls,
//! receivers that are neither namespaces, classes, nor `this`,
//! `module.exports`/`exports.x` CommonJS exports, and constructor
//! (`new`) calls — is recorded as unresolved rather than guessed.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};

use strata_core::variant::Variant;

use crate::callgraph::{CallEdge, CallGraph};
use crate::depth::DepthGuard;
use crate::js::{JsExport, JsFile, JsRequire};
use crate::model::{Callee, FunctionCalls, Import, Symbol, SymbolKind};
use crate::ts::TsFile;

/// A parsed module file usable by [`ModuleProject`]: the JavaScript
/// and TypeScript frontends both qualify (roadmap 2C).
pub trait ModuleFile: Sized {
    /// File extensions discovered as project modules.
    const EXTS: &'static [&'static str];
    /// Parse a file from disk.
    fn parse_file(path: &Path) -> io::Result<Self>;
    /// `import` statements only (no `export ... from` re-exports).
    fn local_imports(&self) -> Vec<Import>;
    /// All imports including `export ... from` re-exports.
    fn imports(&self) -> Vec<Import>;
    /// CommonJS `require()` bindings.
    fn requires(&self) -> Vec<JsRequire>;
    /// Export bindings (`exported` -> `local`).
    fn exports(&self) -> Vec<JsExport>;
    /// Call expressions grouped by enclosing function-like.
    fn call_sites(&self) -> Vec<FunctionCalls>;
    /// Symbol declarations (used for class/namespace receiver checks).
    fn symbols(&self) -> Vec<Symbol>;
}

impl ModuleFile for JsFile {
    const EXTS: &'static [&'static str] = &["js", "jsx", "mjs", "cjs"];
    fn parse_file(path: &Path) -> io::Result<Self> {
        JsFile::parse(path)
    }
    fn local_imports(&self) -> Vec<Import> {
        JsFile::local_imports(self)
    }
    fn imports(&self) -> Vec<Import> {
        JsFile::imports(self)
    }
    fn requires(&self) -> Vec<JsRequire> {
        JsFile::requires(self)
    }
    fn exports(&self) -> Vec<JsExport> {
        JsFile::exports(self)
    }
    fn call_sites(&self) -> Vec<FunctionCalls> {
        JsFile::call_sites(self)
    }
    fn symbols(&self) -> Vec<Symbol> {
        JsFile::symbols(self)
    }
}

impl ModuleFile for TsFile {
    const EXTS: &'static [&'static str] = &["ts", "tsx", "mts", "cts"];
    fn parse_file(path: &Path) -> io::Result<Self> {
        TsFile::parse(path)
    }
    fn local_imports(&self) -> Vec<Import> {
        TsFile::local_imports(self)
    }
    fn imports(&self) -> Vec<Import> {
        TsFile::imports(self)
    }
    fn requires(&self) -> Vec<JsRequire> {
        TsFile::requires(self)
    }
    fn exports(&self) -> Vec<JsExport> {
        TsFile::exports(self)
    }
    fn call_sites(&self) -> Vec<FunctionCalls> {
        TsFile::call_sites(self)
    }
    fn symbols(&self) -> Vec<Symbol> {
        TsFile::symbols(self)
    }
}

/// JavaScript project (all discovered `.js`/`.jsx`/`.mjs`/`.cjs`
/// files).
pub type JsProject = ModuleProject<JsFile>;

/// TypeScript project (all discovered `.ts`/`.tsx`/`.mts`/`.cts`
/// files).
pub type TsProject = ModuleProject<TsFile>;

/// A name bound by an import or `require` in one file.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Binding {
    /// `import * as ns` / whole-module `require`: `ns.f()` resolves `f`
    /// as an export of the target module.
    Namespace(PathBuf),
    /// Default import: `f()` resolves the target's `default` export.
    Default(PathBuf),
    /// Named import / destructured `require`: `f()` resolves the
    /// target's `exported` name.
    Named { file: PathBuf, exported: String },
}

/// What an exported name resolves to inside a module.
#[derive(Debug, Clone)]
enum Resolved {
    /// A callable function entity `(file, entity)`.
    Function(PathBuf, String),
    /// A class `(file, local name)` — `K.sm()` resolves `K::sm`, and
    /// `K()` attempts the `K::constructor` entity.
    Class(PathBuf, String),
    /// A module namespace object (`export * as ns from 'm'`).
    Namespace(PathBuf),
}

/// A loaded module project: all discovered files under the entry's
/// directory, parameterized over the module file type (JavaScript or
/// TypeScript).
pub struct ModuleProject<F: ModuleFile> {
    /// Entry file the project was loaded from.
    pub root: PathBuf,
    /// Project root directory (the entry file's parent).
    pub dir: PathBuf,
    /// All discovered files keyed by canonicalized absolute path.
    pub files: BTreeMap<PathBuf, F>,
    /// Memoized top-level `resolve_exported` results keyed by
    /// `(file, exported name)`. Re-export/barrel chains are resolved
    /// identically for every call site that reaches them, so caching
    /// collapses repeated traversals on large projects (roadmap 4.2).
    /// Only entries resolved with an empty `visited` set are stored —
    /// recursive results can depend on the in-progress cycle guard.
    export_cache: std::cell::RefCell<BTreeMap<(PathBuf, String), Option<Resolved>>>,
}

impl<F: ModuleFile> ModuleProject<F> {
    /// Load a module project from an entry file. The file's parent
    /// directory is scanned recursively for the module extensions in
    /// `F::EXTS`.
    pub fn load(entry: &Path) -> io::Result<Self> {
        let entry = entry.canonicalize()?;
        let dir = entry
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));

        let mut paths = Vec::new();
        let mut queue = VecDeque::from([dir.clone()]);
        while let Some(d) = queue.pop_front() {
            let entries = match std::fs::read_dir(&d) {
                Ok(e) => e,
                Err(_) => continue,
            };
            for ent in entries.flatten() {
                let path = ent.path();
                let name = ent.file_name();
                let name = name.to_string_lossy();
                if path.is_dir() {
                    if !name.starts_with('.') && name != "node_modules" {
                        queue.push_back(path);
                    }
                } else if F::EXTS.iter().any(|e| name.ends_with(&format!(".{e}"))) {
                    paths.push(path);
                }
            }
        }
        paths.sort();

        let mut files = BTreeMap::new();
        for path in paths {
            let canon = path.canonicalize().unwrap_or(path);
            if let std::collections::btree_map::Entry::Vacant(slot) = files.entry(canon.clone()) {
                slot.insert(F::parse_file(&canon)?);
            }
        }

        Ok(ModuleProject {
            root: entry,
            dir,
            files,
            export_cache: std::cell::RefCell::new(BTreeMap::new()),
        })
    }

    /// Resolve a module specifier relative to `from_file`'s directory.
    /// Only relative specifiers (`./`, `../`) resolve; bare specifiers
    /// are external. Candidates: the literal path, `+ <module exts>`,
    /// then `/index.*`. Specifiers ending in a JavaScript extension
    /// are also tried with each module extension — TypeScript sources
    /// conventionally import `./x.js` while the file on disk is
    /// `x.ts`.
    fn resolve_specifier(&self, from_file: &Path, spec: &str) -> Option<PathBuf> {
        let relative =
            spec.starts_with("./") || spec.starts_with("../") || spec == "." || spec == "..";
        if !relative {
            return None;
        }
        let base = from_file.parent()?;
        let joined = base.join(spec);
        let mut candidates = vec![joined.clone()];
        for ext in F::EXTS {
            candidates.push(joined.with_extension(ext));
        }
        for ext in F::EXTS {
            candidates.push(joined.join("index").with_extension(ext));
        }
        const JS_EXTS: [&str; 4] = ["js", "jsx", "mjs", "cjs"];
        if let Some(ext) = joined.extension().and_then(|e| e.to_str()) {
            if JS_EXTS.contains(&ext) {
                for target in F::EXTS {
                    candidates.push(joined.with_extension(target));
                }
            }
        }
        for cand in candidates {
            if let Ok(canon) = cand.canonicalize() {
                if self.files.contains_key(&canon) {
                    return Some(canon);
                }
            }
        }
        None
    }

    /// Import/require bindings for one file: local name -> [`Binding`].
    /// Unresolvable specifiers produce no bindings.
    #[doc(hidden)]
    pub fn bindings(&self, file: &Path) -> BTreeMap<String, Binding> {
        let mut out = BTreeMap::new();
        let Some(f) = self.files.get(file) else {
            return out;
        };
        for imp in f.local_imports() {
            let Some(target) = self.resolve_specifier(file, &imp.module) else {
                continue;
            };
            for n in &imp.names {
                let bound = n.alias.clone().unwrap_or_else(|| n.name.clone());
                let binding = if n.name == "*" {
                    Binding::Namespace(target.clone())
                } else if n.name == "default" {
                    Binding::Default(target.clone())
                } else {
                    Binding::Named {
                        file: target.clone(),
                        exported: n.name.clone(),
                    }
                };
                out.insert(bound, binding);
            }
        }
        for req in f.requires() {
            let Some(target) = self.resolve_specifier(file, &req.specifier) else {
                continue;
            };
            let binding = match &req.exported {
                None => Binding::Namespace(target),
                Some(exported) => Binding::Named {
                    file: target,
                    exported: exported.clone(),
                },
            };
            out.insert(req.local.clone(), binding);
        }
        out
    }

    /// Build the project call graph: resolve every call site in every
    /// discovered file against import/require bindings and same-file
    /// scopes.
    pub fn call_graph(&self) -> CallGraph {
        let mut graph = CallGraph::default();
        let mut per_file: BTreeMap<PathBuf, (Vec<FuncInfo>, BTreeMap<String, Binding>)> =
            BTreeMap::new();

        for (path, file) in &self.files {
            let funcs = file_functions(file);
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
                        Callee::Method { receiver, name } => self.resolve_method(
                            path,
                            funcs,
                            file_bindings,
                            fc.container.as_deref(),
                            receiver,
                            name,
                        ),
                    };
                    let (callee, callee_file) = match resolved {
                        Some(Resolved::Function(file, entity)) => {
                            (Some(entity_id(&file, &entity)), Some(file))
                        }
                        Some(Resolved::Class(file, class)) => {
                            // `K()` / `ns.K()` attempt the constructor.
                            let ctor = format!("{class}::constructor");
                            if let Some(f) = self.files.get(&file).and_then(|jf| {
                                file_functions(jf)
                                    .into_iter()
                                    .find(|f| f.entity == ctor)
                                    .map(|f| (file.clone(), f.entity))
                            }) {
                                (Some(entity_id(&f.0, &f.1)), Some(f.0))
                            } else {
                                (None, None)
                            }
                        }
                        _ => (None, None),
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

    /// Resolve a path callee (`name`) to a function entity.
    fn resolve_path(
        &self,
        from_file: &Path,
        funcs: &[FuncInfo],
        bindings: &BTreeMap<String, Binding>,
        path: &str,
    ) -> Option<Resolved> {
        // `new C(...)` sites are recorded as `new C` — constructors are
        // not modeled as plain calls.
        if path.starts_with("new ") || path.contains('.') {
            return None;
        }
        // Same-file free function first, then import/require bindings.
        if let Some(f) = funcs.iter().find(|f| f.entity == path) {
            return Some(Resolved::Function(
                from_file.to_path_buf(),
                f.entity.clone(),
            ));
        }
        match bindings.get(path) {
            Some(Binding::Default(file)) => {
                self.resolve_exported(file, "default", &mut BTreeSet::new())
            }
            Some(Binding::Named { file, exported }) => {
                self.resolve_exported(file, exported, &mut BTreeSet::new())
            }
            _ => None,
        }
    }

    /// Resolve `recv.name(...)`: `this.m()` to a method of the caller's
    /// class, `K.sm()`/`ns.f()` through class and namespace bindings.
    fn resolve_method(
        &self,
        from_file: &Path,
        funcs: &[FuncInfo],
        bindings: &BTreeMap<String, Binding>,
        caller_container: Option<&str>,
        receiver: &str,
        name: &str,
    ) -> Option<Resolved> {
        if receiver == "this" {
            // `this.m()` inside `K::method` (or a nested function whose
            // scope chain roots at class `K`) resolves `K::m`.
            let class = caller_container?.split("::").next()?;
            let is_class = self.files.get(from_file).is_some_and(|f| {
                f.symbols()
                    .iter()
                    .any(|s| s.kind == SymbolKind::Class && s.name == class)
            });
            if !is_class {
                return None;
            }
            return funcs
                .iter()
                .find(|f| f.container.as_deref() == Some(class) && f.name == name)
                .map(|f| Resolved::Function(from_file.to_path_buf(), f.entity.clone()));
        }
        match bindings.get(receiver) {
            Some(Binding::Namespace(file)) => {
                self.resolve_exported(file, name, &mut BTreeSet::new())
            }
            Some(Binding::Named { file, exported }) => {
                // `import {K} ...; K.sm()` — K may be a class or a
                // namespace re-export.
                match self.resolve_exported(file, exported, &mut BTreeSet::new())? {
                    Resolved::Class(f, class) => self.class_method(&f, &class, name),
                    Resolved::Namespace(f) => self.resolve_exported(&f, name, &mut BTreeSet::new()),
                    Resolved::Function(..) => None,
                }
            }
            Some(Binding::Default(file)) => {
                // `import K from 'm'; K.sm()` — default may be a class.
                match self.resolve_exported(file, "default", &mut BTreeSet::new())? {
                    Resolved::Class(f, class) => self.class_method(&f, &class, name),
                    Resolved::Namespace(f) => self.resolve_exported(&f, name, &mut BTreeSet::new()),
                    Resolved::Function(..) => None,
                }
            }
            None => {
                // `K.sm()` where `K` is a same-file class.
                let is_class = self.files.get(from_file).is_some_and(|f| {
                    f.symbols()
                        .iter()
                        .any(|s| s.kind == SymbolKind::Class && s.name == receiver)
                });
                if is_class {
                    return self.class_method(from_file, receiver, name);
                }
                None
            }
        }
    }

    /// Entity `{class}::{method}` in `file`, when it exists.
    fn class_method(&self, file: &Path, class: &str, method: &str) -> Option<Resolved> {
        let entity = format!("{class}::{method}");
        let jf = self.files.get(file)?;
        file_functions(jf)
            .into_iter()
            .find(|f| f.entity == entity)
            .map(|f| Resolved::Function(file.to_path_buf(), f.entity))
    }

    /// Resolve an exported name in `file` to a [`Resolved`] target,
    /// following `export ... from` re-exports transitively. Top-level
    /// resolutions (empty `visited`) are memoized in `export_cache`:
    /// barrel files make the same `(file, name)` lookups recur for
    /// every call site that imports through them.
    fn resolve_exported(
        &self,
        file: &Path,
        exported: &str,
        visited: &mut BTreeSet<PathBuf>,
    ) -> Option<Resolved> {
        if visited.is_empty() {
            let key = (file.to_path_buf(), exported.to_string());
            if let Some(hit) = self.export_cache.borrow().get(&key) {
                return hit.clone();
            }
            let result = self.resolve_exported_uncached(file, exported, visited);
            self.export_cache.borrow_mut().insert(key, result.clone());
            return result;
        }
        self.resolve_exported_uncached(file, exported, visited)
    }

    /// `resolve_exported` body; see its docs for the memoization
    /// contract. Recursive calls route back through
    /// [`Self::resolve_exported`] so the cycle guard is shared.
    fn resolve_exported_uncached(
        &self,
        file: &Path,
        exported: &str,
        visited: &mut BTreeSet<PathBuf>,
    ) -> Option<Resolved> {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return None;
        }
        if !visited.insert(file.to_path_buf()) {
            return None;
        }
        let jf = self.files.get(file)?;

        for e in jf.exports() {
            if e.exported != exported {
                continue;
            }
            return match &e.source {
                // Local export: `local` names a function or class here.
                None => {
                    if e.local == "<default>" {
                        return None;
                    }
                    if jf
                        .call_sites()
                        .iter()
                        .any(|fc| fc.name == e.local && fc.container.is_none())
                    {
                        Some(Resolved::Function(file.to_path_buf(), e.local.clone()))
                    } else if jf
                        .symbols()
                        .iter()
                        .any(|s| s.kind == SymbolKind::Class && s.name == e.local)
                    {
                        Some(Resolved::Class(file.to_path_buf(), e.local.clone()))
                    } else {
                        None
                    }
                }
                // `export ... from 'm'`: `local` is the name in `m`,
                // except the `"*"` marker of `export * as ns`.
                Some(spec) => {
                    let target = self.resolve_specifier(file, spec)?;
                    if e.local == "*" {
                        Some(Resolved::Namespace(target))
                    } else {
                        self.resolve_exported(&target, &e.local, visited)
                    }
                }
            };
        }

        // `export * from 'm'` wildcard re-exports: try each target.
        for imp in jf.imports() {
            if !(imp.wildcard && imp.alias.is_none() && imp.names.is_empty()) {
                continue;
            }
            let Some(target) = self.resolve_specifier(file, &imp.module) else {
                continue;
            };
            if let Some(r) = self.resolve_exported(&target, exported, visited) {
                return Some(r);
            }
        }
        None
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

/// All function-likes in a file with qualified entity names.
fn file_functions<F: ModuleFile>(file: &F) -> Vec<FuncInfo> {
    file.call_sites()
        .iter()
        .map(|fc| FuncInfo {
            name: fc.name.clone(),
            entity: entity_name(fc.container.as_deref(), &fc.name),
            container: fc.container.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Write `files` (relative path -> contents) under a fresh tempdir
    /// and return the project loaded from `entry`.
    fn project(files: &[(&str, &str)], entry: &str) -> (PathBuf, JsProject) {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("strata-jsproj-{unique}"));
        let _ = fs::remove_dir_all(&dir);
        for (rel, src) in files {
            let path = dir.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, src).unwrap();
        }
        let script = dir.join(entry);
        let project = JsProject::load(&script).unwrap();
        (dir, project)
    }

    #[test]
    fn discovers_js_files_and_skips_node_modules() {
        let (_dir, p) = project(
            &[
                ("main.js", "import {f} from './lib/util.js';\n"),
                ("lib/util.js", "export function f() {}\n"),
                ("lib/index.mjs", "export const g = () => 1;\n"),
                ("node_modules/pkg/index.js", "export function h() {}\n"),
                ("notes.txt", "not js\n"),
            ],
            "main.js",
        );
        assert_eq!(p.files.len(), 3);
        assert!(p.files.keys().any(|k| k.ends_with("util.js")));
        assert!(p.files.keys().any(|k| k.ends_with("index.mjs")));
    }

    #[test]
    fn resolves_relative_specifiers_with_extension_search() {
        let (_dir, p) = project(
            &[
                (
                    "main.js",
                    "import {a} from './src/mod';\nimport {b} from './shared/b.js';\n",
                ),
                ("src/mod.js", "export function a() {}\n"),
                ("shared/b.js", "export function b() {}\n"),
            ],
            "main.js",
        );
        let main = p.root.clone();
        let b = p.bindings(&main);
        assert!(matches!(
            b.get("a"),
            Some(Binding::Named { exported, .. }) if exported == "a"
        ));
        assert!(matches!(
            b.get("b"),
            Some(Binding::Named { exported, .. }) if exported == "b"
        ));
    }

    #[test]
    fn bare_specifiers_do_not_resolve() {
        let (_dir, p) = project(
            &[(
                "main.js",
                "import React from 'react';\nimport _ from 'lodash';\n",
            )],
            "main.js",
        );
        let b = p.bindings(&p.root.clone());
        assert!(b.is_empty());
    }

    #[test]
    fn require_bindings_resolve() {
        let (_dir, p) = project(
            &[
                (
                    "main.js",
                    "const m = require('./mod.js');\nconst {f, g: h} = require('./mod.js');\nconst d = require('./mod.js').deep;\n",
                ),
                (
                    "mod.js",
                    "exports.f = function f() {};\n",
                ),
            ],
            "main.js",
        );
        let b = p.bindings(&p.root.clone());
        assert!(matches!(b.get("m"), Some(Binding::Namespace(_))));
        assert!(matches!(
            b.get("f"),
            Some(Binding::Named { exported, .. }) if exported == "f"
        ));
        assert!(matches!(
            b.get("h"),
            Some(Binding::Named { exported, .. }) if exported == "g"
        ));
        assert!(matches!(
            b.get("d"),
            Some(Binding::Named { exported, .. }) if exported == "deep"
        ));
    }

    #[test]
    fn call_graph_resolves_esm_edges() {
        let (_dir, p) = project(
            &[
                (
                    "main.js",
                    "import {fmt} from './helpers.js';\nimport def from './helpers.js';\n\
                     function main() {\n  fmt(1);\n  def(2);\n  missing();\n}\nmain();\n",
                ),
                (
                    "helpers.js",
                    "export function fmt(x) { return x; }\nexport default function helper() {}\n",
                ),
            ],
            "main.js",
        );
        let graph = p.call_graph();
        let edge = |text: &str| {
            graph
                .edges
                .iter()
                .find(|e| e.callee_text == text)
                .unwrap_or_else(|| panic!("no edge for {text}"))
        };
        let fmt = edge("fmt");
        assert!(fmt
            .callee
            .as_deref()
            .is_some_and(|c| c.ends_with("helpers.js::fmt")));
        let def = edge("def");
        assert!(def
            .callee
            .as_deref()
            .is_some_and(|c| c.ends_with("helpers.js::helper")));
        assert_eq!(edge("missing").callee, None);
    }

    #[test]
    fn call_graph_resolves_namespace_and_reexports() {
        let (_dir, p) = project(
            &[
                (
                    "main.js",
                    "import * as h from './mid.js';\nfunction main() { h.fmt(1); h.deep(2); }\n",
                ),
                (
                    "mid.js",
                    "export * from './a.js';\nexport {deep as renamed} from './b.js';\n",
                ),
                ("a.js", "export function fmt(x) { return x; }\n"),
                ("b.js", "export function deep() {}\n"),
            ],
            "main.js",
        );
        let graph = p.call_graph();
        let fmt = graph
            .edges
            .iter()
            .find(|e| e.callee_text == "h.fmt")
            .expect("h.fmt edge");
        assert!(fmt
            .callee
            .as_deref()
            .is_some_and(|c| c.ends_with("a.js::fmt")));
        // `h.deep` is not exported (mid re-exports it as `renamed`).
        let deep = graph
            .edges
            .iter()
            .find(|e| e.callee_text == "h.deep")
            .expect("h.deep edge");
        assert_eq!(deep.callee, None);
        // `h.renamed` resolves through the named re-export chain.
        let src = "import * as h from './mid.js';\nfunction main() { h.renamed(); }\n";
        let dir2 = std::env::temp_dir().join(format!(
            "strata-jsproj2-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir2).unwrap();
        fs::write(dir2.join("main.js"), src).unwrap();
        fs::write(
            dir2.join("mid.js"),
            "export {deep as renamed} from './b.js';\n",
        )
        .unwrap();
        fs::write(dir2.join("b.js"), "export function deep() {}\n").unwrap();
        let p2 = JsProject::load(&dir2.join("main.js")).unwrap();
        let g2 = p2.call_graph();
        let e = g2
            .edges
            .iter()
            .find(|e| e.callee_text == "h.renamed")
            .expect("h.renamed edge");
        assert!(e
            .callee
            .as_deref()
            .is_some_and(|c| c.ends_with("b.js::deep")));
        fs::remove_dir_all(&dir2).ok();
    }

    #[test]
    fn call_graph_resolves_this_and_class_methods() {
        let (_dir, p) = project(
            &[(
                "app.js",
                "class K {\n  constructor() {}\n  run() { this.helper(); K.static_m(); }\n  helper() {}\n  static static_m() {}\n}\nfunction top() { const k = new K(); }\n",
            )],
            "app.js",
        );
        let graph = p.call_graph();
        let this_call = graph
            .edges
            .iter()
            .find(|e| e.callee_text == "this.helper")
            .expect("this.helper edge");
        assert!(this_call
            .callee
            .as_deref()
            .is_some_and(|c| c.ends_with("app.js::K::helper")));
        let static_call = graph
            .edges
            .iter()
            .find(|e| e.callee_text == "K.static_m")
            .expect("K.static_m edge");
        assert!(static_call
            .callee
            .as_deref()
            .is_some_and(|c| c.ends_with("app.js::K::static_m")));
        // `new K()` is recorded but unresolved (constructors unmodeled).
        let new_call = graph
            .edges
            .iter()
            .find(|e| e.callee_text == "new K")
            .expect("new K edge");
        assert_eq!(new_call.callee, None);
    }

    #[test]
    fn call_graph_resolves_require_cjs_edges() {
        let (_dir, p) = project(
            &[
                (
                    "main.js",
                    "const m = require('./mod.js');\nconst {f} = require('./mod.js');\n\
                     function main() { m.g(); f(); }\n",
                ),
                (
                    "mod.js",
                    "function g() {}\nmodule.exports = { f: function f() {}, g };\n",
                ),
            ],
            "main.js",
        );
        let graph = p.call_graph();
        // `module.exports` is not modeled, so `f`/`g` stay unresolved —
        // but the edges exist and `m.g` is a namespace call attempt.
        let f = graph.edges.iter().find(|e| e.callee_text == "f").unwrap();
        assert_eq!(f.callee, None);
        let g = graph.edges.iter().find(|e| e.callee_text == "m.g").unwrap();
        assert_eq!(g.callee, None);
    }
}
