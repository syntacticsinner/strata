//! Python language frontend.
//!
//! Tier 1 (syntax parsing via tree-sitter), Tier 2 (local semantics:
//! function/class/type-alias/import declarations, `Enum` member
//! assignments as `variant` symbols (X12), comments), and Tier 3-lite
//! (`imports`, `call_sites`, and [`crate::python_project::PythonProject`]
//! module/import resolution). Dynamic imports (`importlib`,
//! `__import__`), `sys.path` manipulation, and star-import expansion are
//! out of scope — see `PythonProject` for the documented resolution
//! subset.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::depth::DepthGuard;
use strata_core::scan::Language;
use strata_core::semantic_model::{attached_docs, file_doc_text, SEMANTIC_SCHEMA_VERSION};
use tree_sitter::{Node, Parser, Tree};

pub use crate::model::{
    range_of, CallSite, Callee, Comment, FunctionCalls, Import, ImportedName, Position,
    SemanticFile, Symbol, SymbolKind, TextRange, Tier,
};

pub mod cfg;

/// Highest frontend tier this module currently supports.
pub const SUPPORTED_TIER: Tier = Tier::Two;

/// A parsed Python source file. Owns the tree-sitter tree and source text.
pub struct PythonFile {
    path: PathBuf,
    source: String,
    tree: Tree,
}

impl PythonFile {
    /// Parse a Python source file from disk.
    pub fn parse(path: &Path) -> io::Result<Self> {
        let source = fs::read_to_string(path)?;
        Ok(Self::parse_str(path.to_path_buf(), source))
    }

    /// Parse in-memory source.
    pub fn parse_str(path: PathBuf, source: String) -> Self {
        let mut parser = Parser::new();
        let language: tree_sitter::Language = tree_sitter_python::LANGUAGE.into();
        parser
            .set_language(&language)
            .expect("python grammar must load");
        let tree = parser.parse(&source, None).expect("parse must succeed");
        PythonFile { path, source, tree }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the parse tree contains syntax errors.
    pub fn has_error(&self) -> bool {
        self.tree.root_node().has_error()
    }

    /// Structured parse diagnostics (roadmap 2E/E3): `ERROR` nodes and
    /// missing tokens with source locations.
    pub fn diagnostics(&self) -> Vec<strata_core::diagnostics::Diagnostic> {
        crate::diagnostics::tree_diagnostics(&self.tree, &self.path, &self.source, "python")
    }

    /// The syntax tree's root node kind (`module` for Python).
    pub fn root_kind(&self) -> &str {
        self.tree.root_node().kind()
    }

    /// All symbol declarations in the file, in source order (Tier 2).
    ///
    /// `Symbol::container` carries the enclosing scope qualifier —
    /// `Class` for methods, `Class::method` for nested functions —
    /// `::`-joined, matching [`FunctionCalls::container`].
    pub fn symbols(&self) -> Vec<Symbol> {
        let mut out = Vec::new();
        let mut scopes = Vec::new();
        let enum_bases = EnumBases::from_imports(&self.imports());
        collect_py_symbols(
            self.tree.root_node(),
            &self.source,
            &mut scopes,
            &mut out,
            &enum_bases,
        );
        out
    }

    /// All comments in the file, in source order (Tier 1).
    pub fn comments(&self) -> Vec<Comment> {
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "comment" {
                out.push(Comment {
                    range: range_of(&node),
                    text: node_text(&node, &self.source).to_string(),
                });
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                stack.push(child);
            }
        }
        out.reverse();
        out
    }

    /// All import statements in the file, in source order (Tier 2),
    /// lowered to the canonical [`Import`] form.
    ///
    /// Covers `import a.b [as x]`, `from a.b import c [as d]`, and
    /// relative `from . import x` / `from ..pkg import y` forms.
    /// `from __future__ import ...` is reported as an import of
    /// `__future__`. Dynamic imports are not expressions in the grammar
    /// and are not covered.
    pub fn imports(&self) -> Vec<Import> {
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            match node.kind() {
                "import_statement" => {
                    let mut cursor = node.walk();
                    for name in node.children_by_field_name("name", &mut cursor) {
                        out.push(import_entry(&name, &self.source));
                    }
                }
                "import_from_statement" => {
                    out.push(from_import(&node, &self.source));
                }
                "future_import_statement" => {
                    out.push(Import {
                        module: "__future__".to_string(),
                        alias: None,
                        names: from_names(&node, &self.source),
                        level: 0,
                        wildcard: false,
                        range: range_of(&node),
                    });
                }
                _ => {}
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                stack.push(child);
            }
        }
        out.reverse();
        out
    }

    /// Lower this file into the canonical [`SemanticFile`] semantic model:
    /// symbols, imports, call sites, comments, and derived documentation.
    pub fn semantic_model(&self) -> SemanticFile {
        let symbols = self.symbols();
        let comments = self.comments();
        let symbol_docs = attached_docs(&symbols, &comments);
        let mut file_doc = file_doc_text(&comments, is_doc_comment);
        if let Some(module_doc) = python_module_docstring(&self.source) {
            file_doc = if file_doc.is_empty() {
                module_doc
            } else {
                format!("{module_doc}\n{file_doc}")
            };
        }
        let mut extensions = std::collections::BTreeMap::new();
        extensions.insert(
            "python.parse_error".to_string(),
            serde_json::json!(self.has_error()),
        );
        SemanticFile {
            schema_version: SEMANTIC_SCHEMA_VERSION,
            language: Language::Python,
            symbols,
            imports: self.imports(),
            calls: self.call_sites(),
            comments,
            file_doc,
            symbol_docs,
            extensions,
            diagnostics: self.diagnostics(),
        }
    }

    /// Call expressions grouped by enclosing `function_definition`.
    ///
    /// Every `function_definition` — module-level functions, methods,
    /// and nested functions — gets its own entry. `FunctionCalls::name`
    /// is the bare function name; `container` carries the enclosing
    /// scope qualifier (`Class` for a method, `Class::method` for a
    /// function nested inside a method). Calls inside lambdas are
    /// attributed to the enclosing function; calls in class bodies
    /// (outside any function) are not recorded. Decorator expressions
    /// are not part of the function body and are not scanned.
    pub fn call_sites(&self) -> Vec<FunctionCalls> {
        let mut out = Vec::new();
        let mut scopes = Vec::new();
        collect_py_functions(self.tree.root_node(), &self.source, &mut scopes, &mut out);
        out
    }
}

/// Whether a comment is a Python doc comment. All `#` comments count —
/// Python has no doc-comment marker distinction (docstrings are string
/// expressions, handled separately via [`python_module_docstring`]).
fn is_doc_comment(text: &str) -> bool {
    text.starts_with('#')
}

/// Extract a Python module docstring (`"""..."""` or `'''...'''`) appearing
/// before the first statement. Heuristic: first triple-quoted block in the
/// file. Returns `None` when absent.
fn python_module_docstring(source: &str) -> Option<String> {
    // Find the earliest triple-quote of either kind.
    let dq = source.find("\"\"\"");
    let sq = source.find("'''");
    let (start, delim) = match (dq, sq) {
        (Some(d), Some(s)) if d <= s => (d, "\"\"\""),
        (Some(_), Some(_)) => (sq.unwrap(), "'''"),
        (Some(d), None) => (d, "\"\"\""),
        (None, Some(s)) => (s, "'''"),
        (None, None) => return None,
    };
    let rest = &source[start + delim.len()..];
    let end = rest.find(delim)?;
    let doc = rest[..end].trim();
    if doc.is_empty() {
        None
    } else {
        Some(doc.to_string())
    }
}

/// Build an [`Import`] from one `name` child of an `import_statement`
/// (`dotted_name` or `aliased_import`): `import a.b [as x]`.
fn import_entry(node: &Node, source: &str) -> Import {
    if node.kind() == "aliased_import" {
        let module = node
            .child_by_field_name("name")
            .map(|n| dotted_text(&n, source))
            .unwrap_or_default();
        let alias = node
            .child_by_field_name("alias")
            .map(|n| node_text(&n, source).to_string());
        Import {
            module,
            alias,
            names: Vec::new(),
            level: 0,
            wildcard: false,
            range: range_of(node),
        }
    } else {
        Import {
            module: dotted_text(node, source),
            alias: None,
            names: Vec::new(),
            level: 0,
            wildcard: false,
            range: range_of(node),
        }
    }
}

/// Build an [`Import`] from an `import_from_statement` node:
/// `from <dots><module> import n1, n2 as m2`.
fn from_import(node: &Node, source: &str) -> Import {
    let module_name = node.child_by_field_name("module_name");
    let (level, module) = match module_name {
        Some(m) if m.kind() == "relative_import" => {
            let text = node_text(&m, source);
            let level = text.chars().take_while(|c| *c == '.').count();
            (level, text[level..].trim().to_string())
        }
        Some(m) => (0, dotted_text(&m, source)),
        None => (0, String::new()),
    };
    let wildcard = node
        .children(&mut node.walk())
        .any(|c| c.kind() == "wildcard_import");
    Import {
        module,
        alias: None,
        names: from_names(node, source),
        level,
        wildcard,
        range: range_of(node),
    }
}

/// Imported member names from the `name` fields of an import statement
/// (`dotted_name` or `aliased_import` children).
fn from_names(node: &Node, source: &str) -> Vec<ImportedName> {
    let mut out = Vec::new();
    let mut cursor = node.walk();
    for name in node.children_by_field_name("name", &mut cursor) {
        if name.kind() == "aliased_import" {
            let orig = name
                .child_by_field_name("name")
                .map(|n| dotted_text(&n, source))
                .unwrap_or_default();
            let alias = name
                .child_by_field_name("alias")
                .map(|n| node_text(&n, source).to_string());
            out.push(ImportedName { name: orig, alias });
        } else {
            out.push(ImportedName {
                name: dotted_text(&name, source),
                alias: None,
            });
        }
    }
    out
}

/// Dotted text of a `dotted_name`/`attribute`-shaped node
/// (`a.b.c`), falling back to trimmed source text.
fn dotted_text(node: &Node, source: &str) -> String {
    if node.kind() == "dotted_name" || node.kind() == "attribute" {
        let mut parts = Vec::new();
        flatten_dotted(node, source, &mut parts);
        if !parts.is_empty() {
            return parts.join(".");
        }
    }
    node_text(node, source).trim().to_string()
}

fn flatten_dotted(node: &Node, source: &str, out: &mut Vec<String>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "identifier" => out.push(node_text(node, source).to_string()),
        "dotted_name" => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                if child.kind() == "identifier" {
                    flatten_dotted(&child, source, out);
                }
            }
        }
        "attribute" => {
            if let Some(obj) = node.child_by_field_name("object") {
                flatten_dotted(&obj, source, out);
            }
            if let Some(attr) = node.child_by_field_name("attribute") {
                flatten_dotted(&attr, source, out);
            }
        }
        _ => {
            let text = node_text(node, source).trim();
            if !text.is_empty() {
                out.push(text.to_string());
            }
        }
    }
}

/// Recursive walk collecting `function_definition` nodes with their
/// enclosing scope qualifiers. Nested definitions are visited with an
/// extended scope stack; calls are collected per function by
/// [`collect_py_calls`].
fn collect_py_functions(
    node: Node,
    source: &str,
    scopes: &mut Vec<String>,
    out: &mut Vec<FunctionCalls>,
) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "function_definition" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(&n, source).to_string())
                .unwrap_or_else(|| "<anonymous>".to_string());
            let container = if scopes.is_empty() {
                None
            } else {
                Some(scopes.join("::"))
            };
            let mut calls = Vec::new();
            if let Some(body) = node.child_by_field_name("body") {
                collect_py_calls(body, source, &mut calls);
            }
            out.push(FunctionCalls {
                name: name.clone(),
                container,
                range: range_of(&node),
                calls,
            });
            scopes.push(name);
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                collect_py_functions(child, source, scopes, out);
            }
            scopes.pop();
            return;
        }
        "class_definition" => {
            if let Some(name) = node.child_by_field_name("name") {
                scopes.push(node_text(&name, source).to_string());
                let mut cursor = node.walk();
                for child in node.children(&mut cursor) {
                    collect_py_functions(child, source, scopes, out);
                }
                scopes.pop();
                return;
            }
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_py_functions(child, source, scopes, out);
    }
}

/// Depth-first collection of `call` nodes. Nested `function_definition`
/// and `class_definition` nodes are skipped — they produce their own
/// `FunctionCalls` entries — while lambdas are descended into so their
/// calls are attributed to the enclosing function.
fn collect_py_calls(node: Node, source: &str, out: &mut Vec<CallSite>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if node.kind() == "call" {
        if let Some(callee) = py_callee_for(&node, source) {
            out.push(CallSite {
                callee,
                range: range_of(&node),
            });
        }
    }
    if matches!(node.kind(), "function_definition" | "class_definition") {
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_py_calls(child, source, out);
    }
}

fn py_callee_for(call: &Node, source: &str) -> Option<Callee> {
    let f = call.child_by_field_name("function")?;
    match f.kind() {
        "identifier" => {
            let text = node_text(&f, source).trim();
            if text.is_empty() {
                None
            } else {
                Some(Callee::Path(text.to_string()))
            }
        }
        "attribute" => {
            // `self.m(...)` / `cls.m(...)` become method callees; every
            // other attribute chain is treated as a dotted path.
            if let Some(root) = attribute_root(&f, source) {
                if root == "self" || root == "cls" {
                    let name = f
                        .child_by_field_name("attribute")
                        .map(|n| node_text(&n, source).to_string())
                        .unwrap_or_default();
                    if !name.is_empty() {
                        return Some(Callee::Method {
                            receiver: root.to_string(),
                            name,
                        });
                    }
                }
            }
            let text = dotted_text(&f, source);
            if text.is_empty() {
                None
            } else {
                Some(Callee::Path(text))
            }
        }
        _ => {
            let text = node_text(&f, source).trim();
            if text.is_empty() {
                None
            } else {
                Some(Callee::Path(text.to_string()))
            }
        }
    }
}

/// Leftmost identifier of an attribute chain (`a.b.c` -> `a`).
fn attribute_root<'a>(node: &Node, source: &'a str) -> Option<&'a str> {
    let mut cur = *node;
    loop {
        match cur.kind() {
            "attribute" => cur = cur.child_by_field_name("object")?,
            "identifier" => return Some(node_text(&cur, source)),
            _ => return None,
        }
    }
}

fn node_text<'a>(node: &Node, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or("")
}

/// Alias name for `type X = ...` / `type List[T] = ...`: the leftmost
/// identifier in the `left` type expression.
fn type_alias_name(node: &Node, source: &str) -> String {
    let Some(left) = node.child_by_field_name("left") else {
        return String::new();
    };
    first_identifier(&left, source)
        .unwrap_or_default()
        .to_string()
}

fn first_identifier<'a>(node: &Node, source: &'a str) -> Option<&'a str> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    if node.kind() == "identifier" {
        return Some(node_text(node, source));
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if let Some(name) = first_identifier(&child, source) {
            return Some(name);
        }
    }
    None
}

/// Depth-first collection of symbol declarations with their enclosing
/// scope qualifiers. `class_definition` and `function_definition` nodes
/// push their name before descending, mirroring the scope rules of
/// [`collect_py_functions`].
fn collect_py_symbols(
    node: Node,
    source: &str,
    scopes: &mut Vec<String>,
    out: &mut Vec<Symbol>,
    enum_bases: &EnumBases,
) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if let Some(mut sym) = symbol_for_node(&node, source) {
        sym.container = if scopes.is_empty() {
            None
        } else {
            Some(scopes.join("::"))
        };
        out.push(sym);
    }
    let scope = match node.kind() {
        "class_definition" | "function_definition" => node
            .child_by_field_name("name")
            .map(|n| node_text(&n, source).to_string())
            .filter(|s| !s.is_empty()),
        _ => None,
    };
    if let Some(name) = &scope {
        scopes.push(name.clone());
    }
    // X12: `Enum` subclasses emit one `variant` symbol per member
    // assignment; `scopes` already carries the class name, so member
    // containers match the qualified-name convention.
    if node.kind() == "class_definition" && is_enum_class(&node, source, enum_bases) {
        collect_enum_variants(&node, source, scopes, out);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_py_symbols(child, source, scopes, out, enum_bases);
    }
    if scope.is_some() {
        scopes.pop();
    }
}

/// `enum` base names recognized for variant extraction (X12). A base
/// only qualifies with import evidence (see [`EnumBases`]) so a
/// user-defined `Enum` class or an unrelated `enums.Flag` module does
/// not produce variant symbols.
const ENUM_BASES: &[&str] = &["Enum", "IntEnum", "StrEnum", "Flag", "IntFlag"];

/// Import-derived evidence that a name refers to the `enum` module's
/// bases. Extraction stays syntactic: `from enum import Enum [as E]`
/// makes `E` a bare base, `import enum [as e]` makes `e.Enum` a dotted
/// base, and `from enum import *` admits every [`ENUM_BASES`] name.
#[derive(Default)]
struct EnumBases {
    /// Bound names for `import enum [as x]` (`enum` or the alias).
    modules: std::collections::HashSet<String>,
    /// Bare names bound by `from enum import N [as M]` where `N` is a
    /// recognized enum base.
    names: std::collections::HashSet<String>,
    /// `from enum import *` was seen.
    wildcard: bool,
}

impl EnumBases {
    fn from_imports(imports: &[Import]) -> Self {
        let mut out = EnumBases::default();
        for import in imports {
            if import.module != "enum" || import.level != 0 {
                continue;
            }
            if import.names.is_empty() {
                // `import enum [as x]` — bound name is the alias or `enum`.
                out.modules
                    .insert(import.alias.clone().unwrap_or_else(|| "enum".to_string()));
            } else {
                // `from enum import ...`
                out.wildcard |= import.wildcard;
                for name in &import.names {
                    if ENUM_BASES.contains(&name.name.as_str()) {
                        out.names
                            .insert(name.alias.clone().unwrap_or_else(|| name.name.clone()));
                    }
                }
            }
        }
        out
    }

    /// Whether a base expression's dotted text names an `enum` base:
    /// bare `X` needs `from enum import X` (or a wildcard import) —
    /// `names` stores the *bound* name, so `from enum import Enum as E`
    /// admits `E` even though `E` is not in [`ENUM_BASES`]; dotted
    /// `m.X` needs `m` bound by `import enum [as m]` and `X` a
    /// recognized base name.
    fn admits(&self, dotted: &str) -> bool {
        let mut segs = dotted.split('.');
        let Some(last) = segs.next_back() else {
            return false;
        };
        match segs.next_back() {
            // Bare base name.
            None => self.names.contains(last) || (self.wildcard && ENUM_BASES.contains(&last)),
            // Dotted base: the final segment must be a recognized base
            // name, the segment before it an `enum` module binding,
            // and nothing may follow the base.
            Some(penultimate) if segs.next().is_none() && ENUM_BASES.contains(&last) => {
                self.modules.contains(penultimate)
            }
            _ => false,
        }
    }
}

/// Whether `class_definition` inherits from a recognized `enum` base
/// with import evidence. Subclasses of user-defined enums are not
/// resolved — extraction is syntactic only.
fn is_enum_class(node: &Node, source: &str, enum_bases: &EnumBases) -> bool {
    let Some(bases) = node.child_by_field_name("superclasses") else {
        return false;
    };
    bases
        .named_children(&mut bases.walk())
        .any(|base| enum_bases.admits(&dotted_text(&base, source)))
}

/// Emits `variant` symbols for member assignments in an enum class
/// body. Every name bound by a simple assignment counts — including
/// chained targets (`A = B = 1` binds both) and unpacked pattern
/// targets (`A, B = 1, 2`) — matching CPython's enum member collection.
/// Underscore-prefixed names follow enum convention (sunder/dunder/
/// private names are not members) and are skipped; non-identifier
/// targets (`self.x`, `a[0]`) produce no symbol. `detail` uses the
/// Rust variant payload vocabulary — Python members carry a backing
/// value, never a payload.
fn collect_enum_variants(class: &Node, source: &str, scopes: &[String], out: &mut Vec<Symbol>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    let Some(body) = class.child_by_field_name("body") else {
        return;
    };
    for stmt in body.named_children(&mut body.walk()) {
        if stmt.kind() != "expression_statement" {
            continue;
        }
        let mut cursor = stmt.walk();
        for child in stmt.named_children(&mut cursor) {
            if child.kind() == "assignment" {
                collect_variant_assign(&child, source, scopes, out);
            }
        }
    }
}

/// Emits variant symbols for one `assignment` node's targets, then
/// recurses into a chained `right` assignment (`A = B = 1`).
fn collect_variant_assign(assign: &Node, source: &str, scopes: &[String], out: &mut Vec<Symbol>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if let Some(left) = assign.child_by_field_name("left") {
        collect_target_names(&left, source, scopes, out);
    }
    if let Some(right) = assign.child_by_field_name("right") {
        if right.kind() == "assignment" {
            collect_variant_assign(&right, source, scopes, out);
        }
    }
}

/// Emits a `variant` symbol for each identifier bound by an assignment
/// target. Pattern containers (`pattern_list`, `tuple_pattern`,
/// `list_pattern`) recurse; `attribute`/`subscript` targets are not
/// simple member names and are skipped.
fn collect_target_names(target: &Node, source: &str, scopes: &[String], out: &mut Vec<Symbol>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match target.kind() {
        "identifier" => {
            let name = node_text(target, source);
            if name.is_empty() || name.starts_with('_') {
                return;
            }
            out.push(Symbol {
                name: name.to_string(),
                kind: SymbolKind::Variant,
                range: range_of(target),
                detail: "unit".to_string(),
                container: if scopes.is_empty() {
                    None
                } else {
                    Some(scopes.join("::"))
                },
                signature: String::new(),
                attributes: Vec::new(),
                visibility: None,
            });
        }
        "pattern_list" | "tuple_pattern" | "list_pattern" => {
            for child in target.named_children(&mut target.walk()) {
                collect_target_names(&child, source, scopes, out);
            }
        }
        _ => {}
    }
}

fn symbol_for_node(node: &Node, source: &str) -> Option<Symbol> {
    let kind = match node.kind() {
        "function_definition" => SymbolKind::Function,
        "class_definition" => SymbolKind::Class,
        "type_alias_statement" => SymbolKind::TypeAlias,
        "import_statement" | "import_from_statement" | "future_import_statement" => SymbolKind::Use,
        _ => return None,
    };

    let (name, detail) = if kind == SymbolKind::Use {
        // Imports have no single `name` field covering the whole statement;
        // use the trimmed statement text as both name and detail.
        let text = node_text(node, source).trim().to_string();
        (text.clone(), text)
    } else if kind == SymbolKind::TypeAlias {
        (type_alias_name(node, source), String::new())
    } else {
        let name = node
            .child_by_field_name("name")
            .map(|n| node_text(&n, source).to_string())
            .unwrap_or_default();
        (name, String::new())
    };

    let signature = match kind {
        SymbolKind::Function => {
            let params = node
                .child_by_field_name("parameters")
                .map(|n| node_text(&n, source))
                .unwrap_or("");
            let ret = node
                .child_by_field_name("return_type")
                .map(|n| node_text(&n, source))
                .unwrap_or("");
            // `return_type` excludes the `->` token; add it back.
            if ret.is_empty() {
                normalize_ws(params)
            } else {
                normalize_ws(&format!("{params} -> {ret}"))
            }
        }
        SymbolKind::TypeAlias => node
            .child_by_field_name("right")
            .map(|n| normalize_ws(node_text(&n, source)))
            .unwrap_or_default(),
        _ => String::new(),
    };

    // Decorators on `function_definition`/`class_definition` live in
    // the enclosing `decorated_definition` node.
    let attributes = python_attributes(node, source);
    let visibility = python_visibility(&name);

    Some(Symbol {
        name,
        kind,
        range: range_of(node),
        detail,
        container: None,
        signature,
        attributes,
        visibility,
    })
}

/// Python has no visibility syntax; the only signal is the
/// underscore convention — `_`-prefixed names are private
/// (`"private"`), everything else stays `None` (public-by-import is
/// the default and recording it would mark every declaration
/// externally visible — see [`Symbol::visibility`]).
fn python_visibility(name: &str) -> Option<String> {
    name.starts_with('_').then(|| "private".to_string())
}

/// Decorator texts (`@`-stripped, whitespace-normalized) from the
/// enclosing `decorated_definition`, in source order.
fn python_attributes(node: &Node, source: &str) -> Vec<String> {
    let Some(parent) = node.parent() else {
        return Vec::new();
    };
    if parent.kind() != "decorated_definition" {
        return Vec::new();
    }
    let mut attrs = Vec::new();
    for child in parent.named_children(&mut parent.walk()) {
        if child.kind() != "decorator" {
            continue;
        }
        let text = normalize_ws(node_text(&child, source).trim().trim_start_matches('@'));
        if !text.is_empty() {
            attrs.push(text);
        }
    }
    attrs
}

/// Collapse all whitespace runs to single spaces for stable comparison.
fn normalize_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/vertical-slice")
            .join(rel)
    }

    #[test]
    fn parses_fixture_script_symbols() {
        let f = PythonFile::parse(&fixture("scripts/report.py")).unwrap();
        assert!(!f.has_error());
        let symbols = f.symbols();
        assert!(symbols
            .iter()
            .any(|s| { s.kind == SymbolKind::Function && s.name == "main" }));
        let main = symbols
            .iter()
            .find(|s| s.kind == SymbolKind::Function && s.name == "main")
            .unwrap();
        assert_eq!(main.signature, "(path: str) -> int");
        let uses: Vec<_> = symbols
            .iter()
            .filter(|s| s.kind == SymbolKind::Use)
            .collect();
        assert_eq!(uses.len(), 2);
        assert!(uses.iter().all(|s| s.name.starts_with("import ")));
    }

    #[test]
    fn extracts_comments() {
        let f = PythonFile::parse(&fixture("scripts/report.py")).unwrap();
        let comments = f.comments();
        assert!(comments.iter().any(|c| c.text.starts_with("#")));
    }

    #[test]
    fn detects_syntax_errors_without_failing() {
        let f = PythonFile::parse_str(
            PathBuf::from("broken.py"),
            "def ok():\n    pass\ndef broken(:\n".to_string(),
        );
        assert!(f.has_error());
        assert!(f.symbols().iter().any(|s| s.name == "ok"));
    }

    #[test]
    fn finds_decorated_and_nested_defs() {
        let src = "import os\n\nclass A:\n    def method(self):\n        pass\n\n@decorator\ndef top():\n    pass\n";
        let f = PythonFile::parse_str(PathBuf::from("t.py"), src.to_string());
        let symbols = f.symbols();
        let names: Vec<_> = symbols.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"A"));
        assert!(names.contains(&"method"));
        assert!(names.contains(&"top"));
        // `@decorator` on `top` is recorded, `@`-stripped.
        let top = symbols.iter().find(|s| s.name == "top").unwrap();
        assert_eq!(top.attributes, vec!["decorator".to_string()]);
        assert!(symbols
            .iter()
            .find(|s| s.name == "method")
            .unwrap()
            .attributes
            .is_empty());
    }

    #[test]
    fn visibility_underscore_convention() {
        let f = PythonFile::parse_str(
            PathBuf::from("t.py"),
            "def _hidden():\n    pass\n\ndef shown():\n    pass\n".to_string(),
        );
        let vis_of = |name: &str| {
            f.symbols()
                .iter()
                .find(|s| s.name == name)
                .unwrap_or_else(|| panic!("{name}"))
                .visibility
                .clone()
        };
        assert_eq!(vis_of("_hidden").as_deref(), Some("private"));
        assert_eq!(vis_of("shown"), None);
    }

    #[test]
    fn symbol_containers_track_classes_and_nested_defs() {
        let src = "class A:\n    def method(self):\n        def inner():\n            pass\n\ndef outer():\n    class B:\n        pass\n";
        let f = PythonFile::parse_str(PathBuf::from("t.py"), src.to_string());
        let symbols = f.symbols();
        let container_of = |name: &str| {
            symbols
                .iter()
                .find(|s| s.name == name)
                .and_then(|s| s.container.clone())
        };
        assert_eq!(container_of("method").as_deref(), Some("A"));
        assert_eq!(container_of("inner").as_deref(), Some("A::method"));
        assert_eq!(container_of("B").as_deref(), Some("outer"));
        assert_eq!(container_of("A"), None);
        assert_eq!(container_of("outer"), None);
        let method = symbols.iter().find(|s| s.name == "method").unwrap();
        assert_eq!(method.qualified_name(), "A::method");
    }

    #[test]
    fn records_type_alias_signatures() {
        let src = "type X = int\ntype List[T] = list[T]\n";
        let f = PythonFile::parse_str(PathBuf::from("t.py"), src.to_string());
        let symbols = f.symbols();
        let signature_of = |name: &str| {
            symbols
                .iter()
                .find(|s| s.kind == SymbolKind::TypeAlias && s.name == name)
                .map(|s| s.signature.as_str())
                .unwrap_or_else(|| panic!("missing type alias {name}"))
        };
        assert_eq!(signature_of("X"), "int");
        assert_eq!(signature_of("List"), "list[T]");
    }

    #[test]
    fn enum_class_members_are_variant_symbols() {
        // X12: `Enum` subclasses emit `variant` symbols for member
        // assignments — including chained (`A = B = 1`) and unpacked
        // (`C, D = 2, 3`) targets, matching CPython member collection;
        // underscore-prefixed names are not members.
        let src = "from enum import Enum, IntEnum, auto\nimport enum\n\n\
                   class Color(Enum):\n    RED = 1\n    GREEN = auto()\n    _private = 3\n    __dunder__ = 4\n\n\
                   class Level(IntEnum):\n    LOW = 1\n\n\
                   class Other(enum.Flag):\n    A = enum.auto()\n\n\
                   class Chained(Enum):\n    X = Y = 1\n\n\
                   class Unpacked(Enum):\n    P, Q = 1, 2\n\n\
                   class NotEnum:\n    Z = 1\n";
        let f = PythonFile::parse_str(PathBuf::from("t.py"), src.to_string());
        let symbols = f.symbols();
        let variant = |name: &str, container: &str| {
            symbols
                .iter()
                .find(|s| {
                    s.kind == SymbolKind::Variant
                        && s.name == name
                        && s.container.as_deref() == Some(container)
                })
                .unwrap_or_else(|| panic!("missing variant {name} in {container}"))
        };
        for (name, container) in [
            ("RED", "Color"),
            ("GREEN", "Color"),
            ("LOW", "Level"),
            ("A", "Other"),
            ("X", "Chained"),
            ("Y", "Chained"),
            ("P", "Unpacked"),
            ("Q", "Unpacked"),
        ] {
            let v = variant(name, container);
            assert_eq!(v.detail, "unit", "{name}");
        }
        for skipped in ["_private", "__dunder__", "Z"] {
            assert!(
                !symbols
                    .iter()
                    .any(|s| s.kind == SymbolKind::Variant && s.name == skipped),
                "{skipped} should not be a variant"
            );
        }
        // The enum classes themselves remain `class` symbols.
        for cls in ["Color", "Level", "Other", "Chained", "Unpacked"] {
            assert!(symbols
                .iter()
                .any(|s| s.kind == SymbolKind::Class && s.name == cls));
        }
    }

    #[test]
    fn enum_variants_require_import_evidence() {
        // AUDIT-FE-001: an `Enum`-named user base or an unrelated
        // `enums.Flag` module must not produce variant symbols — only
        // bases backed by `enum` imports qualify.
        let src = "class Enum:\n    pass\n\n\
                   class Fake(Enum):\n    A = 1\n\n\
                   import enums\n\n\
                   class Other(enums.Flag):\n    B = 2\n\n\
                   class Bare(IntEnum):\n    C = 3\n";
        let f = PythonFile::parse_str(PathBuf::from("t.py"), src.to_string());
        let symbols = f.symbols();
        assert!(
            !symbols.iter().any(|s| s.kind == SymbolKind::Variant),
            "no variant symbols without enum import evidence: {symbols:?}"
        );
    }

    #[test]
    fn enum_variants_admit_import_aliases() {
        // AUDIT-FE-002: `from enum import Enum as E` binds `E` — the
        // alias must qualify as a base even though it is not in
        // `ENUM_BASES`; dotted `import enum as en` spellings likewise.
        let src = "from enum import Enum as E, IntEnum as IE\nimport enum as en\n\n\
                   class Color(E):\n    RED = 1\n\n\
                   class Level(IE):\n    LOW = 1\n\n\
                   class Other(en.Flag):\n    A = 1\n";
        let f = PythonFile::parse_str(PathBuf::from("t.py"), src.to_string());
        let symbols = f.symbols();
        for (name, container) in [("RED", "Color"), ("LOW", "Level"), ("A", "Other")] {
            assert!(
                symbols.iter().any(|s| {
                    s.kind == SymbolKind::Variant
                        && s.name == name
                        && s.container.as_deref() == Some(container)
                }),
                "missing variant {name} in {container}: {symbols:?}"
            );
        }
    }

    /// Projection of an [`Import`] for assertions, ignoring `range`.
    #[derive(Debug, PartialEq, Eq)]
    struct ImportView {
        module: String,
        alias: Option<String>,
        level: usize,
        wildcard: bool,
        names: Vec<(String, Option<String>)>,
    }

    impl From<&Import> for ImportView {
        fn from(i: &Import) -> Self {
            ImportView {
                module: i.module.clone(),
                alias: i.alias.clone(),
                level: i.level,
                wildcard: i.wildcard,
                names: i
                    .names
                    .iter()
                    .map(|n| (n.name.clone(), n.alias.clone()))
                    .collect(),
            }
        }
    }

    #[test]
    fn extracts_structured_imports() {
        let src = "import json\nimport os.path as p\nfrom a.b import c, d as e\nfrom . import x\nfrom ..pkg import y\nfrom .mod import z\n";
        let f = PythonFile::parse_str(PathBuf::from("t.py"), src.to_string());
        let imports = f.imports();
        let view: Vec<ImportView> = imports.iter().map(ImportView::from).collect();
        assert_eq!(
            view,
            vec![
                ImportView {
                    module: "json".to_string(),
                    alias: None,
                    level: 0,
                    wildcard: false,
                    names: vec![]
                },
                ImportView {
                    module: "os.path".to_string(),
                    alias: Some("p".to_string()),
                    level: 0,
                    wildcard: false,
                    names: vec![]
                },
                ImportView {
                    module: "a.b".to_string(),
                    alias: None,
                    level: 0,
                    wildcard: false,
                    names: vec![
                        ("c".to_string(), None),
                        ("d".to_string(), Some("e".to_string()))
                    ]
                },
                ImportView {
                    module: "".to_string(),
                    alias: None,
                    level: 1,
                    wildcard: false,
                    names: vec![("x".to_string(), None)]
                },
                ImportView {
                    module: "pkg".to_string(),
                    alias: None,
                    level: 2,
                    wildcard: false,
                    names: vec![("y".to_string(), None)]
                },
                ImportView {
                    module: "mod".to_string(),
                    alias: None,
                    level: 1,
                    wildcard: false,
                    names: vec![("z".to_string(), None)]
                },
            ]
        );
        // Every import carries a source range.
        assert!(imports
            .iter()
            .all(|i| i.range.end_byte > i.range.start_byte));
    }

    #[test]
    fn detects_wildcard_import() {
        let f = PythonFile::parse_str(PathBuf::from("t.py"), "from helpers import *\n".to_string());
        let view: Vec<ImportView> = f.imports().iter().map(ImportView::from).collect();
        assert_eq!(
            view,
            vec![ImportView {
                module: "helpers".to_string(),
                alias: None,
                level: 0,
                wildcard: true,
                names: vec![]
            }]
        );
    }

    #[test]
    fn semantic_model_collects_file_semantics() {
        let src =
            "\"\"\"Module docs.\"\"\"\n# trailing note\nimport os\n\ndef f():\n    os.getcwd()\n";
        let f = PythonFile::parse_str(PathBuf::from("t.py"), src.to_string());
        let model = f.semantic_model();
        assert_eq!(model.language, Language::Python);
        // `import os` is a Use symbol; `f` is the function.
        assert_eq!(model.symbols.len(), 2);
        assert_eq!(model.imports.len(), 1);
        assert_eq!(model.calls.len(), 1);
        assert_eq!(model.file_doc, "Module docs.\ntrailing note");
        assert_eq!(model.symbol_docs.len(), model.symbols.len());
        let f_idx = model.symbols.iter().position(|s| s.name == "f").unwrap();
        assert_eq!(model.symbol_docs[f_idx], None);
    }

    #[test]
    fn extracts_call_sites_with_containers() {
        let src = r#"
import helpers

def free():
    helpers.fmt(1)
    local()

def local():
    pass

class Greeter:
    def hello(self):
        self.helper()
        Greeter.static()

    def helper(self):
        pass

    @staticmethod
    def static():
        inner()

def inner():
    pass

def outer():
    def nested():
        free()
    nested()
    f = lambda: local()
    f()
"#;
        let f = PythonFile::parse_str(PathBuf::from("t.py"), src.to_string());
        let calls = f.call_sites();
        let by_entity = |name: &str| {
            calls
                .iter()
                .find(|c| c.name == name)
                .unwrap_or_else(|| panic!("no function {name}"))
        };

        let free = by_entity("free");
        assert_eq!(free.container, None);
        assert_eq!(free.calls.len(), 2);
        assert_eq!(free.calls[0].callee, Callee::Path("helpers.fmt".into()));
        assert_eq!(free.calls[1].callee, Callee::Path("local".into()));

        let hello = by_entity("hello");
        assert_eq!(hello.container.as_deref(), Some("Greeter"));
        assert_eq!(
            hello.calls[0].callee,
            Callee::Method {
                receiver: "self".into(),
                name: "helper".into()
            }
        );
        assert_eq!(hello.calls[1].callee, Callee::Path("Greeter.static".into()));

        let static_m = by_entity("static");
        assert_eq!(static_m.container.as_deref(), Some("Greeter"));
        assert_eq!(static_m.calls[0].callee, Callee::Path("inner".into()));

        let nested = by_entity("nested");
        assert_eq!(nested.container.as_deref(), Some("outer"));
        assert_eq!(nested.calls[0].callee, Callee::Path("free".into()));

        // Lambda calls are attributed to `outer`; `f()` is a call too.
        let outer = by_entity("outer");
        assert_eq!(outer.calls.len(), 3);
        assert_eq!(outer.calls[0].callee, Callee::Path("nested".into()));
        assert_eq!(outer.calls[1].callee, Callee::Path("local".into()));
        assert_eq!(outer.calls[2].callee, Callee::Path("f".into()));
    }

    #[test]
    fn call_sites_skip_nested_bodies() {
        // Calls inside a nested def belong to the nested function, not
        // the enclosing one.
        let src = "def outer():\n    def inner():\n        target()\n    other()\n";
        let f = PythonFile::parse_str(PathBuf::from("t.py"), src.to_string());
        let calls = f.call_sites();
        let outer = calls.iter().find(|c| c.name == "outer").unwrap();
        let inner = calls.iter().find(|c| c.name == "inner").unwrap();
        assert_eq!(outer.calls.len(), 1);
        assert_eq!(outer.calls[0].callee, Callee::Path("other".into()));
        assert_eq!(inner.calls.len(), 1);
        assert_eq!(inner.calls[0].callee, Callee::Path("target".into()));
    }
}

#[cfg(test)]
mod depth_tests {
    use super::*;

    fn deep_file() -> PythonFile {
        let depth = 200_000;
        let src = format!("x = {}1{}", "(".repeat(depth), ")".repeat(depth));
        PythonFile::parse_str(PathBuf::from("deep.py"), src)
    }

    #[test]
    fn deep_parse_only() {
        let f = deep_file();
        assert!(!f.root_kind().is_empty());
    }

    #[test]
    fn deep_symbols() {
        let f = deep_file();
        let _ = f.symbols();
    }

    #[test]
    fn deep_call_sites() {
        let f = deep_file();
        let _ = f.call_sites();
    }

    #[test]
    fn deep_semantic_model() {
        let f = deep_file();
        let _ = f.semantic_model();
    }

    #[test]
    fn deep_function_graphs() {
        let depth = 20_000;
        let src = format!(
            "def f():\n    x = {}1{}\n",
            "(".repeat(depth),
            ")".repeat(depth)
        );
        let f = PythonFile::parse_str(PathBuf::from("deep_fn.py"), src);
        let _ = cfg::function_graphs(&f);
    }
}
