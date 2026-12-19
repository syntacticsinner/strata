//! C++ language frontend.
//!
//! Tier 1 (syntax parsing via tree-sitter-cpp) and Tier 2 (local
//! semantics: function/type/namespace/alias/using declarations,
//! `#include` imports, comments, member declarations) are implemented.
//! Cross-file resolution, CFG lowering, and call graphs are deferred;
//! results declare their tier per
//! `docs/architecture/frontend-model.md`.
//!
//! # Documented subset
//!
//! - Symbols: `function_definition`s and prototype `declaration`s whose
//!   declarator denotes a function — including pointer/reference-returning
//!   forms, `qualified_identifier` names (`Ret ns::Cls::method(...)`),
//!   `destructor_name`s (`~Cls`), and `operator_name`s (`operator+`) —
//!   while function-pointer declarators like `int (*fp)(int)` are
//!   [`SymbolKind::Variable`]s. Named `class`/`struct`/`union`/`enum`
//!   specifiers *with a body* (references without a body are ignored),
//!   `typedef`s and `alias_declaration`s (`using X = ...`, recorded as
//!   [`SymbolKind::TypeAlias`]s), `enum` constants (as `Variant` — X12;
//!   `container` carries the enum's scope), `namespace`
//!   definitions ([`SymbolKind::Module`]) and namespace aliases,
//!   `using`/`using namespace` declarations ([`SymbolKind::Use`]),
//!   `#define` object-like and function-like macros, file/namespace-scope
//!   `declaration` variables, and class/struct/union member declarations
//!   (`field_declaration`s: methods as functions, fields as variables,
//!   `static` members included). Local value declarations inside
//!   function bodies are not recorded, and declarations inside
//!   function-local types are skipped (their scope does not reach the
//!   translation unit); type/alias/using symbols in local scopes are
//!   still recorded with a truncated container.
//! - `Symbol::container` carries the syntactic enclosing scope
//!   qualifier — `::`-joined namespace and type names — matching
//!   [`FunctionCalls::container`]. Out-of-line qualified declarators
//!   (`Widget::compute`) contribute their `qualified_identifier` scope
//!   after the ancestor scopes.
//! - `call_sites` covers `function_definition` bodies at any depth
//!   (including inline class methods, namespace-scope definitions, and
//!   `template_declaration`-wrapped definitions) plus constructor
//!   `field_initializer_list`s. `call_expression`s with an
//!   `identifier`/`qualified_identifier`/`template_function` callee are
//!   [`Callee::Path`] (`ns::f`, `id` for `id<T>(...)`);
//!   `field_expression` callees (`s.f()`, `p->f()`) are
//!   [`Callee::Method`] with the receiver text; other callee shapes
//!   record their trimmed source text as a path. `new`/`delete`
//!   expressions are distinct node kinds and are not recorded as
//!   calls, and operator syntax (`a + b`, `a == b`) is not modeled as
//!   calls. Calls inside lambda bodies are attributed to the enclosing
//!   function. Nested `function_definition`s (local-class methods) are
//!   not descended into.
//! - `imports` covers `#include` directives exactly like the C
//!   frontend; `#include_next` parses as `preproc_call` and is reported
//!   as an unsupported construct in `SemanticFile::diagnostics`.
//! - Preprocessor conditionals are not evaluated during parsing, but
//!   [`crate::c::preproc::variant_for_source`] derives a [`Variant`]
//!   from the conditionals enclosing a node for fact tagging (the
//!   conditional node kinds are identical in the tree-sitter-cpp
//!   grammar; atoms keep the shared `c:if:` encoding).
//! - Templates are recorded syntactically only: `template_declaration`
//!   wrappers are transparent, template parameters/arguments and
//!   dependent types are not resolved, and explicit specializations are
//!   not distinguished.
//! - Trailing function qualifiers (`const`, `noexcept`, `override`,
//!   ref-qualifiers) and constructor/destructor return types are not
//!   part of recorded signatures.

pub mod cfg;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use strata_core::scan::Language;
use strata_core::semantic_model::{attached_docs, file_doc_text, SEMANTIC_SCHEMA_VERSION};
use strata_core::variant::Variant;
use tree_sitter::{Node, Parser, Tree};

pub use crate::model::{
    range_of, CallSite, Callee, Comment, FunctionCalls, Import, ImportedName, Position,
    SemanticFile, Symbol, SymbolKind, TextRange, Tier,
};

use crate::c::{
    c_attributes, c_import, c_include_directive, c_visibility, is_doc_comment, node_text,
    normalize_ws, signature_for, variable_signature_for, IncludeDirective,
};

use crate::depth::DepthGuard;

/// Highest frontend tier this module currently supports.
pub const SUPPORTED_TIER: Tier = Tier::Two;

/// A parsed C++ source file. Owns the tree-sitter tree and source text.
pub struct CppFile {
    path: PathBuf,
    source: String,
    tree: Tree,
}

impl CppFile {
    /// Parse a C++ source file from disk.
    pub fn parse(path: &Path) -> io::Result<Self> {
        let source = fs::read_to_string(path)?;
        Ok(Self::parse_str(path.to_path_buf(), source))
    }

    /// Parse in-memory source.
    pub fn parse_str(path: PathBuf, source: String) -> Self {
        let mut parser = Parser::new();
        let language: tree_sitter::Language = tree_sitter_cpp::LANGUAGE.into();
        parser
            .set_language(&language)
            .expect("cpp grammar must load");
        let tree = parser.parse(&source, None).expect("parse must succeed");
        CppFile { path, source, tree }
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
        crate::diagnostics::tree_diagnostics(&self.tree, &self.path, &self.source, "cpp")
    }

    /// The syntax tree's root node kind (`translation_unit`).
    pub fn root_kind(&self) -> &str {
        self.tree.root_node().kind()
    }

    /// S-expression rendering of the syntax tree, for debugging and
    /// tests that assert on parse shape.
    pub fn to_sexp(&self) -> String {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return String::new();
        }
        self.tree.root_node().to_sexp()
    }

    /// All symbol declarations in the file, in source order (Tier 2).
    pub fn symbols(&self) -> Vec<Symbol> {
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            symbols_for_node(&node, &self.source, &mut out);
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                stack.push(child);
            }
        }
        // Stack-based DFS is reversed; restore source order.
        out.reverse();
        out
    }

    /// All `#include` directives in the file, in source order (Tier 2),
    /// lowered to the canonical [`Import`] form — identical handling to
    /// the C frontend.
    pub fn imports(&self) -> Vec<Import> {
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "preproc_include" {
                out.push(c_import(&node, &self.source));
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                stack.push(child);
            }
        }
        out.reverse();
        out
    }

    /// All `#include` directives in the file, in source order, with the
    /// `"..."`/`<...>` spelling preserved.
    pub fn include_directives(&self) -> Vec<IncludeDirective> {
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "preproc_include" {
                out.push(c_include_directive(&node, &self.source));
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                stack.push(child);
            }
        }
        out.reverse();
        out
    }

    /// Diagnostics for constructs the frontend recognizes but does not
    /// model: `#include_next` directives parse as `preproc_call` (not
    /// `preproc_include`), so they are neither recorded as imports nor
    /// resolved.
    fn unsupported_construct_diagnostics(&self) -> Vec<strata_core::diagnostics::Diagnostic> {
        use strata_core::diagnostics::{Diagnostic, DiagnosticKind, Severity};
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "preproc_call"
                && node
                    .child_by_field_name("directive")
                    .is_some_and(|d| node_text(&d, &self.source).trim() == "#include_next")
            {
                let r = range_of(&node);
                out.push(Diagnostic {
                    kind: DiagnosticKind::UnsupportedConstruct,
                    severity: Severity::Unknown,
                    message: "#include_next is not modeled: not recorded as an import and not resolved by the C++ project layer".to_string(),
                    file: self.path.display().to_string(),
                    row: r.start_row,
                    col: r.start_col,
                    end_row: Some(r.end_row),
                    end_col: Some(r.end_col),
                    snippet: None,
                    rule_id: Some("cpp.preproc.include-next".to_string()),
                    producer: "cpp".to_string(),
                });
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                stack.push(child);
            }
        }
        out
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
            "cpp.parse_error".to_string(),
            serde_json::json!(self.has_error()),
        );
        SemanticFile {
            schema_version: SEMANTIC_SCHEMA_VERSION,
            language: Language::Cpp,
            symbols,
            imports: self.imports(),
            calls: self.call_sites(),
            comments,
            file_doc,
            symbol_docs,
            extensions,
            diagnostics: {
                let mut d = self.diagnostics();
                d.extend(self.unsupported_construct_diagnostics());
                d
            },
        }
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

    /// Call expressions grouped by enclosing `function_definition`.
    ///
    /// Prototypes and file/namespace-scope initializers are not
    /// functions and are not scanned; constructor `field_initializer_list`s
    /// are scanned with the body. Nested calls (arguments that are
    /// themselves calls) are recorded as separate [`CallSite`]s.
    pub fn call_sites(&self) -> Vec<FunctionCalls> {
        let mut funcs = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "function_definition" {
                funcs.push(node);
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                stack.push(child);
            }
        }
        funcs.reverse();

        funcs
            .into_iter()
            .map(|func| {
                let (name, scope) = func
                    .child_by_field_name("declarator")
                    .and_then(|d| declarator_name_node(&d, &self.source))
                    .map(|(n, s)| (node_text(&n, &self.source).trim().to_string(), s))
                    .unwrap_or_else(|| ("<anonymous>".to_string(), String::new()));
                let mut calls = Vec::new();
                let mut cursor = func.walk();
                for child in func.children(&mut cursor) {
                    if child.kind() == "compound_statement"
                        || child.kind() == "field_initializer_list"
                    {
                        collect_cpp_calls(child, &self.source, &mut calls);
                    }
                }
                FunctionCalls {
                    name,
                    container: join_container(&scope_prefix(&func, &self.source), &scope),
                    range: range_of(&func),
                    calls,
                }
            })
            .collect()
    }

    /// The [`Variant`] under which `node`'s declarations hold, derived
    /// from the preprocessor conditionals (`#if`/`#ifdef`/`#ifndef`/
    /// `#elif`/`#else`) enclosing it — see
    /// [`crate::c::preproc::variant_for_source`] for the encoding.
    pub fn variant_for(&self, node: &Node) -> Variant {
        crate::c::preproc::variant_for_source(&self.source, node)
    }

    /// [`Self::variant_for`] evaluated against compile-command defines
    /// (see [`crate::c::preproc::variant_for_source_with_defines`]).
    pub fn variant_for_with_defines(
        &self,
        node: &Node,
        defines: &std::collections::BTreeSet<String>,
    ) -> Variant {
        crate::c::preproc::variant_for_source_with_defines(&self.source, node, defines)
    }

    /// The `function_definition` node spanning `range` — as reported
    /// by [`FunctionCalls::range`] or a function [`Symbol::range`] —
    /// or `None` when no such node exists.
    pub fn function_node(&self, range: &TextRange) -> Option<Node<'_>> {
        // O(depth) lookup: the smallest node spanning the range must
        // be the function definition (or inside it); walk ancestors
        // for the exact byte-range match instead of scanning the
        // whole tree — call-graph construction calls this per edge.
        let mut node = self
            .tree
            .root_node()
            .descendant_for_byte_range(range.start_byte, range.end_byte)?;
        loop {
            if node.kind() == "function_definition"
                && node.start_byte() == range.start_byte
                && node.end_byte() == range.end_byte
            {
                return Some(node);
            }
            node = node.parent()?;
        }
    }

    /// The tree node spanning `range`, or `None` when the range does
    /// not identify a single node. Used by analyses that store
    /// declaration-level [`Symbol`] ranges rather than function nodes.
    pub fn node_for_range(&self, range: &TextRange) -> Option<Node<'_>> {
        self.tree
            .root_node()
            .descendant_for_byte_range(range.start_byte, range.end_byte)
    }
}

/// Declaration-specifier node kinds that make up a C++ declaration's
/// type prefix. Extends the C set with `class_specifier`,
/// `placeholder_type_specifier` (`auto`), `qualified_identifier`
/// (`ns::Type`), and `template_type`.
const CPP_SPECIFIER_KINDS: &[&str] = &[
    "type_qualifier",
    "storage_class_specifier",
    "primitive_type",
    "sized_type_specifier",
    "struct_specifier",
    "union_specifier",
    "enum_specifier",
    "class_specifier",
    "placeholder_type_specifier",
    "qualified_identifier",
    "template_type",
    "macro_type_specifier",
    "type_identifier",
    "ms_declspec_modifier",
    "attribute_specifier",
    "attribute_declaration",
];

/// Ancestor kinds that may appear between a declaration and the
/// translation unit without changing its scope: namespace bodies,
/// class bodies, `extern "C"` linkage blocks, template wrappers,
/// preprocessor conditionals, and the member-declaration wrappers
/// (`field_declaration`, `declaration`, `enumerator_list`) that
/// container-qualify nested symbols.
const TRANSPARENT_SCOPES: &[&str] = &[
    "declaration_list",
    "field_declaration_list",
    "field_declaration",
    "declaration",
    "linkage_specification",
    "template_declaration",
    "enumerator_list",
    "preproc_if",
    "preproc_ifdef",
    "preproc_ifndef",
    "preproc_elif",
    "preproc_else",
];

/// Scope qualifiers enclosing `node`, outermost-first: namespace names
/// and named type-specifier bodies (`class`/`struct`/`union`/`enum`).
/// The walk stops at the translation unit or the first ancestor outside
/// the declaration scope (e.g. a function body), so function-local
/// types contribute only their own name.
/// C++ visibility: inside a class/struct/union body, members take
/// the access label in effect at their position — the last
/// `access_specifier` (`public:`/`private:`/`protected:`) preceding
/// the top-level member containing the node, defaulting to the
/// class-key rule (`class` → `private`, `struct`/`union` →
/// `public`). Outside type bodies, namespace-scope `static` →
/// file-local linkage (`"private"`, via the shared C helper);
/// default extern linkage stays unrecorded (see
/// [`Symbol::visibility`]).
fn cpp_visibility(node: &Node, source: &str) -> Option<String> {
    let mut ancestor = node.parent();
    let mut spec = None;
    while let Some(a) = ancestor {
        if matches!(
            a.kind(),
            "class_specifier" | "struct_specifier" | "union_specifier"
        ) {
            spec = Some(a);
            break;
        }
        ancestor = a.parent();
    }
    let Some(spec) = spec else {
        return c_visibility(node, source);
    };
    let body = spec.child_by_field_name("body")?;
    // Climb to the direct child of the body that contains `node`.
    let mut member = *node;
    while let Some(p) = member.parent() {
        if p.id() == body.id() {
            break;
        }
        member = p;
    }
    let mut label = if spec.kind() == "class_specifier" {
        "private"
    } else {
        "public"
    };
    let mut cursor = body.walk();
    for child in body.children(&mut cursor) {
        if child.id() == member.id() {
            break;
        }
        if child.kind() == "access_specifier" {
            if let Some(v) = access_label(&child) {
                label = v;
            }
        }
    }
    Some(label.to_string())
}

/// The keyword carried by an `access_specifier` node
/// (`public`/`private`/`protected`).
fn access_label(node: &Node) -> Option<&'static str> {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "public" => return Some("public"),
            "private" => return Some("private"),
            "protected" => return Some("protected"),
            _ => {}
        }
    }
    None
}

fn scope_prefix(node: &Node, source: &str) -> Vec<String> {
    let mut scopes = Vec::new();
    let mut current = node.parent();
    while let Some(parent) = current {
        match parent.kind() {
            "namespace_definition" => {
                if let Some(name) = parent.child_by_field_name("name") {
                    scopes.push(namespace_text(&name, source));
                }
            }
            "class_specifier" | "struct_specifier" | "union_specifier" | "enum_specifier" => {
                if parent.child_by_field_name("body").is_some() {
                    if let Some(name) = parent.child_by_field_name("name") {
                        let text = node_text(&name, source).trim();
                        if !text.is_empty() {
                            scopes.push(text.to_string());
                        }
                    }
                }
            }
            "translation_unit" => break,
            k if TRANSPARENT_SCOPES.contains(&k) => {}
            _ => break,
        }
        current = parent.parent();
    }
    scopes.reverse();
    scopes
}

/// Like [`scope_prefix`] but returns `None` when the ancestor chain
/// does not reach the translation unit through declaration scopes —
/// i.e. the node sits inside a function body or other non-declaration
/// context and must not be recorded as a file/namespace/type symbol.
fn declaration_scope(node: &Node, source: &str) -> Option<Vec<String>> {
    let mut scopes = Vec::new();
    let mut current = node.parent();
    while let Some(parent) = current {
        match parent.kind() {
            "namespace_definition" => {
                if let Some(name) = parent.child_by_field_name("name") {
                    scopes.push(namespace_text(&name, source));
                }
            }
            "class_specifier" | "struct_specifier" | "union_specifier" | "enum_specifier" => {
                if parent.child_by_field_name("body").is_some() {
                    if let Some(name) = parent.child_by_field_name("name") {
                        let text = node_text(&name, source).trim();
                        if !text.is_empty() {
                            scopes.push(text.to_string());
                        }
                    }
                }
            }
            "translation_unit" => {
                scopes.reverse();
                return Some(scopes);
            }
            k if TRANSPARENT_SCOPES.contains(&k) => {}
            _ => return None,
        }
        current = parent.parent();
    }
    None
}

/// Join ancestor scope qualifiers with an out-of-line declarator's
/// `qualified_identifier` scope (`A::B::f` contributes `A::B`).
fn join_container(scopes: &[String], qualified_scope: &str) -> Option<String> {
    let mut parts: Vec<&str> = scopes.iter().map(String::as_str).collect();
    if !qualified_scope.is_empty() {
        parts.extend(qualified_scope.split("::"));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("::"))
    }
}

/// The declared name node inside a C++ declarator plus the
/// `qualified_identifier` scope text (`""` when unqualified). Descends
/// through pointer/reference/array/function/parenthesized wrappers to
/// the leaf `identifier`/`type_identifier`/`field_identifier`/
/// `primitive_type`, or returns the `destructor_name`/`operator_name`
/// node itself so `~Cls`/`operator+` keep their sigil text.
fn declarator_name_node<'a>(node: &Node<'a>, source: &str) -> Option<(Node<'a>, String)> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    match node.kind() {
        "identifier" | "type_identifier" | "field_identifier" | "primitive_type"
        | "destructor_name" | "operator_name" => Some((*node, String::new())),
        "qualified_identifier" => {
            let name = node.child_by_field_name("name")?;
            let scope = node.child_by_field_name("scope")?;
            let (leaf, inner) = declarator_name_node(&name, source)?;
            let scope_text = qualified_text(&scope, source);
            let full = if inner.is_empty() {
                scope_text
            } else {
                format!("{scope_text}::{inner}")
            };
            Some((leaf, full))
        }
        _ => {
            if let Some(d) = node.child_by_field_name("declarator") {
                return declarator_name_node(&d, source);
            }
            // `parenthesized_declarator`/`attributed_declarator` carry
            // no `declarator` field; descend into the first named
            // child.
            let mut cursor = node.walk();
            let child = node.children(&mut cursor).find(|c| c.is_named());
            child.and_then(|c| declarator_name_node(&c, source))
        }
    }
}

/// `::`-joined source text of a possibly-nested `qualified_identifier`
/// (`a::b::f` stays `a::b::f`).
fn qualified_text(node: &Node, source: &str) -> String {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return String::new();
    }
    match node.kind() {
        "qualified_identifier" => {
            if let (Some(scope), Some(name)) = (
                node.child_by_field_name("scope"),
                node.child_by_field_name("name"),
            ) {
                return format!(
                    "{}::{}",
                    qualified_text(&scope, source),
                    qualified_text(&name, source)
                );
            }
            normalize_ws(node_text(node, source))
        }
        "nested_namespace_specifier" => namespace_text(node, source),
        _ => normalize_ws(node_text(node, source)),
    }
}

/// The `function_declarator` that makes `name` a function, if any.
///
/// Walks ancestors from the declared name upward: a `function_declarator`
/// reached without crossing a `parenthesized_declarator` wrapping a
/// `pointer_declarator` means a function (`int *f(void)`, `int
/// (*h(void))(int)`); crossing such a parenthesized declarator means a
/// function-pointer variable (`int (*fp)(int)`). `qualified_identifier`,
/// `destructor_name`, and `operator_name` wrappers are transparent.
fn function_declarator_for<'a>(name: &Node<'a>) -> Option<Node<'a>> {
    const WRAPPERS: &[&str] = &[
        "pointer_declarator",
        "reference_declarator",
        "array_declarator",
        "parenthesized_declarator",
        "attributed_declarator",
        "init_declarator",
        "ms_call_modifier",
        "qualified_identifier",
        "destructor_name",
        "operator_name",
        "template_declarator",
    ];
    let mut node = name.parent()?;
    loop {
        match node.kind() {
            "function_declarator" => return Some(node),
            "parenthesized_declarator" => {
                let mut cursor = node.walk();
                let wraps_pointer = node
                    .children(&mut cursor)
                    .any(|c| c.kind() == "pointer_declarator");
                if wraps_pointer {
                    return None;
                }
            }
            k if WRAPPERS.contains(&k) => {}
            _ => return None,
        }
        node = node.parent()?;
    }
}

/// Push symbols for one node into `out`.
fn symbols_for_node(node: &Node, source: &str, out: &mut Vec<Symbol>) {
    match node.kind() {
        "function_definition" => {
            if let Some(declarator) = node.child_by_field_name("declarator") {
                let ancestor = join_container(&scope_prefix(node, source), "");
                if let Some(sym) = declarator_symbol(node, &declarator, source, false, &ancestor) {
                    out.push(sym);
                }
            }
        }
        "declaration" => {
            // File/namespace/type-scope declarations only; locals
            // inside function bodies and function-local types are not
            // recorded.
            if let Some(scopes) = declaration_scope(node, source) {
                decl_symbols(node, source, &scopes, out);
            }
        }
        "field_declaration" => {
            // Class/struct/union member declarations (methods via
            // `function_declarator`, fields, static members). Nested
            // type members (`class Inner {...};`) carry no declarator
            // and produce no symbols here — the specifier node itself
            // is visited separately.
            if let Some(scopes) = declaration_scope(node, source) {
                decl_symbols(node, source, &scopes, out);
            }
        }
        "class_specifier" | "struct_specifier" | "union_specifier" | "enum_specifier" => {
            // Only definitions (specifiers with a body) declare a tag.
            if node.child_by_field_name("body").is_none() {
                return;
            }
            if let Some(name_node) = node.child_by_field_name("name") {
                let name = node_text(&name_node, source).to_string();
                if !name.is_empty() {
                    let kind = match node.kind() {
                        "class_specifier" => SymbolKind::Class,
                        "struct_specifier" => SymbolKind::Struct,
                        "union_specifier" => SymbolKind::Union,
                        _ => SymbolKind::Enum,
                    };
                    out.push(Symbol {
                        attributes: Vec::new(),
                        visibility: cpp_visibility(node, source),
                        name,
                        kind,
                        range: range_of(node),
                        detail: String::new(),
                        container: join_container(&scope_prefix(node, source), ""),
                        signature: String::new(),
                    });
                }
            }
        }
        "type_definition" => {
            if let Some(sym) = typedef_symbol(node, source) {
                out.push(sym);
            }
        }
        "alias_declaration" => {
            if let Some(sym) = alias_symbol(node, source) {
                out.push(sym);
            }
        }
        "namespace_definition" => {
            if let Some(name_node) = node.child_by_field_name("name") {
                let name = namespace_text(&name_node, source);
                if !name.is_empty() {
                    out.push(Symbol {
                        attributes: Vec::new(),
                        visibility: cpp_visibility(node, source),
                        name,
                        kind: SymbolKind::Module,
                        range: range_of(node),
                        detail: String::new(),
                        container: join_container(&scope_prefix(node, source), ""),
                        signature: String::new(),
                    });
                }
            }
        }
        "namespace_alias_definition" => {
            // `namespace fs = std::filesystem;`
            if let Some(name_node) = node.child_by_field_name("name") {
                let name = node_text(&name_node, source).trim().to_string();
                if !name.is_empty() {
                    let mut cursor = node.walk();
                    let target = node
                        .children(&mut cursor)
                        .filter(|c| c.is_named())
                        .find(|c| c.id() != name_node.id())
                        .map(|c| qualified_text(&c, source))
                        .unwrap_or_default();
                    out.push(Symbol {
                        attributes: Vec::new(),
                        visibility: cpp_visibility(node, source),
                        name,
                        kind: SymbolKind::Use,
                        range: range_of(node),
                        detail: String::new(),
                        container: join_container(&scope_prefix(node, source), ""),
                        signature: target,
                    });
                }
            }
        }
        "using_declaration" => {
            // `using std::vector;` / `using namespace std;`
            let target = node
                .children(&mut node.walk())
                .find(|c| c.is_named())
                .map(|c| qualified_text(&c, source))
                .unwrap_or_default();
            if !target.is_empty() {
                out.push(Symbol {
                    attributes: Vec::new(),
                    visibility: cpp_visibility(node, source),
                    name: target.clone(),
                    kind: SymbolKind::Use,
                    range: range_of(node),
                    detail: String::new(),
                    container: join_container(&scope_prefix(node, source), ""),
                    signature: String::new(),
                });
            }
        }
        "enumerator" => {
            // X12: enum constants are variants of the enclosing enum;
            // `container` already carries the enum's scope
            // (`enum_specifier` contributes its name in
            // `scope_prefix`). `detail` uses the Rust variant payload
            // vocabulary — C++ enumerators have no payload.
            if let Some(name_node) = node.child_by_field_name("name") {
                let name = node_text(&name_node, source).to_string();
                if !name.is_empty() {
                    out.push(Symbol {
                        attributes: Vec::new(),
                        visibility: cpp_visibility(node, source),
                        name,
                        kind: SymbolKind::Variant,
                        range: range_of(node),
                        detail: "unit".to_string(),
                        container: join_container(&scope_prefix(node, source), ""),
                        signature: String::new(),
                    });
                }
            }
        }
        "preproc_def" | "preproc_function_def" => {
            if let Some(name_node) = node.child_by_field_name("name") {
                let name = node_text(&name_node, source).to_string();
                if !name.is_empty() {
                    out.push(Symbol {
                        attributes: Vec::new(),
                        visibility: cpp_visibility(node, source),
                        name,
                        kind: SymbolKind::Macro,
                        range: range_of(node),
                        detail: String::new(),
                        container: join_container(&scope_prefix(node, source), ""),
                        signature: String::new(),
                    });
                }
            }
        }
        _ => {}
    }
}

/// Symbols for a `declaration`/`field_declaration`: one
/// [`SymbolKind::Function`] per function declarator and one
/// [`SymbolKind::Variable`] per other declared name. `scopes` is the
/// ancestor scope qualifier list from [`declaration_scope`].
fn decl_symbols(node: &Node, source: &str, scopes: &[String], out: &mut Vec<Symbol>) {
    let ancestor = join_container(scopes, "");
    let mut cursor = node.walk();
    for declarator in node.children_by_field_name("declarator", &mut cursor) {
        if let Some(sym) = declarator_symbol(node, &declarator, source, true, &ancestor) {
            out.push(sym);
        }
    }
}

/// The symbol for one declared name: [`SymbolKind::Function`] when the
/// declarator denotes a function, [`SymbolKind::Variable`] otherwise —
/// including function-pointer declarators like `int (*fp)(int)`.
/// `ancestor` is the joined enclosing scope qualifier (or `None` for
/// file scope); a `qualified_identifier` declarator name appends its
/// own scope (`Widget::compute` -> container `Widget`).
fn declarator_symbol(
    decl: &Node,
    declarator: &Node,
    source: &str,
    prototype: bool,
    ancestor: &Option<String>,
) -> Option<Symbol> {
    let (name_node, qualified_scope) = declarator_name_node(declarator, source)?;
    let name = node_text(&name_node, source).trim().to_string();
    if name.is_empty() {
        return None;
    }
    let container = match ancestor {
        Some(a) => join_container(
            &a.split("::").map(str::to_string).collect::<Vec<_>>(),
            &qualified_scope,
        ),
        None => join_container(&[], &qualified_scope),
    };
    if let Some(func) = function_declarator_for(&name_node) {
        let signature = signature_for(decl, declarator, &func, source, CPP_SPECIFIER_KINDS);
        Some(Symbol {
            attributes: c_attributes(decl, Some(declarator), source),
            visibility: cpp_visibility(decl, source),
            name,
            kind: SymbolKind::Function,
            range: if prototype {
                range_of(&func)
            } else {
                range_of(decl)
            },
            detail: if prototype {
                "prototype".to_string()
            } else {
                String::new()
            },
            container,
            signature,
        })
    } else {
        let signature =
            variable_signature_for(decl, declarator, &name_node, source, CPP_SPECIFIER_KINDS);
        Some(Symbol {
            attributes: c_attributes(decl, Some(declarator), source),
            visibility: cpp_visibility(decl, source),
            name,
            kind: SymbolKind::Variable,
            range: range_of(declarator),
            detail: String::new(),
            container,
            signature,
        })
    }
}

/// A `typedef` symbol; the kind is inferred from the aliased type
/// (`class`/`struct`/`union`/`enum` specifiers map to their tag kinds,
/// everything else is [`SymbolKind::TypeAlias`]).
fn typedef_symbol(node: &Node, source: &str) -> Option<Symbol> {
    let declarator = node.child_by_field_name("declarator")?;
    let (name_node, _) = declarator_name_node(&declarator, source)?;
    let name = node_text(&name_node, source).to_string();
    if name.is_empty() {
        return None;
    }
    let type_node = node.child_by_field_name("type");
    let kind = match type_node.map(|n| n.kind()) {
        Some("class_specifier") => SymbolKind::Class,
        Some("struct_specifier") => SymbolKind::Struct,
        Some("union_specifier") => SymbolKind::Union,
        Some("enum_specifier") => SymbolKind::Enum,
        _ => SymbolKind::TypeAlias,
    };
    // Record the aliased type only for simple leaf declarators.
    let signature = if matches!(
        declarator.kind(),
        "identifier" | "type_identifier" | "field_identifier" | "primitive_type"
    ) {
        type_node
            .map(|n| normalize_ws(node_text(&n, source)))
            .unwrap_or_default()
    } else {
        String::new()
    };
    Some(Symbol {
        attributes: Vec::new(),
        visibility: cpp_visibility(node, source),
        name,
        kind,
        range: range_of(node),
        detail: String::new(),
        container: join_container(&scope_prefix(node, source), ""),
        signature,
    })
}

/// An `alias_declaration` (`using Handle = void*;`) as a
/// [`SymbolKind::TypeAlias`] whose signature is the aliased type text.
fn alias_symbol(node: &Node, source: &str) -> Option<Symbol> {
    let name_node = node.child_by_field_name("name")?;
    let name = node_text(&name_node, source).trim().to_string();
    if name.is_empty() {
        return None;
    }
    let signature = node
        .child_by_field_name("type")
        .map(|n| normalize_ws(node_text(&n, source)))
        .unwrap_or_default();
    Some(Symbol {
        attributes: Vec::new(),
        visibility: cpp_visibility(node, source),
        name,
        kind: SymbolKind::TypeAlias,
        range: range_of(node),
        detail: String::new(),
        container: join_container(&scope_prefix(node, source), ""),
        signature,
    })
}

/// Namespace name text: `namespace_identifier` verbatim, or a
/// `nested_namespace_specifier` (`namespace a::b`) joined with `::`.
fn namespace_text(node: &Node, source: &str) -> String {
    if node.kind() == "nested_namespace_specifier" {
        let mut cursor = node.walk();
        return node
            .children(&mut cursor)
            .filter(|c| c.is_named())
            .map(|c| node_text(&c, source).trim())
            .collect::<Vec<_>>()
            .join("::");
    }
    node_text(node, source).trim().to_string()
}

/// Depth-first collection of `call_expression` nodes. Nested
/// `function_definition`s (local-class methods) are not descended into;
/// their calls form their own [`FunctionCalls`] entry.
fn collect_cpp_calls(node: Node, source: &str, out: &mut Vec<CallSite>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if node.kind() == "call_expression" {
        if let Some(callee) = cpp_callee_for(&node, source) {
            out.push(CallSite {
                callee,
                range: range_of(&node),
            });
        }
    }
    if node.kind() == "function_definition" {
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_cpp_calls(child, source, out);
    }
}

fn cpp_callee_for(call: &Node, source: &str) -> Option<Callee> {
    let f = call.child_by_field_name("function")?;
    match f.kind() {
        "identifier" | "type_identifier" => {
            let text = node_text(&f, source).trim();
            if text.is_empty() {
                None
            } else {
                Some(Callee::Path(text.to_string()))
            }
        }
        "qualified_identifier" => {
            // `ns::f(...)`, `a::b::f(...)` — a namespace/type-qualified
            // path, recorded verbatim.
            let text = qualified_text(&f, source);
            if text.is_empty() {
                None
            } else {
                Some(Callee::Path(text))
            }
        }
        "template_function" => {
            // `f<T>(...)` / `ns::f<T>(...)`: record the named function
            // without the argument list.
            let name = f
                .child_by_field_name("name")
                .map(|n| qualified_text(&n, source))
                .unwrap_or_default();
            if name.is_empty() {
                None
            } else {
                Some(Callee::Path(name))
            }
        }
        "field_expression" => {
            // `recv.name(...)` and `recv->name(...)` share this node
            // kind.
            let receiver = f
                .child_by_field_name("argument")
                .map(|n| node_text(&n, source).trim().to_string())
                .unwrap_or_default();
            let name = f
                .child_by_field_name("field")
                .map(|n| node_text(&n, source).to_string())
                .unwrap_or_default();
            if receiver.is_empty() || name.is_empty() {
                return None;
            }
            Some(Callee::Method { receiver, name })
        }
        _ => {
            // Parenthesized callees, function-pointer dereferences, and
            // other expression shapes: record the trimmed text as a
            // path so the call site is not silently dropped.
            let text = node_text(&f, source).trim();
            if text.is_empty() {
                None
            } else {
                Some(Callee::Path(text.to_string()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/cpp-sample")
            .join(rel)
    }

    #[test]
    fn parses_fixture_functions_and_types() {
        let f = CppFile::parse(&fixture("src/main.cpp")).unwrap();
        assert!(!f.has_error());
        let symbols = f.symbols();
        let main = symbols
            .iter()
            .find(|s| s.kind == SymbolKind::Function && s.name == "main")
            .expect("main function");
        assert!(symbols
            .iter()
            .any(|s| s.kind == SymbolKind::Class && s.name == "Widget"));
        // Out-of-line method definition: name `compute`, container
        // `Widget`.
        let compute = symbols
            .iter()
            .find(|s| s.kind == SymbolKind::Function && s.name == "compute")
            .expect("compute method");
        assert_eq!(compute.container.as_deref(), Some("Widget"));
        assert!(main.signature.contains("int"));
    }

    #[test]
    fn enum_constants_are_variant_symbols() {
        // X12: `enumerator`s carry `Variant` kind, the enum's scope as
        // container, and the unit payload tag.
        let f = CppFile::parse_str(
            PathBuf::from("e.cpp"),
            "enum Color { RED, GREEN = 2 };\nenum class Dir { Up, Down };\n".to_string(),
        );
        let syms = f.symbols();
        for (name, container) in [
            ("RED", "Color"),
            ("GREEN", "Color"),
            ("Up", "Dir"),
            ("Down", "Dir"),
        ] {
            let v = syms
                .iter()
                .find(|s| s.name == name)
                .unwrap_or_else(|| panic!("missing variant {name}"));
            assert_eq!(v.kind, SymbolKind::Variant, "{name}");
            assert_eq!(v.detail, "unit", "{name}");
            assert_eq!(v.container.as_deref(), Some(container), "{name}");
        }
    }

    #[test]
    fn detects_syntax_errors_without_failing() {
        let f = CppFile::parse_str(
            PathBuf::from("broken.cpp"),
            "int ok() { return 0; }\nint broken( {\n".to_string(),
        );
        assert!(f.has_error());
        assert!(f.symbols().iter().any(|s| s.name == "ok"));
    }

    #[test]
    fn extracts_include_imports() {
        let src = "#include <vector>\n#include \"util.h\"\n";
        let f = CppFile::parse_str(PathBuf::from("t.cpp"), src.to_string());
        let imports = f.imports();
        let modules: Vec<&str> = imports.iter().map(|i| i.module.as_str()).collect();
        assert_eq!(modules, vec!["vector", "util.h"]);
    }

    #[test]
    fn records_namespaces_classes_and_members() {
        let src = "namespace ns {\nclass K {\npublic:\n    int v;\n    int get() const;\n    K(int x);\n};\n}\nstruct S { int x; };\n";
        let f = CppFile::parse_str(PathBuf::from("t.cpp"), src.to_string());
        let symbols = f.symbols();
        let find = |name: &str, kind: SymbolKind| {
            symbols
                .iter()
                .find(|s| s.name == name && s.kind == kind)
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        assert_eq!(find("ns", SymbolKind::Module).container, None);
        assert_eq!(
            find("K", SymbolKind::Class).container.as_deref(),
            Some("ns")
        );
        let get = find("get", SymbolKind::Function);
        assert_eq!(get.container.as_deref(), Some("ns::K"));
        assert_eq!(get.detail, "prototype");
        let v = find("v", SymbolKind::Variable);
        assert_eq!(v.container.as_deref(), Some("ns::K"));
        let ctor = find("K", SymbolKind::Function);
        assert_eq!(ctor.container.as_deref(), Some("ns::K"));
        assert_eq!(find("S", SymbolKind::Struct).container, None);
        assert_eq!(
            find("x", SymbolKind::Variable).container.as_deref(),
            Some("S")
        );
    }

    #[test]
    fn visibility_records_access_labels_and_class_key_defaults() {
        let src = "class K {\n    int hidden;\npublic:\n    int shown;\n    void m();\nprivate:\n    int secret;\nprotected:\n    int mid;\n};\nstruct S { int x; };\nunion U { int a; };\n";
        let f = CppFile::parse_str(PathBuf::from("t.cpp"), src.to_string());
        let symbols = f.symbols();
        let vis_of = |name: &str| {
            symbols
                .iter()
                .find(|s| s.name == name)
                .unwrap_or_else(|| panic!("missing {name}"))
                .visibility
                .clone()
        };
        // `class` default is private; labels apply to following members.
        assert_eq!(vis_of("hidden").as_deref(), Some("private"));
        assert_eq!(vis_of("shown").as_deref(), Some("public"));
        assert_eq!(vis_of("m").as_deref(), Some("public"));
        assert_eq!(vis_of("secret").as_deref(), Some("private"));
        assert_eq!(vis_of("mid").as_deref(), Some("protected"));
        // `struct`/`union` default to public.
        assert_eq!(vis_of("x").as_deref(), Some("public"));
        assert_eq!(vis_of("a").as_deref(), Some("public"));
        // The type declarations themselves sit at namespace scope —
        // extern linkage records no visibility.
        let k = symbols.iter().find(|s| s.name == "K").unwrap();
        assert_eq!(k.visibility, None);
    }

    #[test]
    fn attributes_record_cpp11_and_gnu_forms() {
        let src = "[[maybe_unused]] int f(void) { return 0; }\n__attribute__((unused)) static int g(void) { return 1; }\nstruct S { int x [[maybe_unused]]; void m(int p [[maybe_unused]]); };\nint h [[gnu::maybe_unused]] (void);\n";
        let f = CppFile::parse_str(PathBuf::from("t.cpp"), src.to_string());
        let symbols = f.symbols();
        let attrs_of = |name: &str| {
            symbols
                .iter()
                .find(|s| s.name == name)
                .unwrap_or_else(|| panic!("missing {name}"))
                .attributes
                .clone()
        };
        assert_eq!(attrs_of("f"), vec!["maybe_unused".to_string()]);
        assert_eq!(attrs_of("g"), vec!["unused".to_string()]);
        assert_eq!(attrs_of("h"), vec!["gnu::maybe_unused".to_string()]);
        // Parameter attributes mark the parameter, not the function.
        assert!(attrs_of("m").is_empty(), "{:?}", attrs_of("m"));
    }

    #[test]
    fn records_qualified_destructor_and_operator_names() {
        let src = "struct S {\n    S();\n    ~S();\n    S operator+(const S& o) const;\n};\nS::S() {}\nS::~S() {}\nS S::operator+(const S& o) const { return S{}; }\n";
        let f = CppFile::parse_str(PathBuf::from("t.cpp"), src.to_string());
        let symbols = f.symbols();
        let names: Vec<(&str, &str)> = symbols
            .iter()
            .filter(|s| s.kind == SymbolKind::Function)
            .map(|s| (s.name.as_str(), s.container.as_deref().unwrap_or("")))
            .collect();
        assert!(names.contains(&("S", "S")), "ctor: {names:?}");
        assert!(names.contains(&("~S", "S")), "dtor decl: {names:?}");
        assert!(names.contains(&("operator+", "S")), "op decl: {names:?}");
        assert!(names.contains(&("~S", "S")), "dtor def: {names:?}");
    }

    #[test]
    fn classifies_function_pointers_and_references() {
        let src = "int (*fp)(int);\nint &ref = *(new int);\nint g(int);\nint (*h(void))(int);\n";
        let f = CppFile::parse_str(PathBuf::from("t.cpp"), src.to_string());
        let symbols = f.symbols();
        let kind_of = |name: &str| {
            symbols
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.kind)
                .unwrap_or_else(|| panic!("missing symbol {name}"))
        };
        assert_eq!(kind_of("fp"), SymbolKind::Variable);
        assert_eq!(kind_of("ref"), SymbolKind::Variable);
        assert_eq!(kind_of("g"), SymbolKind::Function);
        assert_eq!(kind_of("h"), SymbolKind::Function);
    }

    #[test]
    fn extracts_call_sites_with_qualified_and_template_callees() {
        let src = "namespace ns { int helper(int x) { return x; } }\ntemplate<typename T> T id(T v) { return v; }\nstruct W { int m() { return helper2(1); } int helper2(int x) { return x; } };\nint run() {\n    W w;\n    int y = w.m() + id<int>(2) + ns::helper(3);\n    return y;\n}\n";
        let f = CppFile::parse_str(PathBuf::from("t.cpp"), src.to_string());
        let calls = f.call_sites();
        let run = calls.iter().find(|c| c.name == "run").expect("run calls");
        let callee_text: Vec<String> = run
            .calls
            .iter()
            .map(|c| match &c.callee {
                Callee::Path(p) => p.clone(),
                Callee::Method { receiver, name } => format!("{receiver}.{name}"),
            })
            .collect();
        assert!(callee_text.iter().any(|c| c == "w.m"), "{callee_text:?}");
        assert!(callee_text.iter().any(|c| c == "id"), "{callee_text:?}");
        assert!(
            callee_text.iter().any(|c| c == "ns::helper"),
            "{callee_text:?}"
        );
        // Inline method calls are attributed to the method, with the
        // class container.
        let m = calls.iter().find(|c| c.name == "m").expect("m calls");
        assert_eq!(m.container.as_deref(), Some("W"));
        assert!(m
            .calls
            .iter()
            .any(|c| matches!(&c.callee, Callee::Path(p) if p == "helper2")));
        // `new`/`delete` are not recorded as calls.
        let with_new = CppFile::parse_str(
            PathBuf::from("t.cpp"),
            "struct A {};\nint f() { auto p = new A(); delete p; return 0; }\n".to_string(),
        );
        let f_calls = with_new.call_sites();
        let f_entry = f_calls.iter().find(|c| c.name == "f").unwrap();
        assert!(f_entry.calls.is_empty(), "{:?}", f_entry.calls);
    }

    #[test]
    fn skips_function_local_declarations() {
        let src =
            "void outer() {\n    int local = 0;\n    struct Local { int x; };\n}\nint global;\n";
        let f = CppFile::parse_str(PathBuf::from("t.cpp"), src.to_string());
        let symbols = f.symbols();
        assert!(!symbols.iter().any(|s| s.name == "local"));
        assert!(symbols.iter().any(|s| s.name == "global"));
        // The local struct is still recorded as a type symbol.
        assert!(symbols
            .iter()
            .any(|s| s.kind == SymbolKind::Struct && s.name == "Local"));
    }

    #[test]
    fn semantic_model_collects_file_semantics() {
        let src = "// File docs.\n#include <vector>\nnamespace ns {\n// Compute it.\nint compute(int x) { return x * 2; }\n}\n";
        let f = CppFile::parse_str(PathBuf::from("t.cpp"), src.to_string());
        let model = f.semantic_model();
        assert_eq!(model.language, Language::Cpp);
        assert!(model.symbols.iter().any(|s| s.name == "compute"));
        assert_eq!(
            model
                .symbols
                .iter()
                .find(|s| s.name == "compute")
                .unwrap()
                .container
                .as_deref(),
            Some("ns")
        );
        assert_eq!(model.imports.len(), 1);
        assert_eq!(model.file_doc, "File docs.\nCompute it.");
    }

    #[test]
    fn semantic_model_reports_include_next_as_unsupported() {
        let src = "#include_next <foo.h>\nint f() { return 0; }\n";
        let f = CppFile::parse_str(PathBuf::from("t.cpp"), src.to_string());
        let model = f.semantic_model();
        assert!(model
            .diagnostics
            .iter()
            .any(|d| d.kind == strata_core::diagnostics::DiagnosticKind::UnsupportedConstruct));
    }

    #[test]
    fn preprocessor_conditionals_tag_variants() {
        let src = "#ifdef FEATURE_X\nint gated() { return 1; }\n#endif\nint open() { return 0; }\n";
        let f = CppFile::parse_str(PathBuf::from("t.cpp"), src.to_string());
        let gated = f.symbols().into_iter().find(|s| s.name == "gated").unwrap();
        // function_node resolves the definition; variant_for sees the
        // enclosing #ifdef.
        let node = f.function_node(&gated.range).expect("function node");
        let v = f.variant_for(&node);
        assert!(v.features.contains("FEATURE_X"), "{:?}", v.features);
    }

    #[test]
    fn visibility_static_linkage_vs_class_members() {
        let src = "static int hidden() { return 0; }\nint open() { return 0; }\nstruct S { static void m() {} void n() {} };\n";
        let f = CppFile::parse_str(PathBuf::from("t.cpp"), src.to_string());
        let vis_of = |name: &str| {
            f.symbols()
                .iter()
                .find(|s| s.name == name)
                .unwrap_or_else(|| panic!("{name}"))
                .visibility
                .clone()
        };
        assert_eq!(vis_of("hidden").as_deref(), Some("private"));
        assert_eq!(vis_of("open"), None);
        // `static` inside a class is a member specifier, not linkage;
        // struct members default to public access.
        assert_eq!(vis_of("m").as_deref(), Some("public"));
        assert_eq!(vis_of("n").as_deref(), Some("public"));
    }
}

#[cfg(test)]
mod depth_tests {
    use super::*;
    use std::path::PathBuf;

    const DEPTH: usize = 20_000;

    fn deep_file() -> CppFile {
        let mut src = String::from("int f() { return ");
        src.push_str(&"(".repeat(DEPTH));
        src.push('1');
        src.push_str(&")".repeat(DEPTH));
        src.push_str("; }");
        CppFile::parse_str(PathBuf::from("deep.cpp"), src)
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
