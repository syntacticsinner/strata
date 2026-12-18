//! TypeScript/TSX language frontend (roadmap 2C first slice).
//!
//! Tier 1 (syntax parsing via tree-sitter-typescript), Tier 2 (local
//! semantics: function/class/interface/enum/type-alias/namespace/
//! variable/import/export declarations, comments), and the canonical
//! [`SemanticFile`] lowering shared with the other frontends.
//!
//! Covers `.ts`, `.tsx`, `.mts`, and `.cts` files (the scanner maps
//! them all to [`Language::TypeScript`]). `.tsx` files parse with the
//! TSX grammar; everything else uses the TypeScript grammar.
//!
//! The node-level extraction reuses the JavaScript frontend's
//! [`crate::js`] helpers — the TypeScript grammar extends the
//! JavaScript grammar, so `function`/`class`/`import`/`call` node
//! shapes are shared — plus TypeScript-specific handling for
//! `interface`/`enum`/`type`/`namespace`/`declare`/`abstract`
//! declarations, `import x = require('m')` import-equals, and
//! expression wrappers (`x!`, `x as T`, `x satisfies T`, `f<T>`).
//!
//! # Documented subset
//!
//! - Declarations: everything the JavaScript frontend covers, plus
//!   `interface`, `enum`, `type` aliases, `namespace`/`module`
//!   (`internal_module`), `abstract class`, `declare` ambient
//!   declarations, function/method signatures (overloads, interface
//!   methods), and class field/property signatures.
//! - Imports: `import type` variants count as imports; `import x =
//!   require('m')` (import-require clause) is recorded as a
//!   whole-module binding. `import x = A.B` entity aliases are not
//!   modeled.
//! - Calls: same shapes as JavaScript plus unwrapping of `x!`,
//!   `as`/`satisfies`/type-assertion expressions, and instantiation
//!   expressions around callees.
//! - Not modeled: decorators' call sites are not attributed (they sit
//!   outside function bodies), JSX-specific semantics beyond parsing,
//!   `export = x` assignments, and `import()` type queries.

use std::cell::OnceCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use strata_core::scan::Language;
use strata_core::semantic_model::{attached_docs, file_doc_text, SEMANTIC_SCHEMA_VERSION};
use tree_sitter::{Node, Parser, Tree};

use crate::js::{
    self, callee_for_expr, collect_functions, collect_require, collect_symbols, declared_name,
    export_from_import, export_from_source, function_name, js_import, named_children,
    new_callee_for_ctor, node_trimmed, normalize_ws, params_signature, unquote, JsExport,
    JsRequire,
};
use crate::model::{
    range_of, Callee, Comment, FunctionCalls, Import, ImportedName, SemanticFile, Symbol,
    SymbolKind, Tier,
};

use crate::depth::DepthGuard;

pub mod cfg;

/// Highest frontend tier this module currently supports.
pub const SUPPORTED_TIER: Tier = Tier::Two;

/// A parsed TypeScript/TSX source file. Owns the tree-sitter tree and
/// source text.
pub struct TsFile {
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

impl TsFile {
    /// Parse a TypeScript source file from disk. The `.tsx` extension
    /// selects the TSX grammar; all other extensions use the
    /// TypeScript grammar.
    pub fn parse(path: &Path) -> io::Result<Self> {
        let source = fs::read_to_string(path)?;
        Ok(Self::parse_str(path.to_path_buf(), source))
    }

    /// Parse in-memory source. The path's extension selects the
    /// grammar (`.tsx` -> TSX, otherwise TypeScript).
    pub fn parse_str(path: PathBuf, source: String) -> Self {
        let mut parser = Parser::new();
        let language: tree_sitter::Language = if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("tsx"))
        {
            tree_sitter_typescript::LANGUAGE_TSX.into()
        } else {
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
        };
        parser
            .set_language(&language)
            .expect("typescript grammar must load");
        let tree = parser.parse(&source, None).expect("parse must succeed");
        TsFile {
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
        crate::diagnostics::tree_diagnostics(&self.tree, &self.path, &self.source, "typescript")
    }

    /// The syntax tree's root node kind (`program` for TypeScript).
    pub fn root_kind(&self) -> &str {
        self.tree.root_node().kind()
    }

    /// All symbol declarations in the file, in source order (Tier 2).
    ///
    /// `Symbol::container` carries the enclosing scope qualifier —
    /// `Class`/`Interface`/`namespace` for members, `::`-joined —
    /// matching [`FunctionCalls::container`].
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
                    &ts_symbol_for_node,
                    &ts_scope_name,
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

    /// All static `import`/`export ... from`/import-equals
    /// declarations in the file, in source order (Tier 2), lowered to
    /// the canonical [`Import`] form. `require()` calls and dynamic
    /// `import()` are not covered.
    pub fn imports(&self) -> Vec<Import> {
        self.imports_cache
            .get_or_init(|| self.collect_imports(true))
            .clone()
    }

    /// Only `import` statements — excludes `export ... from`
    /// re-export declarations, which produce no local bindings. Used
    /// by the project layer for module-binding resolution.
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
                "import_statement" => {
                    if let Some(imp) = import_equals(&node, &self.source) {
                        out.push(imp);
                    } else {
                        out.push(js_import(&node, &self.source));
                    }
                }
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

    /// `require('spec')` bindings in the file (CommonJS subset), same
    /// rules as the JavaScript frontend.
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

    /// Export bindings of this module (same rules as the JavaScript
    /// frontend). `export = x` assignments are not modeled.
    pub fn exports(&self) -> Vec<JsExport> {
        self.exports_cache
            .get_or_init(|| {
                let mut out = Vec::new();
                for stmt in self.program_children() {
                    if stmt.kind() != "export_statement" {
                        continue;
                    }
                    // `export = x` has no `declaration`/`source`/export_clause;
                    // skip it (documented limitation).
                    if is_export_assignment(&stmt, &self.source) {
                        continue;
                    }
                    js::collect_exports(&stmt, &self.source, &mut out);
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
            "typescript.parse_error".to_string(),
            serde_json::json!(self.has_error()),
        );
        SemanticFile {
            schema_version: SEMANTIC_SCHEMA_VERSION,
            language: Language::TypeScript,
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
    /// Same rules as the JavaScript frontend: every function-like node
    /// gets its own entry; calls inside nested function-likes are
    /// attributed to those functions.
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
                    &ts_scope_name,
                    &ts_callee_for,
                    &ts_new_callee_for,
                );
                out
            })
            .clone()
    }
}

/// Whether a comment counts as TypeScript documentation. All comments
/// count (same convention as JavaScript).
fn is_doc_comment(_text: &str) -> bool {
    true
}

fn node_text<'a>(node: &Node, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or("")
}

/// Node kinds that get their own `FunctionCalls` entry. Identical to
/// the JavaScript set — TypeScript adds no additional body-bearing
/// function forms (signatures and ambient declarations have no body).
fn is_function_like(kind: &str) -> bool {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return false;
    }
    js::is_function_like(kind)
}

/// The scope qualifier a node contributes to nested symbols and
/// function-likes: function-like names, class/interface/namespace
/// names.
fn ts_scope_name(node: &Node, source: &str) -> Option<String> {
    if is_function_like(node.kind()) {
        return Some(function_name(node, source));
    }
    match node.kind() {
        "class_declaration" | "abstract_class_declaration" | "class" | "interface_declaration" => {
            declared_name(node, source).map(str::to_string)
        }
        "internal_module" | "module" => ts_module_name(node, source),
        _ => None,
    }
}

/// The name of a `namespace`/`module` (`internal_module`) node: its
/// `name` field may be an identifier, `nested_identifier` (`A.B`), or
/// a string literal (`declare module "x"`).
fn ts_module_name(node: &Node, source: &str) -> Option<String> {
    let name = node.child_by_field_name("name")?;
    let text = node_trimmed(&name, source);
    if text.is_empty() {
        return None;
    }
    Some(if name.kind() == "string" {
        unquote(text)
    } else {
        text.to_string()
    })
}

/// Build a [`Symbol`] for declaration-like nodes, or `None`.
fn ts_symbol_for_node(node: &Node, source: &str) -> Option<Symbol> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    let kind = match node.kind() {
        "function_declaration" | "generator_function_declaration" => SymbolKind::Function,
        "function_expression" | "generator_function" | "arrow_function" => {
            // Only named function expressions produce symbols; anonymous
            // ones surface through their binding declarator.
            if declared_name(node, source).is_none() && !js::bound_by_declarator(node) {
                return None;
            }
            SymbolKind::Function
        }
        "method_definition"
        | "method_signature"
        | "abstract_method_signature"
        | "function_signature" => SymbolKind::Function,
        "class_declaration" | "abstract_class_declaration" | "class" | "interface_declaration" => {
            SymbolKind::Class
        }
        "enum_declaration" => SymbolKind::Enum,
        "type_alias_declaration" => SymbolKind::TypeAlias,
        "internal_module" | "module" => SymbolKind::Module,
        "property_signature" | "public_field_definition" => SymbolKind::Variable,
        "ambient_declaration" => {
            // `declare function f()`, `declare const x`, etc.: delegate
            // to the inner declaration.
            for child in named_children(node) {
                if let Some(sym) = ts_symbol_for_node(&child, source) {
                    return Some(sym);
                }
            }
            return None;
        }
        "variable_declarator" => {
            // `const f = () => {}` is reported as a Function; here only
            // non-function bindings become Variable symbols.
            if let Some(value) = node.child_by_field_name("value") {
                if is_function_like(value.kind()) {
                    return None;
                }
            }
            SymbolKind::Variable
        }
        "import_statement" | "export_statement" => {
            // Only re-export statements (`export ... from`) and
            // import-equals clauses count as use-like symbols
            // alongside imports.
            if node.kind() == "import_statement"
                || export_from_source(node).is_some()
                || import_equals(node, source).is_some()
            {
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
        SymbolKind::Variable | SymbolKind::Module => {
            // `name` field covers identifiers, property identifiers,
            // type identifiers, and nested identifiers.
            let name_node = node.child_by_field_name("name")?;
            let text = node_trimmed(&name_node, source);
            let name = if name_node.kind() == "string" {
                unquote(text)
            } else {
                text.to_string()
            };
            (name, String::new())
        }
        _ => {
            let name = ts_declared_or_function_name(node, source);
            (name, String::new())
        }
    };

    if name.is_empty() {
        return None;
    }

    let signature = match kind {
        SymbolKind::Function => ts_params_signature(node, source),
        _ => String::new(),
    };

    Some(Symbol {
        attributes: Vec::new(),
        visibility: ts_visibility(node, source),
        name,
        kind,
        range: range_of(node),
        detail,
        container: None,
        signature,
    })
}

/// TypeScript visibility: an explicit accessibility modifier on the
/// declaration itself (`public`/`private`/`protected` — keyword
/// tokens or an `accessibility_modifier` wrapper) wins over module
/// export visibility; otherwise defers to the shared JS `export`
/// climb. Non-exported, unmodified declarations stay `None`.
fn ts_visibility(node: &Node, source: &str) -> Option<String> {
    let mut candidates: Vec<Node> = Vec::new();
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "modifiers" {
            candidates.extend(child.children(&mut child.walk()).collect::<Vec<_>>());
        } else {
            candidates.push(child);
        }
    }
    for child in candidates {
        let v = match child.kind() {
            "public" => Some("public"),
            "private" => Some("private"),
            "protected" => Some("protected"),
            "accessibility_modifier" => match node_trimmed(&child, source).trim() {
                "public" => Some("public"),
                "private" => Some("private"),
                "protected" => Some("protected"),
                _ => None,
            },
            _ => None,
        };
        if let Some(v) = v {
            return Some(v.to_string());
        }
    }
    js::js_visibility(node)
}

/// Declared name for TypeScript declaration nodes: the `name` field
/// text, or the inferred binding name for function-likes (same rule
/// as the JavaScript frontend).
fn ts_declared_or_function_name(node: &Node, source: &str) -> String {
    if is_function_like(node.kind())
        || matches!(
            node.kind(),
            "method_signature" | "abstract_method_signature" | "function_signature"
        )
    {
        return function_name(node, source);
    }
    node.child_by_field_name("name")
        .map(|n| {
            let text = node_trimmed(&n, source);
            if n.kind() == "string" {
                unquote(text)
            } else {
                text.to_string()
            }
        })
        .unwrap_or_default()
}

/// Parameter list text for a TypeScript function-like node's
/// signature: any node with a `parameters` field.
fn ts_params_signature(node: &Node, source: &str) -> String {
    match node.child_by_field_name("parameters") {
        Some(p) => normalize_ws(node_trimmed(&p, source)),
        None => params_signature(node, source),
    }
}

/// Whether an `export_statement` is a TypeScript `export = x`
/// assignment (no `declaration`/`source`/export-clause children; the
/// statement text starts with `export =`).
fn is_export_assignment(node: &Node, source: &str) -> bool {
    node.kind() == "export_statement" && node_trimmed(node, source).starts_with("export =")
}

/// Build an [`Import`] from an `import x = require('m')` statement
/// (TypeScript import-equals with a require clause). Returns `None`
/// for other import forms. The binding is modeled as a namespace
/// import (`* as x`) since it binds the whole module entity.
fn import_equals(node: &Node, source: &str) -> Option<Import> {
    if node.kind() != "import_statement" {
        return None;
    }
    let clause = named_children(node)
        .into_iter()
        .find(|c| c.kind() == "import_require_clause")?;
    let module = clause
        .child_by_field_name("source")
        .map(|s| unquote(node_trimmed(&s, source)))
        .unwrap_or_default();
    if module.is_empty() {
        return None;
    }
    // The clause's identifier child is the local binding name.
    let local = named_children(&clause)
        .into_iter()
        .find(|c| c.kind() == "identifier")
        .map(|i| node_trimmed(&i, source).to_string())
        .unwrap_or_default();
    Some(Import {
        module,
        alias: None,
        names: vec![ImportedName {
            name: "*".to_string(),
            alias: if local.is_empty() { None } else { Some(local) },
        }],
        level: 0,
        wildcard: true,
        range: range_of(node),
    })
}

/// Unwrap TypeScript expression wrappers around a callee/receiver
/// expression: `x!`, `x as T`, `x satisfies T`, `<T>x`,
/// `(x)`, and `f<T>` instantiation expressions.
fn unwrap_ts_expr<'a>(mut node: Node<'a>) -> Node<'a> {
    loop {
        let inner = match node.kind() {
            "non_null_expression"
            | "as_expression"
            | "satisfies_expression"
            | "type_assertion"
            | "parenthesized_expression" => node.named_children(&mut node.walk()).next(),
            // `f<T>`: the function expression is the named child that
            // is not the `type_arguments` node (the grammar does not
            // expose a usable `function` field here).
            "instantiation_expression" => node
                .named_children(&mut node.walk())
                .find(|c| c.kind() != "type_arguments"),
            _ => None,
        };
        match inner {
            Some(inner) => node = inner,
            None => return node,
        }
    }
}

/// Callee of a TypeScript `call_expression`: unwrap TS expression
/// wrappers, then delegate to the shared JavaScript extraction.
fn ts_callee_for(call: &Node, source: &str) -> Option<Callee> {
    let f = call.child_by_field_name("function")?;
    callee_for_expr(&unwrap_ts_expr(f), source)
}

/// Callee of a TypeScript `new_expression` (same unwrapping rule).
fn ts_new_callee_for(new_expr: &Node, source: &str) -> Option<Callee> {
    let ctor = new_expr.child_by_field_name("constructor")?;
    new_callee_for_ctor(&unwrap_ts_expr(ctor), source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn parse_str(src: &str) -> TsFile {
        TsFile::parse_str(PathBuf::from("t.ts"), src.to_string())
    }

    #[test]
    fn parses_ts_specific_symbols() {
        let f = parse_str(
            "interface Shape { area(): number; name: string }\n\
             enum Color { Red, Green }\n\
             type Id = string | number;\n\
             namespace Util { export function help() {} }\n\
             abstract class Base { abstract run(): void; }\n\
             declare function ext(): void;\n",
        );
        let syms = f.symbols();
        let find = |name: &str| syms.iter().find(|s| s.name == name);
        assert_eq!(find("Shape").unwrap().kind, SymbolKind::Class);
        assert_eq!(find("Color").unwrap().kind, SymbolKind::Enum);
        assert_eq!(find("Id").unwrap().kind, SymbolKind::TypeAlias);
        assert_eq!(find("Util").unwrap().kind, SymbolKind::Module);
        assert_eq!(find("Base").unwrap().kind, SymbolKind::Class);
        assert_eq!(find("ext").unwrap().kind, SymbolKind::Function);
        // Interface members are function/variable symbols scoped to
        // the interface.
        let area = syms.iter().find(|s| s.name == "area").unwrap();
        assert_eq!(area.kind, SymbolKind::Function);
        assert_eq!(area.container.as_deref(), Some("Shape"));
        let name_prop = syms.iter().find(|s| s.name == "name").unwrap();
        assert_eq!(name_prop.kind, SymbolKind::Variable);
        assert_eq!(name_prop.container.as_deref(), Some("Shape"));
        // Namespace member function gets the namespace container.
        let help = syms.iter().find(|s| s.name == "help").unwrap();
        assert_eq!(help.container.as_deref(), Some("Util"));
    }

    #[test]
    fn parses_imports_exports_calls() {
        let f = parse_str(
            "import def, { a as b, type T } from './mod.js';\n\
             import * as ns from './ns.js';\n\
             import eq = require('./legacy.js');\n\
             export { b as c } from './other.js';\n\
             export default function main() { b(); ns.f(); eq.g(); }\n",
        );
        let imps = f.imports();
        assert_eq!(imps.len(), 4);
        assert_eq!(imps[2].module, "./legacy.js");
        assert!(imps[2].wildcard);
        assert_eq!(imps[2].names[0].alias.as_deref(), Some("eq"));
        let calls = f.call_sites();
        let main = calls.iter().find(|c| c.name == "main").unwrap();
        let texts: Vec<&str> = main
            .calls
            .iter()
            .map(|c| match &c.callee {
                Callee::Path(p) => p.as_str(),
                Callee::Method { receiver, name } => {
                    // receiver+name rendered below via format
                    let _ = (receiver, name);
                    ""
                }
            })
            .collect();
        assert!(texts.contains(&"b"));
    }

    #[test]
    fn unwraps_ts_expression_wrappers_in_calls() {
        let f = parse_str(
            "declare const g: any;\n\
             function h(x: number): number {\n\
             \x20   return (g as any)!(x!) + (h<number>)(x);\n\
             }\n",
        );
        let h = f.call_sites().into_iter().find(|c| c.name == "h").unwrap();
        let paths: Vec<String> = h
            .calls
            .iter()
            .filter_map(|c| match &c.callee {
                Callee::Path(p) => Some(p.clone()),
                _ => None,
            })
            .collect();
        assert!(paths.iter().any(|p| p == "g"), "paths: {paths:?}");
        assert!(paths.iter().any(|p| p == "h"), "paths: {paths:?}");
    }

    #[test]
    fn semantic_model_is_typescript() {
        let f = parse_str("export function f(a: number): number { return a; }");
        let sf = f.semantic_model();
        assert_eq!(sf.language, Language::TypeScript);
        assert!(sf.extensions.contains_key("typescript.parse_error"));
        assert_eq!(sf.symbols.len(), 1);
        assert_eq!(sf.symbols[0].name, "f");
    }

    #[test]
    fn tsx_extension_selects_tsx_grammar() {
        let f = TsFile::parse_str(
            PathBuf::from("t.tsx"),
            "export const el = <div className=\"x\">hi</div>;".to_string(),
        );
        assert!(!f.has_error());
    }

    #[test]
    fn visibility_records_export_and_modifiers() {
        let f = TsFile::parse_str(
            PathBuf::from("t.ts"),
            "export function f() {}\nclass A {\n    private x: number = 0;\n    protected m() {}\n    n() {}\n}\n".to_string(),
        );
        let vis_of = |name: &str| {
            f.symbols()
                .iter()
                .find(|s| s.name == name)
                .unwrap_or_else(|| panic!("{name}"))
                .visibility
                .clone()
        };
        assert_eq!(vis_of("f").as_deref(), Some("public"));
        assert_eq!(vis_of("A"), None);
        assert_eq!(vis_of("x").as_deref(), Some("private"));
        assert_eq!(vis_of("m").as_deref(), Some("protected"));
        assert_eq!(vis_of("n"), None);
    }
}

#[cfg(test)]
mod depth_tests {
    use super::*;
    use std::path::PathBuf;

    const DEPTH: usize = 20_000;

    fn deep_file() -> TsFile {
        let mut src = String::from("function f(): number { return ");
        src.push_str(&"(".repeat(DEPTH));
        src.push('1');
        src.push_str(&")".repeat(DEPTH));
        src.push_str("; }");
        TsFile::parse_str(PathBuf::from("deep.ts"), src)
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
