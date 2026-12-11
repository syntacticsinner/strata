//! Java project-level (Tier 3-lite) resolution: source-root
//! discovery, package/type indexes, and call-graph extraction.
//!
//! [`JavaProject::load`] takes an entry `.java` file and computes the
//! source root from its `package` declaration: the ancestor directory
//! `A` where `A/<package path>` is the file's parent directory
//! (Maven/Gradle `src/main/java` and plain `src/` layouts both work).
//! Every `.java` file under the source root is loaded and grouped by
//! declared package.
//!
//! # Documented resolution subset
//!
//! - Type identity is the `::`-joined qualified name within a package
//!   (`Outer::Inner` for nested types); packages disambiguate across
//!   the project. Overloaded methods and constructors share one entity
//!   id (`Type::name`) — call edges cannot distinguish overloads.
//! - `f()` resolves to a method of the caller's own type, then
//!   outward through enclosing types (`Outer::Inner` → `Outer`), then
//!   to `import static` members (single and wildcard). Inheritance,
//!   interfaces, and `super` are not modeled.
//! - `this.f()` resolves like an unqualified call; `super.f()` stays
//!   unresolved.
//! - `Type.f()`/`a.b.Type.f()`/`Outer.Inner.f()` resolves when the
//!   receiver text names a type visible to the caller: same-file
//!   types, same-package types, single-type imports, wildcard-import
//!   packages, or a fully-qualified dotted path under the source
//!   root. Receiver calls on variables/expressions (`list.add()`,
//!   `getX().run()`, `this.field.m()`) stay unresolved — there is no
//!   type information.
//! - `new T(...)`/`new a.b.T(...)` resolves to `T`'s constructor when
//!   `T` resolves as a visible type and declares one; array creations
//!   are not recorded as calls by the frontend, and implicit default
//!   constructors (no declared ctor) stay unresolved.
//! - `this(...)`/`super(...)` constructor delegation: `this` resolves
//!   to a same-type constructor; `super` stays unresolved.
//! - `method_reference`s (`x::y`) are not modeled.

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};

use strata_core::variant::Variant;

use crate::callgraph::{CallEdge, CallGraph};
use crate::java::{DetailedImport, JavaFile};
use crate::model::{Callee, SymbolKind};

/// A loaded Java project: all discovered `.java` files plus the
/// source-root/package grouping.
pub struct JavaProject {
    /// Entry file the project was loaded from (canonicalized).
    pub root: PathBuf,
    /// Computed source root (see module docs).
    pub src_root: PathBuf,
    /// All loaded files keyed by canonicalized absolute path.
    pub files: BTreeMap<PathBuf, JavaFile>,
    /// Declared package name -> member file paths (canonicalized).
    /// The empty string keys the default package.
    pub packages: BTreeMap<String, Vec<PathBuf>>,
}

/// Per-file import bindings used during call resolution.
#[derive(Debug, Clone, Default)]
struct FileBindings {
    /// Non-static single-type imports: bound simple name -> full
    /// dotted type path (`module.name`).
    single_types: Vec<(String, String)>,
    /// Non-static wildcard imports: package names.
    wildcard_pkgs: Vec<String>,
    /// Static single-member imports: (type dotted path, member name).
    static_singles: Vec<(String, String)>,
    /// Static wildcard imports: type dotted paths.
    static_wildcards: Vec<String>,
}

/// One declared type (class/interface/enum/record/@interface) with
/// its member method entities.
struct TypeInfo {
    file: PathBuf,
    /// `::`-joined qualified name within the package (`Outer::Inner`).
    qualified: String,
    /// Method/constructor name -> entity (`qualified::name`).
    methods: BTreeMap<String, String>,
}

impl JavaProject {
    /// Load a Java project from an entry `.java` file.
    pub fn load(entry: &Path) -> io::Result<Self> {
        let entry = entry.canonicalize()?;
        let file = JavaFile::parse(&entry)?;
        let package = file.package_name().unwrap_or_default();
        let src_root = source_root(&entry, &package);

        let mut files: BTreeMap<PathBuf, JavaFile> = BTreeMap::new();
        let mut packages: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
        for path in java_files_under(&src_root) {
            let canon = path.canonicalize().unwrap_or(path);
            if files.contains_key(&canon) {
                continue;
            }
            let parsed = JavaFile::parse(&canon)?;
            let pkg = parsed.package_name().unwrap_or_default();
            packages.entry(pkg).or_default().push(canon.clone());
            files.insert(canon, parsed);
        }
        // Ensure the entry file is present even when it sits outside
        // the computed source root (e.g. default-package layouts).
        if !files.contains_key(&entry) {
            let pkg = file.package_name().unwrap_or_default();
            packages.entry(pkg).or_default().push(entry.clone());
            files.insert(entry.clone(), file);
        }
        for members in packages.values_mut() {
            members.sort();
            members.dedup();
        }

        Ok(JavaProject {
            root: entry,
            src_root,
            files,
            packages,
        })
    }

    /// Compute the source root for an entry file and package name:
    /// the ancestor `A` of the file's parent where
    /// `A/<package path>` equals the parent directory. Falls back to
    /// the parent directory when no ancestor matches (default-package
    /// or nonstandard layouts).
    pub fn source_root(entry: &Path, package: &str) -> PathBuf {
        source_root(entry, package)
    }

    /// Build the project call graph: resolve every call site in every
    /// loaded file against package/type/import bindings.
    pub fn call_graph(&self) -> CallGraph {
        let index = TypeIndex::build(self);
        let mut graph = CallGraph::default();
        let mut bindings: BTreeMap<PathBuf, FileBindings> = BTreeMap::new();
        let mut file_packages: BTreeMap<PathBuf, String> = BTreeMap::new();

        for (path, file) in &self.files {
            file_packages.insert(path.clone(), file.package_name().unwrap_or_default());
            for sym in file.symbols() {
                if sym.kind == SymbolKind::Function {
                    graph
                        .functions
                        .insert(entity_id(path, &sym.qualified_name()));
                }
            }
            bindings.insert(path.clone(), bindings_for(file));
        }

        for (path, file) in &self.files {
            let ctx = FileCtx {
                file: path,
                package: file_packages.get(path).cloned().unwrap_or_default(),
                bindings: bindings.get(path).cloned().unwrap_or_default(),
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
                        Callee::Path(name) => {
                            self.resolve_path(&index, &ctx, fc.container.as_deref(), name)
                        }
                        Callee::Method { receiver, name } => self.resolve_method(
                            &index,
                            &ctx,
                            fc.container.as_deref(),
                            receiver,
                            name,
                        ),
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

    /// Resolve a [`Callee::Path`]: unqualified method calls, `this`/
    /// `super` constructor delegation, static-imported members, and
    /// `new T(...)` constructor paths.
    fn resolve_path(
        &self,
        index: &TypeIndex,
        ctx: &FileCtx,
        container: Option<&str>,
        name: &str,
    ) -> Option<(PathBuf, String)> {
        if name == "super" {
            return None;
        }
        if name == "this" {
            // `this(...)` delegates to a same-type constructor.
            let qualified = own_type_chain(container).into_iter().next()?;
            return self.constructor_of(index, ctx.file, &qualified);
        }
        if !name.contains('.') {
            // Unqualified call: own-type methods (incl. enclosing
            // types), then static imports, then a same-named type's
            // constructor (`new Foo()` paths arrive here too).
            for qualified in own_type_chain(container) {
                if let Some(e) = index.method(ctx.file, &qualified, name) {
                    return Some((ctx.file.to_path_buf(), e));
                }
            }
            for (ty, member) in &ctx.bindings.static_singles {
                if member == name {
                    if let Some((file, qualified)) = self.resolve_type_dotted(index, ty) {
                        if let Some(e) = index.method(&file, &qualified, name) {
                            return Some((file, e));
                        }
                    }
                }
            }
            for ty in &ctx.bindings.static_wildcards {
                if let Some((file, qualified)) = self.resolve_type_dotted(index, ty) {
                    if let Some(e) = index.method(&file, &qualified, name) {
                        return Some((file, e));
                    }
                }
            }
        }
        // Constructor path (`new T(...)`, possibly qualified): the
        // first visible type with a matching constructor.
        for (file, qualified) in self.type_candidates(index, ctx, name) {
            if let Some(e) = self.constructor_entity(index, &file, &qualified) {
                return Some((file, e));
            }
        }
        None
    }

    /// Resolve a [`Callee::Method`]: `this.f()` like an unqualified
    /// call, `Type.f()`/`a.b.Type.f()`/`Outer.Inner.f()` via visible
    /// type lookup. Variable/expression receivers stay unresolved.
    fn resolve_method(
        &self,
        index: &TypeIndex,
        ctx: &FileCtx,
        container: Option<&str>,
        receiver: &str,
        name: &str,
    ) -> Option<(PathBuf, String)> {
        if receiver == "this" {
            for qualified in own_type_chain(container) {
                if let Some(e) = index.method(ctx.file, &qualified, name) {
                    return Some((ctx.file.to_path_buf(), e));
                }
            }
            return None;
        }
        if receiver == "super" {
            return None;
        }
        for (file, qualified) in self.type_candidates(index, ctx, receiver) {
            if let Some(e) = index.method(&file, &qualified, name) {
                return Some((file, e));
            }
        }
        None
    }

    /// The constructor entity of type `qualified` in `file`, when the
    /// type declares one (entity name is the type's simple name).
    fn constructor_entity(
        &self,
        index: &TypeIndex,
        file: &Path,
        qualified: &str,
    ) -> Option<String> {
        let simple = qualified.rsplit("::").next().unwrap_or(qualified);
        index.method(file, qualified, simple)
    }

    /// [`constructor_entity`] resolved for the caller's own type.
    fn constructor_of(
        &self,
        index: &TypeIndex,
        file: &Path,
        qualified: &str,
    ) -> Option<(PathBuf, String)> {
        self.constructor_entity(index, file, qualified)
            .map(|e| (file.to_path_buf(), e))
    }

    /// Ordered candidate `(file, qualified)` types visible to `ctx`
    /// for a receiver/type-path `text` (`Foo`, `Outer.Inner`,
    /// `a.b.C`). Same-file types come first, then the caller's package
    /// prefix for dotted text, then single-type imports, wildcard
    /// packages, and finally a global simple-name match.
    fn type_candidates(
        &self,
        index: &TypeIndex,
        ctx: &FileCtx,
        text: &str,
    ) -> Vec<(PathBuf, String)> {
        let text = text.trim();
        if text.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<(PathBuf, String)> = Vec::new();
        let mut push = |file: PathBuf, qualified: String| {
            if !out.iter().any(|(f, q)| *f == file && *q == qualified) {
                out.push((file, qualified));
            }
        };

        if text.contains('.') {
            // Fully-qualified or package-relative dotted path.
            if let Some((file, q)) = self.resolve_type_dotted(index, text) {
                push(file, q);
            }
            if !ctx.package.is_empty() {
                let prefixed = format!("{}.{}", ctx.package, text);
                if let Some((file, q)) = self.resolve_type_dotted(index, &prefixed) {
                    push(file, q);
                }
            }
            // Same-file qualified name with `::` for `.`.
            let colons = text.replace('.', "::");
            for (file, q) in index.types_in_file(ctx.file) {
                if q == colons {
                    push(file.clone(), q.clone());
                }
            }
        }

        // Simple-name scopes (also the fallback for dotted text's
        // last segment).
        let simple = text.rsplit('.').next().unwrap_or(text);
        // 1. Types declared in the caller's own file.
        for (file, q) in index.types_in_file_named(ctx.file, simple) {
            push(file, q);
        }
        // 2. Single-type import binding.
        for (bind, dotted) in &ctx.bindings.single_types {
            if bind == simple {
                if let Some((file, q)) = self.resolve_type_dotted(index, dotted) {
                    push(file, q);
                }
            }
        }
        // 3. Same-package types.
        for (file, q) in index.types_in_package(&ctx.package, simple) {
            push(file, q);
        }
        // 4. Wildcard-import packages.
        for pkg in &ctx.bindings.wildcard_pkgs {
            for (file, q) in index.types_in_package(pkg, simple) {
                push(file, q);
            }
        }
        // 5. Global simple-name matches (ambiguous names all stay
        //    candidates; resolution picks the first with the member).
        for (file, q) in index.types_named(simple) {
            push(file, q);
        }
        out
    }

    /// Resolve a dotted type path (`a.b.C`, `a.b.Outer.Inner`) to
    /// `(file, qualified)`: try every package/type split point from
    /// the longest package prefix downward, matching a declared type
    /// in that package's files.
    fn resolve_type_dotted(&self, index: &TypeIndex, dotted: &str) -> Option<(PathBuf, String)> {
        let segs: Vec<&str> = dotted.split('.').filter(|s| !s.is_empty()).collect();
        if segs.is_empty() {
            return None;
        }
        for k in (0..segs.len()).rev() {
            let package = segs[..k].join(".");
            let tpath = segs[k..].join("::");
            if let Some((file, q)) = index.type_in_package(&package, &tpath) {
                return Some((file, q));
            }
        }
        None
    }
}

/// Caller context for one file during edge resolution.
struct FileCtx<'a> {
    file: &'a Path,
    package: String,
    bindings: FileBindings,
}

/// The `::`-joined enclosing-type chain for a call site, innermost
/// first (`Outer::Inner` → `["Outer::Inner", "Outer"]`).
fn own_type_chain(container: Option<&str>) -> Vec<String> {
    let Some(c) = container else {
        return Vec::new();
    };
    let mut parts: Vec<&str> = c.split("::").collect();
    let mut out = Vec::new();
    while !parts.is_empty() {
        out.push(parts.join("::"));
        parts.pop();
    }
    out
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

/// Extract [`FileBindings`] from a file's detailed imports.
fn bindings_for(file: &JavaFile) -> FileBindings {
    let mut b = FileBindings::default();
    for d in file.detailed_imports() {
        collect_import(&d, &mut b);
    }
    b
}

fn collect_import(d: &DetailedImport, b: &mut FileBindings) {
    let imp = &d.import;
    if d.is_static {
        // `import static a.b.C.m` -> module is the type path, names
        // the member; `import static a.b.C.*` -> wildcard over members.
        if imp.wildcard {
            if !imp.module.is_empty() {
                b.static_wildcards.push(imp.module.clone());
            }
        } else {
            for n in &imp.names {
                b.static_singles.push((imp.module.clone(), n.name.clone()));
            }
        }
        return;
    }
    if imp.wildcard {
        if !imp.module.is_empty() {
            b.wildcard_pkgs.push(imp.module.clone());
        }
        return;
    }
    for n in &imp.names {
        let dotted = if imp.module.is_empty() {
            n.name.clone()
        } else {
            format!("{}.{}", imp.module, n.name)
        };
        b.single_types
            .push((n.alias.clone().unwrap_or_else(|| n.name.clone()), dotted));
    }
}

/// Indexes over every declared type in the project.
struct TypeIndex {
    types: Vec<TypeInfo>,
    /// (package, qualified) -> type index.
    by_key: BTreeMap<(String, String), usize>,
    /// simple name -> type indexes.
    by_simple: BTreeMap<String, Vec<usize>>,
    /// file -> [(qualified, simple)] declared in that file.
    by_file: BTreeMap<PathBuf, Vec<(String, String)>>,
    /// package -> [(file, qualified, simple)] declared in package.
    by_package: BTreeMap<String, Vec<(PathBuf, String, String)>>,
}

impl TypeIndex {
    fn build(project: &JavaProject) -> Self {
        let mut index = TypeIndex {
            types: Vec::new(),
            by_key: BTreeMap::new(),
            by_simple: BTreeMap::new(),
            by_file: BTreeMap::new(),
            by_package: BTreeMap::new(),
        };
        for (path, file) in &project.files {
            let package = file.package_name().unwrap_or_default();
            let symbols = file.symbols();
            for sym in symbols
                .iter()
                .filter(|s| matches!(s.kind, SymbolKind::Class | SymbolKind::Enum))
            {
                let qualified = sym.qualified_name();
                let mut methods = BTreeMap::new();
                for m in symbols.iter().filter(|s| {
                    s.kind == SymbolKind::Function
                        && s.container.as_deref() == Some(qualified.as_str())
                }) {
                    methods.insert(m.name.clone(), m.qualified_name());
                }
                let idx = index.types.len();
                index.types.push(TypeInfo {
                    file: path.clone(),
                    qualified: qualified.clone(),
                    methods,
                });
                index
                    .by_key
                    .insert((package.clone(), qualified.clone()), idx);
                index
                    .by_simple
                    .entry(sym.name.clone())
                    .or_default()
                    .push(idx);
                index
                    .by_file
                    .entry(path.clone())
                    .or_default()
                    .push((qualified.clone(), sym.name.clone()));
                index.by_package.entry(package.clone()).or_default().push((
                    path.clone(),
                    qualified.clone(),
                    sym.name.clone(),
                ));
            }
        }
        index
    }

    /// `(file, qualified)` of the type `qualified` in `package`, if declared.
    fn type_in_package(&self, package: &str, qualified: &str) -> Option<(PathBuf, String)> {
        let idx = *self
            .by_key
            .get(&(package.to_string(), qualified.to_string()))?;
        let t = &self.types[idx];
        Some((t.file.clone(), t.qualified.clone()))
    }

    /// Method entity `name` of type `qualified` in `file`.
    fn method(&self, file: &Path, qualified: &str, name: &str) -> Option<String> {
        self.types
            .iter()
            .find(|t| t.file == file && t.qualified == qualified)
            .and_then(|t| t.methods.get(name).cloned())
    }

    /// All `(file, qualified)` types declared in `file`.
    fn types_in_file(&self, file: &Path) -> Vec<(PathBuf, String)> {
        self.by_file
            .get(file)
            .map(|v| {
                v.iter()
                    .map(|(q, _)| (file.to_path_buf(), q.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `(file, qualified)` types named `simple` declared in `file`.
    fn types_in_file_named(&self, file: &Path, simple: &str) -> Vec<(PathBuf, String)> {
        self.by_file
            .get(file)
            .map(|v| {
                v.iter()
                    .filter(|(_, s)| s == simple)
                    .map(|(q, _)| (file.to_path_buf(), q.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `(file, qualified)` types named `simple` in `package`.
    fn types_in_package(&self, package: &str, simple: &str) -> Vec<(PathBuf, String)> {
        self.by_package
            .get(package)
            .map(|v| {
                v.iter()
                    .filter(|(_, _, s)| s == simple)
                    .map(|(f, q, _)| (f.clone(), q.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `(file, qualified)` of every type named `simple` project-wide.
    fn types_named(&self, simple: &str) -> Vec<(PathBuf, String)> {
        self.by_simple
            .get(simple)
            .map(|idxs| {
                idxs.iter()
                    .map(|i| {
                        let t = &self.types[*i];
                        (t.file.clone(), t.qualified.clone())
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Compute the source root for `entry` declaring `package`: the
/// ancestor `A` of the file's parent where `A/<package path>` equals
/// the parent. Falls back to the parent directory.
fn source_root(entry: &Path, package: &str) -> PathBuf {
    let parent = entry
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    if package.is_empty() {
        return parent;
    }
    let pkg_rel = package.replace('.', "/");
    for anc in parent.ancestors() {
        if anc.join(&pkg_rel) == parent {
            return anc.to_path_buf();
        }
    }
    parent
}

/// Directories skipped during source-root discovery (build outputs,
/// VCS, and dependency trees).
fn skip_dir(name: &str) -> bool {
    name.starts_with('.')
        || matches!(
            name,
            "target" | "build" | "out" | "bin" | "obj" | "node_modules" | "dist"
        )
}

/// Every `.java` file under `root`, recursively, skipping build/VCS
/// directories. Deterministic (sorted) order is not required —
/// callers canonicalize and store in maps.
fn java_files_under(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut queue = VecDeque::from([root.to_path_buf()]);
    while let Some(dir) = queue.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                if !skip_dir(&entry.file_name().to_string_lossy()) {
                    queue.push_back(path);
                }
            } else if ft.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e == "java")
            {
                out.push(path);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn fixture(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/java-sample")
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
    fn discovers_source_root_from_package() {
        let entry = fixture("src/com/example/app/Main.java");
        let project = JavaProject::load(&entry).unwrap();
        assert_eq!(project.src_root, fixture("src").canonicalize().unwrap());
        assert_eq!(project.files.len(), 3);
        assert!(project.packages.contains_key("com.example.app"));
        assert!(project.packages.contains_key("com.example.util"));
    }

    #[test]
    fn resolves_unqualified_and_this_calls() {
        let entry = fixture("src/com/example/app/Main.java");
        let project = JavaProject::load(&entry).unwrap();
        let graph = project.call_graph();
        // `helper()` inside main -> Main::helper.
        let e = edge(&graph, "Main.java::Main::main", "helper");
        assert!(e
            .callee
            .as_deref()
            .unwrap()
            .ends_with("Main.java::Main::helper"));
        // `helper()` inside nested Worker -> Main::Worker::helper? No:
        // Worker's own chain is Worker -> Main, so it resolves to
        // Main::helper via the enclosing-type fallback.
        let e = edge(&graph, "Main.java::Main::Worker::run", "helper");
        assert!(e
            .callee
            .as_deref()
            .unwrap()
            .ends_with("Main.java::Main::helper"));
    }

    #[test]
    fn resolves_static_import_and_type_calls() {
        let dir = std::env::temp_dir().join(format!("strata-java-{}", std::process::id()));
        let src = dir.join("src/p");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("Util.java"),
            "package p;\npublic class Util {\n    public Util() {}\n    public static int go() { return 1; }\n    public int inst() { return 2; }\n}\n",
        )
        .unwrap();
        std::fs::write(
            src.join("Main.java"),
            "package p;\nimport static p.Util.go;\npublic class Main {\n    void m() {\n        go();\n        Util.inst();\n        new Util();\n    }\n}\n",
        )
        .unwrap();
        let project = JavaProject::load(&src.join("Main.java")).unwrap();
        let graph = project.call_graph();
        let e = edge(&graph, "Main.java::Main::m", "go");
        assert!(e
            .callee
            .as_deref()
            .unwrap()
            .ends_with("Util.java::Util::go"));
        let e = edge(&graph, "Main.java::Main::m", "Util.inst");
        assert!(e
            .callee
            .as_deref()
            .unwrap()
            .ends_with("Util.java::Util::inst"));
        let e = edge(&graph, "Main.java::Main::m", "Util");
        assert!(e
            .callee
            .as_deref()
            .unwrap()
            .ends_with("Util.java::Util::Util"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn resolves_cross_package_type_call() {
        let entry = fixture("src/com/example/app/Main.java");
        let project = JavaProject::load(&entry).unwrap();
        let graph = project.call_graph();
        // `Formatter.format(name)` — Formatter is single-type-imported.
        let e = edge(&graph, "Main.java::Main::main", "Formatter.format");
        assert!(e
            .callee
            .as_deref()
            .unwrap()
            .ends_with("Formatter.java::Formatter::format"));
        // `new Worker().run()` — receiver is an expression: unresolved.
        let e = edge(&graph, "Main.java::Main::main", "new Worker().run");
        assert_eq!(e.callee, None);
        // `Arrays.asList`/`System.out.println` — external: unresolved.
        assert_eq!(
            edge(&graph, "Main.java::Main::main", "Arrays.asList").callee,
            None
        );
        assert_eq!(
            edge(&graph, "Main.java::Main::main", "System.out.println").callee,
            None
        );
    }

    #[test]
    fn lambda_calls_attribute_to_enclosing_method() {
        let entry = fixture("src/com/example/app/Main.java");
        let project = JavaProject::load(&entry).unwrap();
        let graph = project.call_graph();
        // `() -> helper()` inside main attributes `helper()` to main.
        let e = edge(&graph, "Main.java::Main::main", "helper");
        assert!(e.callee.is_some());
    }
}
