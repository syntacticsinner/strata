//! JavaScript language frontend.
//!
//! Tier 1 (syntax parsing via tree-sitter), Tier 2 (local semantics:
//! function/class/variable/import/export declarations, comments), and
//! Tier 3-lite (`imports`, `call_sites`, `exports`, and
//! [`crate::js_project::JsProject`] module/import resolution).
//!
//! Covers `.js`, `.jsx`, `.mjs`, and `.cjs` files (the scanner maps them
//! all to [`Language::JavaScript`]). TypeScript syntax is a different
//! grammar and is not covered.
//!
//! # Documented subset
//!
//! - Declarations: `function`/`function*` declarations and expressions,
//!   arrow functions, `class` declarations, `const`/`let`/`var`
//!   declarators, methods and accessors in class bodies and object
//!   literals, labeled statements.
//! - Imports: `import <default>`, `import { a, b as c }`,
//!   `import * as ns`, side-effect `import "m"`, and `export ... from`
//!   re-exports are reported as imports for dependency tracking.
//!   `require()` calls are not modeled as imports here (the project
//!   layer handles them for call-graph bindings).
//! - Calls: `f(...)`, `a.b(...)`, `this.m(...)`, `new C(...)`, and
//!   optional-chaining variants. Dynamic `import()` is not modeled.
//! - Exports: `export <decl>`, `export { a, b as c }`, `export * as ns`,
//!   and `export default` (named or anonymous) are collected as an
//!   exported-name -> local-name map for cross-module resolution.
//!   `module.exports`/`exports.x` CommonJS forms are not modeled.

use std::cell::OnceCell;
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

/// A parsed JavaScript source file. Owns the tree-sitter tree and
/// source text.
pub struct JsFile {
    path: PathBuf,
    source: String,
    tree: Tree,
    // Derived views are memoized: project call-graph resolution calls
    // these accessors repeatedly per file (every import binding,
    // export lookup, and `this.`/class-method check), and each
    // uncached call re-walks the whole tree (roadmap 4.2).
    symbols_cache: OnceCell<Vec<Symbol>>,
    imports_cache: OnceCell<Vec<Import>>,
    local_imports_cache: OnceCell<Vec<Import>>,
    requires_cache: OnceCell<Vec<JsRequire>>,
    exports_cache: OnceCell<Vec<JsExport>>,
    call_sites_cache: OnceCell<Vec<FunctionCalls>>,
}

/// One export binding: `exported` is the name importers see,
/// `local` the name it resolves to inside this module (`"<default>""
/// for anonymous default exports, `"*"` for `export * as ns`
/// namespace re-exports). `source` is the module specifier for
/// `export ... from 'm'` re-exports, `None` for local exports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsExport {
    pub exported: String,
    pub local: String,
    pub source: Option<String>,
}

/// A `require('spec')` binding found in the file (CommonJS subset).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsRequire {
    /// Local name the module or export is bound to.
    pub local: String,
    /// Module specifier as written (`'./mod.js'`).
    pub specifier: String,
    /// `None` binds the whole module namespace (`const m = require(..)`
    /// or a `...rest` destructure); `Some(name)` binds one export
    /// (`const {f} = require(..)`, `const f = require(..).f`).
    pub exported: Option<String>,
}

impl JsFile {
    /// Parse a JavaScript source file from disk.
    pub fn parse(path: &Path) -> io::Result<Self> {
        let source = fs::read_to_string(path)?;
        Ok(Self::parse_str(path.to_path_buf(), source))
    }

    /// Parse in-memory source.
    pub fn parse_str(path: PathBuf, source: String) -> Self {
        let mut parser = Parser::new();
        let language: tree_sitter::Language = tree_sitter_javascript::LANGUAGE.into();
        parser
            .set_language(&language)
            .expect("javascript grammar must load");
        let tree = parser.parse(&source, None).expect("parse must succeed");
        JsFile {
            path,
            source,
            tree,
            symbols_cache: OnceCell::new(),
            imports_cache: OnceCell::new(),
            local_imports_cache: OnceCell::new(),
            requires_cache: OnceCell::new(),
            exports_cache: OnceCell::new(),
            call_sites_cache: OnceCell::new(),
        }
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
        crate::diagnostics::tree_diagnostics(&self.tree, &self.path, &self.source, "javascript")
    }

    /// The syntax tree's root node kind (`program` for JavaScript).
    pub fn root_kind(&self) -> &str {
        self.tree.root_node().kind()
    }

    /// All symbol declarations in the file, in source order (Tier 2).
    ///
    /// `Symbol::container` carries the enclosing scope qualifier —
    /// `Class` for methods, `Class::method` for nested functions —
    /// `::`-joined, matching [`FunctionCalls::container`].
    pub fn symbols(&self) -> Vec<Symbol> {
        self.symbols_cache
            .get_or_init(|| {
                let mut out = Vec::new();
                let mut scopes = Vec::new();
                collect_symbols(
                    self.tree.root_node(),
                    &self.source,
                    &mut scopes,
                    &mut out,
                    &symbol_for_node,
                    &js_scope_name,
                );
                out
            })
            .clone()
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

    /// All static `import`/`export ... from` declarations in the file,
    /// in source order (Tier 2), lowered to the canonical [`Import`]
    /// form. `require()` calls and dynamic `import()` are not covered.
    pub fn imports(&self) -> Vec<Import> {
        self.imports_cache
            .get_or_init(|| self.collect_imports(true))
            .clone()
    }

    /// Only `import` statements — excludes `export ... from` re-export
    /// declarations, which produce no local bindings. Used by the
    /// project layer for module-binding resolution.
    pub fn local_imports(&self) -> Vec<Import> {
        self.local_imports_cache
            .get_or_init(|| self.collect_imports(false))
            .clone()
    }

    fn collect_imports(&self, include_reexports: bool) -> Vec<Import> {
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            match node.kind() {
                "import_statement" => out.push(js_import(&node, &self.source)),
                "export_statement" if include_reexports => {
                    if let Some(imp) = export_from_import(&node, &self.source) {
                        out.push(imp);
                    }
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

    /// `require('spec')` bindings in the file (CommonJS subset):
    /// `const m = require('x')`, `const {a, b: c} = require('x')`,
    /// `const f = require('x').f`, and `...rest` destructures.
    /// `let m; m = require('x')` assignments are not modeled.
    pub fn requires(&self) -> Vec<JsRequire> {
        self.requires_cache
            .get_or_init(|| {
                let mut out = Vec::new();
                let mut stack = vec![self.tree.root_node()];
                while let Some(node) = stack.pop() {
                    if node.kind() == "variable_declarator" {
                        collect_require(&node, &self.source, &mut out);
                    }
                    let mut cursor = node.walk();
                    for child in node.children(&mut cursor) {
                        stack.push(child);
                    }
                }
                out
            })
            .clone()
    }

    /// Export bindings of this module: `exported` name -> `local` name.
    ///
    /// Covers `export <decl>`, `export { a, b as c }`, `export * as ns`,
    /// `export * from`, and `export default`. `export *` (unnamed)
    /// contributes nothing — its re-exported names are unknown
    /// statically. `module.exports`/`exports.x` are not modeled.
    pub fn exports(&self) -> Vec<JsExport> {
        self.exports_cache
            .get_or_init(|| {
                let mut out = Vec::new();
                for stmt in self.program_children() {
                    if stmt.kind() != "export_statement" {
                        continue;
                    }
                    collect_exports(&stmt, &self.source, &mut out);
                }
                out
            })
            .clone()
    }

    /// Direct children of the `program` root.
    fn program_children(&self) -> Vec<Node<'_>> {
        let root = self.tree.root_node();
        let mut cursor = root.walk();
        root.named_children(&mut cursor).collect()
    }

    /// Lower this file into the canonical [`SemanticFile`] semantic
    /// model: symbols, imports, call sites, comments, and derived
    /// documentation.
    pub fn semantic_model(&self) -> SemanticFile {
        let symbols = self.symbols();
        let comments = self.comments();
        let symbol_docs = attached_docs(&symbols, &comments);
        let file_doc = file_doc_text(&comments, is_doc_comment);
        let mut extensions = std::collections::BTreeMap::new();
        extensions.insert(
            "javascript.parse_error".to_string(),
            serde_json::json!(self.has_error()),
        );
        SemanticFile {
            schema_version: SEMANTIC_SCHEMA_VERSION,
            language: Language::JavaScript,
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

    /// Call expressions grouped by enclosing function-like node.
    ///
    /// Every function-like node — `function`/`function*` declarations
    /// and expressions, arrow functions, and `method_definition`s —
    /// gets its own entry. `FunctionCalls::name` is the declared or
    /// inferred binding name (`<anonymous@LINE:COL>` when unnamed);
    /// `container` carries the enclosing class/function qualifier
    /// (`Class` for a method, `Class::method` for a nested function).
    /// Calls inside nested function-likes are attributed to those
    /// functions, not the enclosing one.
    pub fn call_sites(&self) -> Vec<FunctionCalls> {
        self.call_sites_cache
            .get_or_init(|| {
                let mut out = Vec::new();
                let mut scopes = Vec::new();
                collect_functions(
                    self.tree.root_node(),
                    &self.source,
                    &mut scopes,
                    &mut out,
                    &is_function_like,
                    &js_class_scope,
                    &js_callee_for,
                    &js_new_callee_for,
                );
                out
            })
            .clone()
    }
}

/// Whether a comment counts as JavaScript documentation. All comments
/// count (there is no doc-comment marker distinction beyond `/** */`
/// convention).
fn is_doc_comment(_text: &str) -> bool {
    true
}

/// Direct named children of a node.
pub(crate) fn named_children<'a>(node: &Node<'a>) -> Vec<Node<'a>> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return Vec::new();
    }
    node.named_children(&mut node.walk()).collect()
}

pub(crate) fn node_text<'a>(node: &Node, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or("")
}

/// Trimmed source text of a node.
pub(crate) fn node_trimmed<'a>(node: &Node, source: &'a str) -> &'a str {
    node_text(node, source).trim()
}

/// Whether `node` is a function-like node that gets its own
/// `FunctionCalls` entry and CFG graph.
pub(crate) fn is_function_like(kind: &str) -> bool {
    matches!(
        kind,
        "function_declaration"
            | "function_expression"
            | "generator_function_declaration"
            | "generator_function"
            | "arrow_function"
            | "method_definition"
    )
}

/// The declared name of a function-like node, if it has a `name`
/// field. `method_definition` names live in a `name` field holding a
/// `property_identifier`.
pub(crate) fn declared_name<'a>(node: &Node, source: &'a str) -> Option<&'a str> {
    node.child_by_field_name("name")
        .map(|n| node_trimmed(&n, source))
        .filter(|s| !s.is_empty())
}

/// The binding name a function-like node is assigned to: the declared
/// name, else the binding name when the node is the value of a variable
/// declarator or assignment (`const f = () => {}`, `f = function(){}`),
/// an object-literal `pair` value, or a class field initializer.
/// `None` when the function-like is anonymous — the cases
/// [`function_name`] labels `<anonymous@LINE:COL>`/`<default>`.
/// Callers that need to know whether a graph names a real callable
/// (CFG `deferred` marking, AUDIT-DF-005) use this directly rather
/// than inspecting the synthesized display name.
pub(crate) fn binding_name(node: &Node, source: &str) -> Option<String> {
    if let Some(name) = declared_name(node, source) {
        return Some(name.to_string());
    }
    // `const f = () => {}` / `let f = function(){}`: parent chain
    // declarator -> lexical_declaration/variable_declaration.
    let parent = node.parent()?;
    if parent.kind() == "variable_declarator" {
        if let Some(name) = parent.child_by_field_name("name") {
            if name.kind() == "identifier" {
                return Some(node_trimmed(&name, source).to_string());
            }
        }
    }
    if parent.kind() == "assignment_expression" {
        if let Some(left) = parent.child_by_field_name("left") {
            if left.kind() == "identifier" {
                return Some(node_trimmed(&left, source).to_string());
            }
        }
    }
    // Object-literal method value: `{ n: () => {} }` binds `n`.
    if parent.kind() == "pair" {
        if let Some(key) = parent.child_by_field_name("key") {
            return Some(node_trimmed(&key, source).to_string());
        }
    }
    // Class field initializer: `class K { f = () => {} }` binds
    // `f` (`field_definition` in JS, `public_field_definition` in
    // TypeScript).
    if matches!(
        parent.kind(),
        "field_definition" | "public_field_definition"
    ) {
        if let Some(name) = parent
            .child_by_field_name("name")
            .or_else(|| parent.child_by_field_name("property"))
        {
            return Some(node_trimmed(&name, source).to_string());
        }
    }
    None
}

/// Infer a callable name for a function-like node: the [`binding_name`]
/// when the node is bound to a name, else `<default>` for anonymous
/// `export default` function-likes, else `<anonymous@LINE:COL>`.
pub(crate) fn function_name(node: &Node, source: &str) -> String {
    if let Some(name) = binding_name(node, source) {
        return name;
    }
    // `export default function(){}` — anonymous default export.
    if node
        .parent()
        .is_some_and(|p| p.kind() == "export_statement")
    {
        return "<default>".to_string();
    }
    let p = node.start_position();
    format!("<anonymous@{}:{}>", p.row + 1, p.column + 1)
}

/// Parameter list text for a function-like node's signature, or empty.
pub(crate) fn params_signature(node: &Node, source: &str) -> String {
    let params = match node.kind() {
        "method_definition"
        | "function_declaration"
        | "function_expression"
        | "generator_function_declaration"
        | "generator_function" => node.child_by_field_name("parameters"),
        // Arrow functions may have a bare identifier parameter.
        "arrow_function" => node.child_by_field_name("parameters"),
        _ => None,
    };
    match params {
        Some(p) => normalize_ws(node_trimmed(&p, source)),
        None => String::new(),
    }
}

/// Collapse all whitespace runs to single spaces for stable comparison.
pub(crate) fn normalize_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Depth-first collection of symbol declarations with their enclosing
/// scope qualifiers. `symbol_for` maps a node to a [`Symbol`] (or
/// `None`); `scope_name` maps a node to the scope qualifier it
/// contributes to nested symbols. Function-like nodes and named
/// classes push their qualifier before descending, mirroring the
/// scope rules of [`collect_js_functions`].
pub(crate) fn collect_symbols(
    node: Node,
    source: &str,
    scopes: &mut Vec<String>,
    out: &mut Vec<Symbol>,
    symbol_for: &dyn Fn(&Node, &str) -> Option<Symbol>,
    scope_name: &dyn Fn(&Node, &str) -> Option<String>,
) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if let Some(mut sym) = symbol_for(&node, source) {
        sym.container = if scopes.is_empty() {
            None
        } else {
            Some(scopes.join("::"))
        };
        out.push(sym);
    }
    let scope = scope_name(&node, source);
    if let Some(name) = &scope {
        scopes.push(name.clone());
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_symbols(child, source, scopes, out, symbol_for, scope_name);
    }
    if scope.is_some() {
        scopes.pop();
    }
}

/// The scope qualifier a class-like node contributes to nested
/// function-likes: the declared class name, if any.
fn js_class_scope(node: &Node, source: &str) -> Option<String> {
    if node.kind() == "class_declaration" || node.kind() == "class" {
        return declared_name(node, source).map(str::to_string);
    }
    None
}

/// The scope qualifier a node contributes to nested symbols, if any:
/// the inferred name for function-like nodes (same rule as
/// [`function_name`]) and the declared name for classes.
fn js_scope_name(node: &Node, source: &str) -> Option<String> {
    if is_function_like(node.kind()) {
        return Some(function_name(node, source));
    }
    js_class_scope(node, source)
}

/// Build a [`Symbol`] for declaration-like nodes, or `None`.
fn symbol_for_node(node: &Node, source: &str) -> Option<Symbol> {
    let kind = match node.kind() {
        "function_declaration" | "generator_function_declaration" => SymbolKind::Function,
        "function_expression" | "generator_function" | "arrow_function" => {
            // Only named function expressions produce symbols; anonymous
            // ones surface through their binding declarator.
            if declared_name(node, source).is_none() && !bound_by_declarator(node) {
                return None;
            }
            SymbolKind::Function
        }
        "method_definition" => SymbolKind::Function,
        "class_declaration" => SymbolKind::Class,
        "variable_declarator" => {
            // `const f = () => {}` is reported as a Function (via the
            // value's symbol logic is separate); here only non-function
            // bindings become Variable symbols.
            if let Some(value) = node.child_by_field_name("value") {
                if is_function_like(value.kind()) {
                    return None;
                }
            }
            SymbolKind::Variable
        }
        "import_statement" | "export_statement" => {
            // Only re-export statements (`export ... from`) count as
            // use-like symbols alongside imports.
            if node.kind() == "import_statement" || export_from_source(node).is_some() {
                SymbolKind::Use
            } else {
                return None;
            }
        }
        _ => return None,
    };

    let (name, detail) = match kind {
        SymbolKind::Use => {
            let text = node_trimmed(node, source).trim_end_matches(';').to_string();
            (text.clone(), text)
        }
        SymbolKind::Variable => {
            let name_node = node.child_by_field_name("name")?;
            if name_node.kind() != "identifier" {
                return None;
            }
            (node_trimmed(&name_node, source).to_string(), String::new())
        }
        _ => {
            let name = function_name(node, source);
            (name, String::new())
        }
    };

    if name.is_empty() {
        return None;
    }

    let signature = match kind {
        SymbolKind::Function => params_signature(node, source),
        _ => String::new(),
    };

    Some(Symbol {
        attributes: Vec::new(),
        visibility: js_visibility(node),
        name,
        kind,
        range: range_of(node),
        detail,
        container: None,
        signature,
    })
}

/// Whether a function-like node is the `value` of a `variable_declarator`
/// (i.e. it has a nameable binding like `const f = () => {}`).
pub(crate) fn bound_by_declarator(node: &Node) -> bool {
    node.parent()
        .is_some_and(|p| p.kind() == "variable_declarator")
}

/// `"public"` when the declaration sits under an `export_statement`
/// (`export function f`, `export const x`, `export default ...`),
/// else `None` — non-exported script/module members stay unrecorded
/// (see [`Symbol::visibility`]). Climbs only through declaration
/// wrappers so nested declarations inside an exported function do not
/// inherit its visibility. Shared with the TypeScript frontend.
pub(crate) fn js_visibility(node: &Node) -> Option<String> {
    if node.kind() == "export_statement" {
        return Some("public".to_string());
    }
    let mut current = *node;
    loop {
        let parent = current.parent()?;
        match parent.kind() {
            "export_statement" => return Some("public".to_string()),
            "lexical_declaration" | "variable_declarator" | "ambient_declaration" => {
                current = parent
            }
            _ => return None,
        }
    }
}

/// Extract a [`JsExport`] list from an `export_statement` node.
pub(crate) fn collect_exports(node: &Node, source: &str, out: &mut Vec<JsExport>) {
    // `export ... from 'm'` re-exports carry a `source` field.
    let reexport = export_from_source(node).map(|s| unquote(node_trimmed(&s, source)));
    // `export default <decl-or-expr>` carries `declaration`/`value`
    // fields; the `default` keyword is an anonymous token child.
    let is_default = node
        .children(&mut node.walk())
        .any(|c| c.kind() == "default");
    if is_default {
        let local = node
            .child_by_field_name("declaration")
            .and_then(|d| declared_name(&d, source))
            .unwrap_or("<default>")
            .to_string();
        out.push(JsExport {
            exported: "default".to_string(),
            local,
            source: None,
        });
        return;
    }

    // `export function f` / `export class C` / `export const x = ..`:
    // the declaration sits in the `declaration` field.
    if let Some(decl) = node.child_by_field_name("declaration") {
        match decl.kind() {
            "function_declaration" | "generator_function_declaration" | "class_declaration" => {
                if let Some(name) = declared_name(&decl, source) {
                    out.push(JsExport {
                        exported: name.to_string(),
                        local: name.to_string(),
                        source: None,
                    });
                }
            }
            "lexical_declaration" | "variable_declaration" => {
                let mut dc = decl.walk();
                for d in decl.named_children(&mut dc) {
                    if d.kind() != "variable_declarator" {
                        continue;
                    }
                    if let Some(name) = d.child_by_field_name("name") {
                        if name.kind() == "identifier" {
                            let n = node_trimmed(&name, source).to_string();
                            out.push(JsExport {
                                exported: n.clone(),
                                local: n,
                                source: None,
                            });
                        }
                    }
                }
            }
            _ => {}
        }
        return;
    }

    for child in named_children(node) {
        match child.kind() {
            "export_clause" => {
                // `export { a, b as c }`: specifier `name` is the local
                // binding, `alias` (after `as`) the exported name.
                for spec in named_children(&child) {
                    if spec.kind() != "export_specifier" {
                        continue;
                    }
                    let local = spec
                        .child_by_field_name("name")
                        .map(|n| export_name_text(&n, source))
                        .unwrap_or_default();
                    let exported = spec
                        .child_by_field_name("alias")
                        .map(|n| export_name_text(&n, source))
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| local.clone());
                    if !local.is_empty() && !exported.is_empty() {
                        out.push(JsExport {
                            exported,
                            local,
                            source: reexport.clone(),
                        });
                    }
                }
            }
            "namespace_export" => {
                // `export * as ns from 'm'` — re-export the whole module
                // namespace under `ns`; `local` is the "*" marker.
                if let Some(name) = named_children(&child)
                    .into_iter()
                    .find(|c| c.kind() == "identifier" || c.kind() == "string")
                {
                    let n = export_name_text(&name, source);
                    out.push(JsExport {
                        exported: n,
                        local: "*".to_string(),
                        source: reexport.clone(),
                    });
                }
            }
            _ => {}
        }
    }
}

/// Text of a `_module_export_name` node (identifier, string, or the
/// `default` keyword).
pub(crate) fn export_name_text(node: &Node, source: &str) -> String {
    if node.kind() == "string" {
        unquote(node_trimmed(node, source))
    } else {
        node_trimmed(node, source).to_string()
    }
}

/// The `source` string of an `export ... from 'm'` statement, if any.
pub(crate) fn export_from_source<'tree>(node: &Node<'tree>) -> Option<Node<'tree>> {
    if node.kind() != "export_statement" {
        return None;
    }
    // `export ... from 'm'` has a `source` field; plain `export {}` does not.
    node.child_by_field_name("source")
}

/// Build an [`Import`] from an `import_statement` node:
/// `import d, {a as b, c} from 'm'`, `import * as ns from 'm'`,
/// `import 'm'`.
pub(crate) fn js_import(node: &Node, source: &str) -> Import {
    let module = node
        .child_by_field_name("source")
        .map(|s| unquote(node_trimmed(&s, source)))
        .unwrap_or_default();

    let mut names = Vec::new();
    let mut wildcard = false;
    let mut alias = None;

    // Walk the import clause children (everything before `from`).
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() != "import_clause" {
            continue;
        }
        let mut cc = child.walk();
        for part in child.named_children(&mut cc) {
            match part.kind() {
                "namespace_import" => {
                    wildcard = true;
                    if let Some(id) = named_children(&part)
                        .into_iter()
                        .find(|c| c.kind() == "identifier")
                    {
                        let bound = node_trimmed(&id, source).to_string();
                        names.push(ImportedName {
                            name: "*".to_string(),
                            alias: Some(bound),
                        });
                        alias = None;
                    }
                }
                "named_imports" => {
                    for spec in named_children(&part) {
                        if spec.kind() != "import_specifier" {
                            continue;
                        }
                        let exported = spec
                            .child_by_field_name("name")
                            .map(|n| node_trimmed(&n, source).to_string())
                            .unwrap_or_default();
                        let local = spec
                            .child_by_field_name("alias")
                            .map(|a| node_trimmed(&a, source).to_string())
                            .unwrap_or_else(|| exported.clone());
                        if exported.is_empty() {
                            continue;
                        }
                        names.push(ImportedName {
                            name: exported.clone(),
                            alias: if local != exported { Some(local) } else { None },
                        });
                    }
                }
                "identifier" => {
                    // Default import binding.
                    names.push(ImportedName {
                        name: "default".to_string(),
                        alias: Some(node_trimmed(&part, source).to_string()),
                    });
                }
                _ => {}
            }
        }
    }

    Import {
        module,
        alias,
        names,
        level: 0,
        wildcard,
        range: range_of(node),
    }
}

/// Build an [`Import`] from an `export ... from 'm'` statement:
/// `export { a, b as c } from 'm'`, `export * from 'm'`,
/// `export * as ns from 'm'`. Returns `None` for plain `export {}`.
pub(crate) fn export_from_import(node: &Node, source: &str) -> Option<Import> {
    let src = export_from_source(node)?;
    let module = unquote(node_trimmed(&src, source));

    let mut names = Vec::new();
    let mut wildcard = node.children(&mut node.walk()).any(|c| c.kind() == "*");
    let mut alias = None;

    for child in named_children(node) {
        match child.kind() {
            "export_clause" => {
                for spec in named_children(&child) {
                    if spec.kind() != "export_specifier" {
                        continue;
                    }
                    // `export { a as b } from 'm'`: `name` is the name
                    // in the source module, `alias` the re-exported
                    // name.
                    let imported = spec
                        .child_by_field_name("name")
                        .map(|n| node_trimmed(&n, source).to_string())
                        .unwrap_or_default();
                    let exported = spec
                        .child_by_field_name("alias")
                        .map(|n| node_trimmed(&n, source).to_string())
                        .unwrap_or_else(|| imported.clone());
                    if !imported.is_empty() {
                        names.push(ImportedName {
                            alias: if exported != imported {
                                Some(exported)
                            } else {
                                None
                            },
                            name: imported,
                        });
                    }
                }
            }
            "*" => {
                wildcard = true;
            }
            "namespace_export" => {
                wildcard = true;
                if let Some(id) = named_children(&child)
                    .into_iter()
                    .find(|c| c.kind() == "identifier")
                {
                    alias = Some(node_trimmed(&id, source).to_string());
                }
            }
            _ => {}
        }
    }

    Some(Import {
        module,
        alias,
        names,
        level: 0,
        wildcard,
        range: range_of(node),
    })
}

/// Strip surrounding quotes from a module specifier string node.
pub(crate) fn unquote(text: &str) -> String {
    text.trim()
        .trim_start_matches('"')
        .trim_start_matches('\'')
        .trim_end_matches('"')
        .trim_end_matches('\'')
        .to_string()
}

/// The module specifier of a `require('spec')` call expression, or
/// `None` when the node is not a single-string-argument `require`.
pub(crate) fn require_specifier(node: &Node, source: &str) -> Option<String> {
    if node.kind() != "call_expression" {
        return None;
    }
    let f = node.child_by_field_name("function")?;
    if f.kind() != "identifier" || node_trimmed(&f, source) != "require" {
        return None;
    }
    let args = node.child_by_field_name("arguments")?;
    let children = named_children(&args);
    if children.len() != 1 || children[0].kind() != "string" {
        return None;
    }
    Some(unquote(node_trimmed(&children[0], source)))
}

/// Collect `require()` bindings from one `variable_declarator`:
/// `const m = require('x')`, `const {a, b: c} = require('x')`,
/// `const f = require('x').f`.
pub(crate) fn collect_require(decl: &Node, source: &str, out: &mut Vec<JsRequire>) {
    let Some(value) = decl.child_by_field_name("value") else {
        return;
    };
    let Some(name) = decl.child_by_field_name("name") else {
        return;
    };
    // Classify the initializer: whole-module `require('x')` or a single
    // named export `require('x').name`.
    let (specifier, member) = match require_shape(&value, source) {
        Some(v) => v,
        None => return,
    };
    let push = |local: String, exported: Option<String>, out: &mut Vec<JsRequire>| {
        out.push(JsRequire {
            local,
            specifier: specifier.clone(),
            exported: exported.or_else(|| member.clone()),
        });
    };
    match name.kind() {
        "identifier" => push(node_trimmed(&name, source).to_string(), None, out),
        // `const {a, b: c} = require('x')` — only for the plain
        // whole-module form; `require('x').y` destructures are skipped.
        "object_pattern" if member.is_none() => {
            for (local, exported) in object_pattern_bindings(&name, source) {
                push(local, exported, out);
            }
        }
        _ => {}
    }
}

/// Classify a `require` initializer into `(specifier, member)` where
/// `member` is `Some(name)` for `require('x').name` and `None` for a
/// plain `require('x')`.
pub(crate) fn require_shape(node: &Node, source: &str) -> Option<(String, Option<String>)> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    match node.kind() {
        "call_expression" => require_specifier(node, source).map(|s| (s, None)),
        "member_expression" => {
            let obj = node.child_by_field_name("object")?;
            let prop = node.child_by_field_name("property")?;
            require_specifier(&obj, source)
                .map(|s| (s, Some(node_trimmed(&prop, source).to_string())))
        }
        "parenthesized_expression" => named_children(node)
            .into_iter()
            .next()
            .and_then(|inner| require_shape(&inner, source)),
        _ => None,
    }
}

/// `(local, exported)` pairs bound by an `object_pattern` in a
/// `require()` destructure. `exported` is `None` for `...rest`
/// (approximated as a namespace binding).
pub(crate) fn object_pattern_bindings(pat: &Node, source: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    for child in named_children(pat) {
        match child.kind() {
            "shorthand_property_identifier_pattern" => {
                let n = node_trimmed(&child, source).to_string();
                out.push((n.clone(), Some(n)));
            }
            "pair_pattern" => {
                let Some(key) = child.child_by_field_name("key") else {
                    continue;
                };
                if key.kind() == "computed_property_name" {
                    continue;
                }
                let exported = export_name_text(&key, source);
                let Some(value) = child.child_by_field_name("value") else {
                    continue;
                };
                match value.kind() {
                    "identifier" => {
                        out.push((node_trimmed(&value, source).to_string(), Some(exported)));
                    }
                    "assignment_pattern" => {
                        if let Some(left) = value.child_by_field_name("left") {
                            if left.kind() == "identifier" {
                                out.push((node_trimmed(&left, source).to_string(), Some(exported)));
                            }
                        }
                    }
                    _ => {}
                }
            }
            "object_assignment_pattern" => {
                // `{a = d}` — shorthand with a default.
                if let Some(left) = child.child_by_field_name("left") {
                    if left.kind() == "shorthand_property_identifier_pattern" {
                        let n = node_trimmed(&left, source).to_string();
                        out.push((n.clone(), Some(n)));
                    }
                }
            }
            "rest_pattern" => {
                for inner in named_children(&child) {
                    if inner.kind() == "identifier" {
                        out.push((node_trimmed(&inner, source).to_string(), None));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Recursive walk collecting function-like nodes with their enclosing
/// scope qualifiers. `is_fn` selects which node kinds get their own
/// `FunctionCalls` entry; `scope_name` maps container nodes (classes,
/// namespaces) to the qualifier nested functions inherit. Nested
/// definitions are visited with an extended scope stack; calls are
/// collected per function by [`collect_calls`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn collect_functions(
    node: Node,
    source: &str,
    scopes: &mut Vec<String>,
    out: &mut Vec<FunctionCalls>,
    is_fn: &dyn Fn(&str) -> bool,
    scope_name: &dyn Fn(&Node, &str) -> Option<String>,
    callee_for: &dyn Fn(&Node, &str) -> Option<Callee>,
    new_callee_for: &dyn Fn(&Node, &str) -> Option<Callee>,
) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if is_fn(node.kind()) {
        let name = function_name(&node, source);
        let container = if scopes.is_empty() {
            None
        } else {
            Some(scopes.join("::"))
        };
        // The body of a function-like node: `body` field for most,
        // expression body for arrows.
        let mut calls = Vec::new();
        if let Some(body) = function_body(&node) {
            collect_calls(body, source, &mut calls, is_fn, callee_for, new_callee_for);
        }
        out.push(FunctionCalls {
            name: name.clone(),
            container,
            range: range_of(&node),
            calls,
        });
        scopes.push(name);
        // Recurse into all children to find nested function-likes;
        // calls inside them were already skipped by collect_calls.
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            collect_functions(
                child,
                source,
                scopes,
                out,
                is_fn,
                scope_name,
                callee_for,
                new_callee_for,
            );
        }
        scopes.pop();
        return;
    }
    if let Some(name) = scope_name(&node, source) {
        scopes.push(name);
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            collect_functions(
                child,
                source,
                scopes,
                out,
                is_fn,
                scope_name,
                callee_for,
                new_callee_for,
            );
        }
        scopes.pop();
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_functions(
            child,
            source,
            scopes,
            out,
            is_fn,
            scope_name,
            callee_for,
            new_callee_for,
        );
    }
}

/// The `body` node of a function-like node (statement_block for most,
/// any expression for concise-body arrows).
pub(crate) fn function_body<'a>(node: &Node<'a>) -> Option<Node<'a>> {
    node.child_by_field_name("body")
}

/// Depth-first collection of `call_expression`/`new_expression` nodes.
/// Nested function-like nodes (per `is_fn`) are skipped — they
/// produce their own `FunctionCalls` entries. `callee_for` and
/// `new_callee_for` extract callees from call/new expression nodes.
pub(crate) fn collect_calls(
    node: Node,
    source: &str,
    out: &mut Vec<CallSite>,
    is_fn: &dyn Fn(&str) -> bool,
    callee_for: &dyn Fn(&Node, &str) -> Option<Callee>,
    new_callee_for: &dyn Fn(&Node, &str) -> Option<Callee>,
) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "call_expression" => {
            if let Some(callee) = callee_for(&node, source) {
                out.push(CallSite {
                    callee,
                    range: range_of(&node),
                });
            }
        }
        "new_expression" => {
            if let Some(callee) = new_callee_for(&node, source) {
                out.push(CallSite {
                    callee,
                    range: range_of(&node),
                });
            }
        }
        _ => {}
    }
    if is_fn(node.kind()) {
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_calls(child, source, out, is_fn, callee_for, new_callee_for);
    }
}

/// Callee of a `call_expression`: the `function` field.
pub(crate) fn js_callee_for(call: &Node, source: &str) -> Option<Callee> {
    let f = call.child_by_field_name("function")?;
    callee_for_expr(&f, source)
}

/// Callee extracted from a call's `function` expression node.
/// Shared with the TypeScript frontend, which unwraps TS-specific
/// expression nodes (`x!`, `x as T`, `f<T>`) before delegating.
pub(crate) fn callee_for_expr(f: &Node, source: &str) -> Option<Callee> {
    match f.kind() {
        "identifier" => {
            let text = node_trimmed(f, source);
            if text.is_empty() {
                None
            } else {
                Some(Callee::Path(text.to_string()))
            }
        }
        "member_expression" | "subscript_expression" => {
            // `a.b(...)`, `this.m(...)`, `a.b.c(...)`: receiver is the
            // object text, name the final property. Subscripts use the
            // full text as the method name approximation.
            if let Some(object) = f.child_by_field_name("object") {
                let receiver = member_text(&object, source);
                let name = f
                    .child_by_field_name("property")
                    .map(|p| node_trimmed(&p, source).to_string())
                    .unwrap_or_default();
                if receiver.is_empty() || name.is_empty() {
                    return None;
                }
                return Some(Callee::Method { receiver, name });
            }
            None
        }
        _ => {
            // Parenthesized/other callee shapes: use trimmed text when
            // it looks like a plain identifier path.
            let text = node_trimmed(f, source);
            if text.is_empty() || text.contains(char::is_whitespace) {
                None
            } else {
                Some(Callee::Path(text.to_string()))
            }
        }
    }
}

/// Callee of a `new_expression`: recorded as `new <name>` so it never
/// resolves to a plain function entity (constructors are unresolved).
pub(crate) fn js_new_callee_for(new_expr: &Node, source: &str) -> Option<Callee> {
    let ctor = new_expr.child_by_field_name("constructor")?;
    new_callee_for_ctor(&ctor, source)
}

/// Callee of a `new` expression from its `constructor` node.
/// Shared with the TypeScript frontend (see [`callee_for_expr`]).
pub(crate) fn new_callee_for_ctor(ctor: &Node, source: &str) -> Option<Callee> {
    let text = match ctor.kind() {
        "identifier" => node_trimmed(ctor, source).to_string(),
        "member_expression" => member_text(ctor, source),
        _ => String::new(),
    };
    if text.is_empty() {
        None
    } else {
        Some(Callee::Path(format!("new {text}")))
    }
}

/// Dotted text of an expression node for receiver positions
/// (`a.b.c`, `this`, `ns.obj`).
pub(crate) fn member_text(node: &Node, source: &str) -> String {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return String::new();
    }
    match node.kind() {
        "identifier" | "this" | "super" => node_trimmed(node, source).to_string(),
        "member_expression" => {
            let obj = node
                .child_by_field_name("object")
                .map(|o| member_text(&o, source))
                .unwrap_or_default();
            let prop = node
                .child_by_field_name("property")
                .map(|p| node_trimmed(&p, source).to_string())
                .unwrap_or_default();
            if obj.is_empty() || prop.is_empty() {
                String::new()
            } else {
                format!("{obj}.{prop}")
            }
        }
        "parenthesized_expression" => node
            .named_children(&mut node.walk())
            .next()
            .map(|c| member_text(&c, source))
            .unwrap_or_default(),
        // TypeScript wrapper expressions: unwrap to the inner
        // expression (`a!.b`, `(a as T).b`, `a satisfies T`).
        "non_null_expression" | "as_expression" | "satisfies_expression" => node
            .named_children(&mut node.walk())
            .next()
            .map(|c| member_text(&c, source))
            .unwrap_or_default(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn parse_str(src: &str) -> JsFile {
        JsFile::parse_str(PathBuf::from("t.js"), src.to_string())
    }

    #[test]
    fn parses_symbols_comments_imports() {
        let f = parse_str(
            "// file doc\nimport def, { a as b, c } from './mod.js';\n\
             /** docs */\nfunction foo(x, y) { return x + y; }\n\
             class K {\n  bar() { return 1; }\n}\n\
             const g = (n) => n * 2;\n",
        );
        assert!(!f.has_error());
        let syms = f.symbols();
        let names: Vec<&str> = syms.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"foo"));
        assert!(names.contains(&"K"));
        assert!(names.contains(&"bar"));
        assert!(names.contains(&"g"));
        // `bar` is a method contained by class `K`; `foo`/`g` are
        // file-scope.
        let bar = syms.iter().find(|s| s.name == "bar").unwrap();
        assert_eq!(bar.container.as_deref(), Some("K"));
        assert_eq!(bar.qualified_name(), "K::bar");
        assert!(syms
            .iter()
            .find(|s| s.name == "foo")
            .unwrap()
            .container
            .is_none());
        assert!(syms
            .iter()
            .find(|s| s.name == "g")
            .unwrap()
            .container
            .is_none());
        assert!(names.contains(&"import def, { a as b, c } from './mod.js'"));

        let imports = f.imports();
        assert_eq!(imports.len(), 1);
        assert_eq!(imports[0].module, "./mod.js");
        assert!(imports[0]
            .names
            .iter()
            .any(|n| n.name == "default" && n.alias.as_deref() == Some("def")));
        assert!(imports[0]
            .names
            .iter()
            .any(|n| n.name == "a" && n.alias.as_deref() == Some("b")));
        assert!(imports[0].names.iter().any(|n| n.name == "c"));
    }

    #[test]
    fn call_sites_group_by_function() {
        let f = parse_str(
            "function foo() {\n  bar(1);\n  obj.baz(2);\n  this.m();\n}\n\
             class K {\n  m() { helper(); }\n}\n",
        );
        let calls = f.call_sites();
        let foo = calls.iter().find(|c| c.name == "foo").unwrap();
        assert_eq!(foo.calls.len(), 3);
        assert!(matches!(&foo.calls[0].callee, Callee::Path(p) if p == "bar"));
        assert!(matches!(
            &foo.calls[1].callee,
            Callee::Method { receiver, name } if receiver == "obj" && name == "baz"
        ));
        assert!(matches!(
            &foo.calls[2].callee,
            Callee::Method { receiver, name } if receiver == "this" && name == "m"
        ));
        let m = calls.iter().find(|c| c.name == "m").unwrap();
        assert_eq!(m.container.as_deref(), Some("K"));
        assert!(matches!(&m.calls[0].callee, Callee::Path(p) if p == "helper"));
    }

    #[test]
    fn exports_collected() {
        let f = parse_str(
            "export function pub() {}\n\
             const hidden = 1;\n\
             export { hidden as shown };\n\
             export default function main() {}\n",
        );
        let ex = f.exports();
        assert!(ex.iter().any(|e| e.exported == "pub" && e.local == "pub"));
        assert!(ex
            .iter()
            .any(|e| e.exported == "shown" && e.local == "hidden"));
        assert!(ex
            .iter()
            .any(|e| e.exported == "default" && e.local == "main"));
    }

    #[test]
    fn export_from_reported_as_import() {
        let f = parse_str("export { a as b } from './other.js';\nexport * from './all.js';\n");
        let imports = f.imports();
        assert_eq!(imports.len(), 2);
        assert_eq!(imports[0].module, "./other.js");
        assert!(imports[0]
            .names
            .iter()
            .any(|n| n.name == "a" && n.alias.as_deref() == Some("b")));
        assert_eq!(imports[1].module, "./all.js");
        assert!(imports[1].wildcard);
    }

    #[test]
    fn semantic_model_has_language() {
        let f = parse_str("function f() {}\n");
        let sf = f.semantic_model();
        assert_eq!(sf.language, Language::JavaScript);
        assert_eq!(sf.symbols.len(), 1);
    }

    #[test]
    fn visibility_marks_exports() {
        let f = parse_str("export function f() {}\nfunction g() {}\nexport const x = 1;\n");
        let vis_of = |name: &str| {
            f.symbols()
                .iter()
                .find(|s| s.name == name)
                .unwrap_or_else(|| panic!("{name}"))
                .visibility
                .clone()
        };
        assert_eq!(vis_of("f").as_deref(), Some("public"));
        assert_eq!(vis_of("x").as_deref(), Some("public"));
        assert_eq!(vis_of("g"), None);
    }
}

#[cfg(test)]
mod depth_tests {
    use super::*;
    use std::path::PathBuf;

    const DEPTH: usize = 20_000;

    fn deep_file() -> JsFile {
        let mut src = String::from("function f() { return ");
        src.push_str(&"(".repeat(DEPTH));
        src.push('1');
        src.push_str(&")".repeat(DEPTH));
        src.push_str("; }");
        JsFile::parse_str(PathBuf::from("deep.js"), src)
    }

    #[test]
    fn deep_semantic_entry_points() {
        let f = deep_file();
        let _ = f.symbols();
        let _ = f.call_sites();
        let _ = f.semantic_model();
        let _ = cfg::function_graphs(&f);
    }
}
