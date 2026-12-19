//! C language frontend.
//!
//! Tier 1 (syntax parsing via tree-sitter) and Tier 2 (local semantics:
//! function/type/macro/variable declarations, `#include` imports,
//! comments) are implemented. Cross-file resolution lives in
//! [`crate::c_project`] (Tier 3-lite link clusters and call graphs);
//! results declare their tier per `docs/architecture/frontend-model.md`.
//!
//! # Documented subset
//!
//! - Symbols: `function_definition`s and prototype `declaration`s whose
//!   declarator denotes a function — including pointer-returning forms
//!   like `int *f(void)` — while function-pointer declarators like
//!   `int (*fp)(int)` are [`SymbolKind::Variable`]s, named
//!   `struct`/`union`/`enum`
//!   specifiers *with a body* (references without a body are ignored),
//!   `typedef`s (`type_definition`, kind inferred from the aliased type;
//!   simple leaf typedefs record the aliased type in `signature`),
//!   `#define` object-like and function-like macros, `enum` constants, and
//!   file-scope `declaration` variables (declared type text is recorded in
//!   `signature`, e.g. `int *` or `int (*)(int)`). Local declarations inside
//!   function bodies and struct fields are not recorded.
//! - `call_sites` covers `function_definition` bodies. `call_expression`s
//!   with an `identifier` callee are [`Callee::Path`]; `field_expression`
//!   callees (`s.f()`, `p->f()` lowers to the same node shape) are
//!   [`Callee::Method`] with the receiver text; other callee shapes
//!   (function pointers, parenthesized expressions) record their trimmed
//!   source text as a path. `sizeof`/`alignof` are distinct node kinds and
//!   are not recorded as calls.
//! - `imports` covers `#include` directives (`#include_next` parses as
//!   `preproc_call` and is reported as an unsupported construct in
//!   `SemanticFile::diagnostics` instead); `module` is the unquoted
//!   header path whether written `"..."` or `<...>`.
//! - Preprocessor conditionals (`#if`, `#ifdef`, `#ifndef`, `#elif`,
//!   `#else`) are not evaluated during parsing — all branches parse
//!   unconditionally — but [`preproc::variant_for`] derives a
//!   [`Variant`] from the conditionals enclosing a node for fact
//!   tagging (see the module docs for the encoding).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::depth::DepthGuard;
use strata_core::scan::Language;
use strata_core::semantic_model::{attached_docs, file_doc_text, SEMANTIC_SCHEMA_VERSION};
use strata_core::variant::Variant;
use tree_sitter::{Node, Parser, Tree};

pub use crate::model::{
    range_of, CallSite, Callee, Comment, FunctionCalls, Import, ImportedName, Position,
    SemanticFile, Symbol, SymbolKind, TextRange, Tier,
};

pub mod cfg;
pub mod preproc;

/// Highest frontend tier this module currently supports.
pub const SUPPORTED_TIER: Tier = Tier::Two;

/// A parsed C source file. Owns the tree-sitter tree and source text.
pub struct CFile {
    path: PathBuf,
    source: String,
    tree: Tree,
}

impl CFile {
    /// Parse a C source file from disk.
    pub fn parse(path: &Path) -> io::Result<Self> {
        let source = fs::read_to_string(path)?;
        Ok(Self::parse_str(path.to_path_buf(), source))
    }

    /// Parse in-memory source.
    pub fn parse_str(path: PathBuf, source: String) -> Self {
        let mut parser = Parser::new();
        let language: tree_sitter::Language = tree_sitter_c::LANGUAGE.into();
        parser.set_language(&language).expect("c grammar must load");
        let tree = parser.parse(&source, None).expect("parse must succeed");
        CFile { path, source, tree }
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
        crate::diagnostics::tree_diagnostics(&self.tree, &self.path, &self.source, "c")
    }

    /// The syntax tree's root node kind (`translation_unit` for C).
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
    /// lowered to the canonical [`Import`] form.
    ///
    /// `module` is the unquoted header path for both `"..."` and `<...>`
    /// spellings; `names`/`alias`/`level`/`wildcard` are unused — C has
    /// no member-level include syntax.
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
    /// `"..."`/`<...>` spelling preserved. Project-level resolution uses
    /// this to follow quoted includes only.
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
    /// model (roadmap 2A/A4, B5): `#include_next` directives parse as
    /// `preproc_call` (not `preproc_include`), so they are neither
    /// recorded as imports nor resolved — consumers should treat the
    /// include closure as incomplete where they appear.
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
                    message: "#include_next is not modeled: not recorded as an import and not resolved by the C project layer".to_string(),
                    file: self.path.display().to_string(),
                    row: r.start_row,
                    col: r.start_col,
                    end_row: Some(r.end_row),
                    end_col: Some(r.end_col),
                    snippet: None,
                    rule_id: Some("c.preproc.include-next".to_string()),
                    producer: "c".to_string(),
                });
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                stack.push(child);
            }
        }
        out
    }

    /// Lower this file into the canonical [`SemanticFile`] semantic model:
    /// symbols, imports, call sites, comments, and derived documentation.
    pub fn semantic_model(&self) -> SemanticFile {
        let symbols = self.symbols();
        let comments = self.comments();
        let symbol_docs = attached_docs(&symbols, &comments);
        let file_doc = file_doc_text(&comments, is_doc_comment);
        let mut extensions = std::collections::BTreeMap::new();
        extensions.insert(
            "c.parse_error".to_string(),
            serde_json::json!(self.has_error()),
        );
        SemanticFile {
            schema_version: SEMANTIC_SCHEMA_VERSION,
            language: Language::C,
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
    /// Prototypes and file-scope initializers are not functions and are
    /// not scanned. Nested calls (arguments that are themselves calls)
    /// are recorded as separate [`CallSite`]s.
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
                let declarator = func.child_by_field_name("declarator");
                let name = declarator
                    .and_then(|d| declarator_name(&d))
                    .map(|n| node_text(&n, &self.source).to_string())
                    .unwrap_or_else(|| "<anonymous>".to_string());
                let mut calls = Vec::new();
                if let Some(body) = func.child_by_field_name("body") {
                    collect_c_calls(body, &self.source, &mut calls);
                }
                FunctionCalls {
                    name,
                    container: None,
                    range: range_of(&func),
                    calls,
                }
            })
            .collect()
    }

    /// The [`Variant`] under which `node`'s declarations hold, derived
    /// from the preprocessor conditionals (`#if`/`#ifdef`/`#ifndef`/
    /// `#elif`/`#else`) enclosing it — see [`preproc::variant_for`]
    /// for the constraint encoding.
    pub fn variant_for(&self, node: &Node) -> Variant {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return Variant::default();
        }
        preproc::variant_for(self, node)
    }

    /// [`Self::variant_for`] evaluated against compile-command defines
    /// (see [`preproc::variant_for_source_with_defines`]).
    pub fn variant_for_with_defines(
        &self,
        node: &Node,
        defines: &std::collections::BTreeSet<String>,
    ) -> Variant {
        preproc::variant_for_source_with_defines(&self.source, node, defines)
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

/// Whether a comment is a C doc-style comment (`//` or `/* ... */`).
pub(crate) fn is_doc_comment(text: &str) -> bool {
    text.starts_with("//") || text.starts_with("/*")
}

/// Extract an [`Import`] from a `preproc_include` node: `module` is the
/// unquoted header path.
pub(crate) fn c_import(node: &Node, source: &str) -> Import {
    let path = node
        .child_by_field_name("path")
        .map(|n| unquote(node_text(&n, source)))
        .unwrap_or_default();
    Import {
        module: path,
        alias: None,
        names: Vec::new(),
        level: 0,
        wildcard: false,
        range: range_of(node),
    }
}

/// One `#include` directive: the unquoted header path plus whether it
/// was written `"..."` (quoted) or `<...>` (angle).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncludeDirective {
    pub path: String,
    pub quoted: bool,
    pub range: TextRange,
}

/// Extract an [`IncludeDirective`] from a `preproc_include` node.
pub(crate) fn c_include_directive(node: &Node, source: &str) -> IncludeDirective {
    let raw = node
        .child_by_field_name("path")
        .map(|n| node_text(&n, source))
        .unwrap_or("");
    let quoted = raw.trim_start().starts_with('"');
    IncludeDirective {
        path: unquote(raw),
        quoted,
        range: range_of(node),
    }
}

/// Strip surrounding quotes or angle brackets from an include path.
pub(crate) fn unquote(text: &str) -> String {
    text.trim()
        .trim_matches(|c| c == '"' || c == '<' || c == '>')
        .to_string()
}

/// Depth-first collection of `call_expression` nodes. Nested
/// `function_definition`s cannot occur in C; `declaration`s are descended
/// into so calls in initializers are still attributed to the enclosing
/// function.
fn collect_c_calls(node: Node, source: &str, out: &mut Vec<CallSite>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if node.kind() == "call_expression" {
        if let Some(callee) = c_callee_for(&node, source) {
            out.push(CallSite {
                callee,
                range: range_of(&node),
            });
        }
    }
    if matches!(
        node.kind(),
        "function_definition" | "type_definition" | "preproc_def" | "preproc_function_def"
    ) {
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_c_calls(child, source, out);
    }
}

fn c_callee_for(call: &Node, source: &str) -> Option<Callee> {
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
        "field_expression" => {
            // `recv.name(...)` and `recv->name(...)` share this node kind.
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
            // other expression shapes: record the trimmed text as a path
            // so the call site is not silently dropped.
            let text = node_text(&f, source).trim();
            if text.is_empty() {
                None
            } else {
                Some(Callee::Path(text.to_string()))
            }
        }
    }
}

pub(crate) fn node_text<'a>(node: &Node, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or("")
}

/// Push symbols for one node into `out`.
fn symbols_for_node(node: &Node, source: &str, out: &mut Vec<Symbol>) {
    match node.kind() {
        "function_definition" => {
            if let Some(declarator) = node.child_by_field_name("declarator") {
                if let Some(sym) = declarator_symbol(node, &declarator, source, false) {
                    out.push(sym);
                }
            }
        }
        "declaration" => {
            // Only file-scope declarations are symbols; locals inside
            // function bodies and struct fields are not recorded.
            // Declarations inside `#if`/`#ifdef` blocks count as
            // file-scope when the conditional chain reaches the top
            // level (all branches parse unconditionally).
            let mut scope = node.parent();
            while let Some(p) = scope {
                match p.kind() {
                    "translation_unit" => {
                        decl_symbols(node, source, out);
                        break;
                    }
                    "preproc_if" | "preproc_ifdef" => scope = p.parent(),
                    _ => break,
                }
            }
        }
        "struct_specifier" | "union_specifier" | "enum_specifier" => {
            // Only definitions (specifiers with a body) declare a tag;
            // bare `struct S` references reuse an existing declaration.
            if node.child_by_field_name("body").is_none() {
                return;
            }
            if let Some(name_node) = node.child_by_field_name("name") {
                let name = node_text(&name_node, source).to_string();
                if !name.is_empty() {
                    let kind = match node.kind() {
                        "struct_specifier" => SymbolKind::Struct,
                        "union_specifier" => SymbolKind::Union,
                        _ => SymbolKind::Enum,
                    };
                    out.push(Symbol {
                        attributes: Vec::new(),
                        visibility: c_visibility(node, source),
                        name,
                        kind,
                        range: range_of(node),
                        detail: String::new(),
                        container: None,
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
        "enumerator" => {
            if let Some(name_node) = node.child_by_field_name("name") {
                let name = node_text(&name_node, source).to_string();
                if !name.is_empty() {
                    out.push(Symbol {
                        attributes: Vec::new(),
                        visibility: c_visibility(node, source),
                        name,
                        kind: SymbolKind::Const,
                        range: range_of(node),
                        detail: String::new(),
                        container: None,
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
                        visibility: c_visibility(node, source),
                        name,
                        kind: SymbolKind::Macro,
                        range: range_of(node),
                        detail: String::new(),
                        container: None,
                        signature: String::new(),
                    });
                }
            }
        }
        _ => {}
    }
}

/// Symbols for a file-scope `declaration`: one [`SymbolKind::Function`]
/// per function declarator and one [`SymbolKind::Variable`] per other
/// declared name.
fn decl_symbols(node: &Node, source: &str, out: &mut Vec<Symbol>) {
    let mut cursor = node.walk();
    for declarator in node.children_by_field_name("declarator", &mut cursor) {
        if let Some(sym) = declarator_symbol(node, &declarator, source, true) {
            out.push(sym);
        }
    }
}

/// The symbol for one declared name: [`SymbolKind::Function`] when the
/// declarator denotes a function (possibly through pointer wrappers like
/// `int *f(void)`), [`SymbolKind::Variable`] otherwise — including
/// function-pointer declarators like `int (*fp)(int)`. `decl` is the
/// enclosing `declaration`/`function_definition` carrying the specifiers.
fn declarator_symbol(
    decl: &Node,
    declarator: &Node,
    source: &str,
    prototype: bool,
) -> Option<Symbol> {
    let name_node = declarator_name(declarator)?;
    let name = node_text(&name_node, source).to_string();
    if name.is_empty() {
        return None;
    }
    if let Some(func) = function_declarator_for(&name_node) {
        let signature = c_signature(decl, declarator, &func, source);
        Some(Symbol {
            attributes: c_attributes(decl, Some(declarator), source),
            visibility: c_visibility(decl, source),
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
            container: None,
            signature,
        })
    } else {
        let signature = c_variable_signature(decl, declarator, &name_node, source);
        Some(Symbol {
            attributes: c_attributes(decl, Some(declarator), source),
            visibility: c_visibility(decl, source),
            name,
            kind: SymbolKind::Variable,
            range: range_of(declarator),
            detail: String::new(),
            container: None,
            signature,
        })
    }
}

/// Node kinds that can wrap a declarator between the declared name and
/// its enclosing declaration.
const DECLARATOR_WRAPPERS: &[&str] = &[
    "pointer_declarator",
    "array_declarator",
    "parenthesized_declarator",
    "attributed_declarator",
    "init_declarator",
    "ms_call_modifier",
];

/// The `function_declarator` that makes `name` a function, if any.
///
/// Walks ancestors from the declared name upward: a `function_declarator`
/// reached without crossing a `parenthesized_declarator` wrapping a
/// `pointer_declarator` means a function (`int *f(void)`, `int
/// (*h(void))(int)` — the name's own `function_declarator` is hit first);
/// crossing such a parenthesized declarator means a function-pointer
/// variable (`int (*fp)(int)`).
fn function_declarator_for<'a>(name: &Node<'a>) -> Option<Node<'a>> {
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
            k if DECLARATOR_WRAPPERS.contains(&k) => {}
            _ => return None,
        }
        node = node.parent()?;
    }
}

/// A `typedef` symbol; the kind is inferred from the aliased type
/// (`struct`/`union`/`enum` specifiers map to their tag kinds, everything
/// else is [`SymbolKind::TypeAlias`]).
fn typedef_symbol(node: &Node, source: &str) -> Option<Symbol> {
    let declarator = node.child_by_field_name("declarator")?;
    let name_node = declarator_name(&declarator)?;
    let name = node_text(&name_node, source).to_string();
    if name.is_empty() {
        return None;
    }
    let type_node = node.child_by_field_name("type");
    let kind = match type_node.map(|n| n.kind()) {
        Some("struct_specifier") => SymbolKind::Struct,
        Some("union_specifier") => SymbolKind::Union,
        Some("enum_specifier") => SymbolKind::Enum,
        _ => SymbolKind::TypeAlias,
    };
    // Record the aliased type only for simple leaf declarators
    // (`typedef unsigned long size_t;`). Pointer/array/function typedefs
    // stay empty rather than recording an incomplete type.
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
        visibility: c_visibility(node, source),
        name,
        kind,
        range: range_of(node),
        detail: String::new(),
        container: None,
        signature,
    })
}

/// `static` storage class → file-local linkage (`"private"`). C has
/// no other visibility modifiers, and default `extern` linkage is
/// deliberately unrecorded (see [`Symbol::visibility`]). Shared with
/// the C++ frontend, which adds a class-scope guard.
pub(crate) fn c_visibility(node: &Node, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    let is_static = node
        .children(&mut cursor)
        .any(|c| c.kind() == "storage_class_specifier" && node_text(&c, source).trim() == "static");
    is_static.then(|| "private".to_string())
}

/// The declared name node inside a declarator, descending through
/// pointer/array/function/parenthesized wrappers to the leaf identifier.
/// `primitive_type` counts as a leaf because the grammar permits it in
/// typedef-declarator position (`typedef unsigned long size_t;` parses
/// `size_t` as a `primitive_type` node).
fn declarator_name<'a>(node: &Node<'a>) -> Option<Node<'a>> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    match node.kind() {
        "identifier" | "type_identifier" | "field_identifier" | "primitive_type" => Some(*node),
        _ => {
            if let Some(d) = node.child_by_field_name("declarator") {
                return declarator_name(&d);
            }
            // `parenthesized_declarator`/`attributed_declarator` carry no
            // `declarator` field; descend into the first named child.
            let mut cursor = node.walk();
            let child = node.children(&mut cursor).find(|c| c.is_named());
            child.and_then(|c| declarator_name(&c))
        }
    }
}

/// Declaration-specifier node kinds that make up a function's return
/// type prefix (qualifiers, storage class, and the type specifier
/// itself). Collected from the declaration's children before the
/// declarator so `const`/`static` are preserved and multi-declarator
/// statements (`int f(), g();`) do not leak the previous declarator.
const SPECIFIER_KINDS: &[&str] = &[
    "type_qualifier",
    "storage_class_specifier",
    "primitive_type",
    "sized_type_specifier",
    "struct_specifier",
    "union_specifier",
    "enum_specifier",
    "macro_type_specifier",
    "type_identifier",
    "ms_declspec_modifier",
    "attribute_specifier",
    "attribute_declaration",
];

/// `<declaration specifiers> (<parameters>)` signature,
/// whitespace-normalized, e.g. `const char (const char *s)`. `decl` is
/// the enclosing declaration (specifier prefix is collected from its
/// children before `declarator`); `func` is the name's own
/// `function_declarator`, which supplies the `parameters` text.
fn c_signature(decl: &Node, declarator: &Node, func: &Node, source: &str) -> String {
    signature_for(decl, declarator, func, source, SPECIFIER_KINDS)
}

/// [`c_signature`] with an explicit specifier-kind set (see
/// [`specifier_prefix_with`]).
pub(crate) fn signature_for(
    decl: &Node,
    declarator: &Node,
    func: &Node,
    source: &str,
    kinds: &[&str],
) -> String {
    let ret = specifier_prefix_with(decl, declarator, source, kinds);
    let params = func
        .child_by_field_name("parameters")
        .map(|n| normalize_ws(node_text(&n, source)))
        .unwrap_or_default();
    if ret.is_empty() {
        params
    } else if params.is_empty() {
        ret
    } else {
        format!("{ret} {params}")
    }
}

/// `<declaration specifiers> <declarator-without-name>` signature for a
/// variable, whitespace-normalized, e.g. `int`, `static const int`,
/// `char *`, `int [4]`, or `int (*)(int)` for a function pointer.
fn c_variable_signature(decl: &Node, declarator: &Node, name: &Node, source: &str) -> String {
    variable_signature_for(decl, declarator, name, source, SPECIFIER_KINDS)
}

/// [`c_variable_signature`] with an explicit specifier-kind set (see
/// [`specifier_prefix_with`]).
pub(crate) fn variable_signature_for(
    decl: &Node,
    declarator: &Node,
    name: &Node,
    source: &str,
    kinds: &[&str],
) -> String {
    let spec = specifier_prefix_with(decl, declarator, source, kinds);
    let skeleton = declarator_skeleton(declarator, name, source);
    match (spec.is_empty(), skeleton.is_empty()) {
        (true, true) => String::new(),
        (true, false) => skeleton,
        (false, true) => spec,
        (false, false) => format!("{spec} {skeleton}"),
    }
}

/// Declaration-specifier text preceding `declarator`, joined with
/// single spaces. Struct/union/enum/class specifiers contribute only
/// their tag (`struct Point`), not an inline body. `kinds` selects the
/// specifier vocabulary — the C frontend passes [`SPECIFIER_KINDS`],
/// C++ passes its wider set.
pub(crate) fn specifier_prefix_with(
    decl: &Node,
    declarator: &Node,
    source: &str,
    kinds: &[&str],
) -> String {
    let mut parts = Vec::new();
    let mut cursor = decl.walk();
    for child in decl.children(&mut cursor) {
        if child.id() == declarator.id() {
            break;
        }
        if kinds.contains(&child.kind()) {
            parts.push(specifier_text(&child, source));
        }
    }
    parts.join(" ")
}

/// Text for one declaration specifier. Tag specifiers collapse to
/// `struct|union|enum Name` (or the bare keyword for anonymous tags) so
/// inline bodies do not leak into signatures.
pub(crate) fn specifier_text(node: &Node, source: &str) -> String {
    let keyword = match node.kind() {
        "struct_specifier" => Some("struct"),
        "union_specifier" => Some("union"),
        "enum_specifier" => Some("enum"),
        "class_specifier" => Some("class"),
        _ => None,
    };
    let Some(keyword) = keyword else {
        return normalize_ws(node_text(node, source));
    };
    match node.child_by_field_name("name") {
        Some(name) if !node_text(&name, source).trim().is_empty() => {
            format!("{keyword} {}", node_text(&name, source).trim())
        }
        _ => keyword.to_string(),
    }
}

/// The declarator node that carries the declared type, skipping
/// initializers (`int x = 1`) and attributed wrappers.
pub(crate) fn type_declarator<'a>(node: &Node<'a>) -> Node<'a> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return *node;
    }
    match node.kind() {
        "init_declarator" | "attributed_declarator" => node
            .child_by_field_name("declarator")
            .map(|d| type_declarator(&d))
            .unwrap_or(*node),
        _ => *node,
    }
}

/// Declarator text with the declared name removed: `*p` -> `*`,
/// `scores[4]` -> `[4]`, `(*fp)(int)` -> `(*)(int)`.
pub(crate) fn declarator_skeleton(declarator: &Node, name: &Node, source: &str) -> String {
    let ty = type_declarator(declarator);
    let text = node_text(&ty, source);
    let start = name.start_byte().saturating_sub(ty.start_byte());
    let end = name.end_byte().saturating_sub(ty.start_byte());
    if start > text.len() || end > text.len() || start > end {
        return normalize_ws(text);
    }
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..start]);
    out.push_str(&text[end..]);
    normalize_ws(&out)
}

/// Collapse all whitespace runs to single spaces for stable comparison.
pub(crate) fn normalize_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `Symbol::attributes` for a C declaration: `[[...]]`
/// `attribute_declaration` and `__attribute__((...))`
/// `attribute_specifier` children of `decl`, plus `attribute_declaration`s
/// inside `declarator` wrappers (`int g [[maybe_unused]](void)`).
/// Shared with the C++ frontend, which uses the same grammar node kinds.
///
/// Normalized forms: `maybe_unused`, `gnu::maybe_unused`,
/// `deprecated("reason")`, `unused`, `format(printf, 1, 2)`.
pub(crate) fn c_attributes(decl: &Node, declarator: Option<&Node>, source: &str) -> Vec<String> {
    let mut attrs = Vec::new();
    let mut cursor = decl.walk();
    for child in decl.named_children(&mut cursor) {
        match child.kind() {
            "attribute_declaration" => collect_attribute_declaration(&child, source, &mut attrs),
            "attribute_specifier" => collect_attribute_specifier(&child, source, &mut attrs),
            _ => {}
        }
    }
    if let Some(d) = declarator {
        collect_declarator_attributes(d, source, &mut attrs);
    }
    attrs
}

/// `attribute_declaration` nodes inside a declarator subtree, skipping
/// parameter lists — `int f(int p [[maybe_unused]])` marks the
/// parameter, not the function.
fn collect_declarator_attributes(node: &Node, source: &str, out: &mut Vec<String>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "attribute_declaration" => {
            collect_attribute_declaration(node, source, out);
            return;
        }
        "parameter_list" | "parameter_declaration" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_declarator_attributes(&child, source, out);
    }
}

/// One `[[...]]` group: each `attribute` child records
/// `name`/`prefix::name` plus its optional argument list.
fn collect_attribute_declaration(node: &Node, source: &str, out: &mut Vec<String>) {
    let mut cursor = node.walk();
    for attr in node.named_children(&mut cursor) {
        if attr.kind() != "attribute" {
            continue;
        }
        let Some(name) = attr
            .child_by_field_name("name")
            .map(|n| node_text(&n, source).trim().to_string())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let head = match attr
            .child_by_field_name("prefix")
            .map(|n| node_text(&n, source).trim())
            .filter(|s| !s.is_empty())
        {
            Some(prefix) => format!("{prefix}::{name}"),
            None => name,
        };
        let mut child_cursor = attr.walk();
        let args = attr
            .named_children(&mut child_cursor)
            .find(|c| c.kind() == "argument_list")
            .map(|c| normalize_ws(node_text(&c, source)))
            .unwrap_or_default();
        push_attribute(out, format!("{head}{args}"));
    }
}

/// `__attribute__((...))`: each top-level argument inside the argument
/// list becomes one attribute entry (`unused`, `format(printf, 1, 2)`).
fn collect_attribute_specifier(node: &Node, source: &str, out: &mut Vec<String>) {
    let mut cursor = node.walk();
    let Some(args) = node
        .named_children(&mut cursor)
        .find(|c| c.kind() == "argument_list")
    else {
        return;
    };
    let mut inner = args.walk();
    for arg in args.named_children(&mut inner) {
        match arg.kind() {
            "identifier" => push_attribute(out, node_text(&arg, source).trim().to_string()),
            "call_expression" => {
                push_attribute(out, normalize_ws(node_text(&arg, source)));
            }
            _ => {}
        }
    }
}

fn push_attribute(out: &mut Vec<String>, attr: String) {
    if !attr.is_empty() && !out.contains(&attr) {
        out.push(attr);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/c-sample")
            .join(rel)
    }

    #[test]
    fn parses_fixture_functions_and_types() {
        let f = CFile::parse(&fixture("src/main.c")).unwrap();
        assert!(!f.has_error());
        let symbols = f.symbols();
        let main = symbols
            .iter()
            .find(|s| s.kind == SymbolKind::Function && s.name == "main")
            .expect("main function");
        assert_eq!(main.signature, "int (void)");
        assert!(symbols
            .iter()
            .any(|s| s.kind == SymbolKind::Function && s.name == "helper"));
        // Macro definitions are symbols too.
        assert!(symbols
            .iter()
            .any(|s| s.kind == SymbolKind::Macro && s.name == "MAX_LINE"));

        let t = CFile::parse(&fixture("src/transform.c")).unwrap();
        let tsymbols = t.symbols();
        assert!(tsymbols.iter().any(|s| s.kind == SymbolKind::Function
            && s.name == "transform_record"
            && s.signature == "const char (const char *s)"));

        let h = CFile::parse(&fixture("include/transform.h")).unwrap();
        let hsymbols = h.symbols();
        assert!(hsymbols
            .iter()
            .any(|s| s.kind == SymbolKind::Struct && s.name == "record"));
        let proto = hsymbols
            .iter()
            .find(|s| s.kind == SymbolKind::Function && s.name == "transform_record")
            .expect("transform_record prototype");
        assert_eq!(proto.detail, "prototype");
        assert!(hsymbols
            .iter()
            .any(|s| s.kind == SymbolKind::Macro && s.name == "TRANSFORM_H"));
    }

    #[test]
    fn extracts_comments() {
        let f = CFile::parse(&fixture("src/transform.c")).unwrap();
        let comments = f.comments();
        assert!(comments
            .iter()
            .any(|c| c.text.contains("Record transformation")));
    }

    #[test]
    fn detects_syntax_errors_without_failing() {
        let f = CFile::parse_str(
            PathBuf::from("broken.c"),
            "int ok(void) { return 0; }\nint broken( {\n".to_string(),
        );
        assert!(f.has_error());
        assert!(f.symbols().iter().any(|s| s.name == "ok"));
    }

    #[test]
    fn extracts_include_imports() {
        let src = "#include <stdio.h>\n#include \"local.h\"\n";
        let f = CFile::parse_str(PathBuf::from("t.c"), src.to_string());
        let imports = f.imports();
        let modules: Vec<&str> = imports.iter().map(|i| i.module.as_str()).collect();
        assert_eq!(modules, vec!["stdio.h", "local.h"]);
        assert!(imports
            .iter()
            .all(|i| i.range.end_byte > i.range.start_byte));
    }

    #[test]
    fn classifies_function_declarators_and_pointers() {
        let src =
            "int (*fp)(int);\nint *g(int);\nint (*h(void))(int);\nchar *k(void) { return 0; }\n";
        let f = CFile::parse_str(PathBuf::from("t.c"), src.to_string());
        let symbols = f.symbols();
        let kind_of = |name: &str| {
            symbols
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.kind)
                .unwrap_or_else(|| panic!("missing symbol {name}"))
        };
        // `(*fp)(int)` is a function pointer -> Variable.
        assert_eq!(kind_of("fp"), SymbolKind::Variable);
        let fp = symbols.iter().find(|s| s.name == "fp").unwrap();
        assert_eq!(fp.signature, "int (*)(int)");
        // `*g(int)` and `(*h(void))(int)` declare functions.
        assert_eq!(kind_of("g"), SymbolKind::Function);
        assert_eq!(kind_of("h"), SymbolKind::Function);
        assert_eq!(kind_of("k"), SymbolKind::Function);
        let g = symbols.iter().find(|s| s.name == "g").unwrap();
        assert_eq!(g.signature, "int (int)");
        let k = symbols.iter().find(|s| s.name == "k").unwrap();
        assert_eq!(k.signature, "char (void)");
    }

    #[test]
    fn classifies_type_kinds() {
        let src = "struct Point { int x; int y; };\nunion U { int i; float f; };\nenum Color { RED, GREEN };\ntypedef struct Point Point;\ntypedef unsigned long size_t;\ntypedef int (*handler)(int);\n#define MAX(a,b) ((a)>(b)?(a):(b))\n";
        let f = CFile::parse_str(PathBuf::from("t.c"), src.to_string());
        let symbols = f.symbols();
        let kind_of = |name: &str| {
            symbols
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.kind)
                .unwrap_or_else(|| panic!("missing symbol {name}"))
        };
        assert_eq!(kind_of("Point"), SymbolKind::Struct);
        assert_eq!(kind_of("U"), SymbolKind::Union);
        assert_eq!(kind_of("Color"), SymbolKind::Enum);
        assert_eq!(kind_of("RED"), SymbolKind::Const);
        // `Point` typedef of a struct specifier -> Struct; `size_t` -> alias.
        let typedefs: Vec<_> = symbols
            .iter()
            .filter(|s| s.name == "Point" || s.name == "size_t")
            .map(|s| (s.name.as_str(), s.kind))
            .collect();
        assert!(typedefs.contains(&("Point", SymbolKind::Struct)));
        assert!(typedefs.contains(&("size_t", SymbolKind::TypeAlias)));
        let signature_of = |name: &str| {
            symbols
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.signature.as_str())
                .unwrap_or_else(|| panic!("missing symbol {name}"))
        };
        assert_eq!(signature_of("size_t"), "unsigned long");
        // Function-pointer typedefs keep an empty signature rather than
        // recording only the return type.
        assert_eq!(signature_of("handler"), "");
        assert!(symbols
            .iter()
            .any(|s| s.name == "Point" && s.signature == "struct Point"));
        assert_eq!(kind_of("MAX"), SymbolKind::Macro);
    }

    #[test]
    fn emits_file_scope_variables_but_not_locals() {
        let src = "int g;\nstatic const int LIMIT = 10;\nchar *name;\nint scores[4];\nint f(void) {\n\tint local = 0;\n\treturn local;\n}\n";
        let f = CFile::parse_str(PathBuf::from("t.c"), src.to_string());
        let symbols = f.symbols();
        let signature_of = |name: &str| {
            symbols
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.signature.as_str())
                .unwrap_or_else(|| panic!("missing symbol {name}"))
        };
        assert!(symbols
            .iter()
            .any(|s| s.name == "g" && s.kind == SymbolKind::Variable));
        assert!(symbols
            .iter()
            .any(|s| s.name == "LIMIT" && s.kind == SymbolKind::Variable));
        assert!(!symbols.iter().any(|s| s.name == "local"));
        assert_eq!(signature_of("g"), "int");
        assert_eq!(signature_of("LIMIT"), "static const int");
        assert_eq!(signature_of("name"), "char *");
        assert_eq!(signature_of("scores"), "int [4]");
    }

    #[test]
    fn extracts_call_sites_with_selectors() {
        let src = "#include <stdio.h>\nstruct Rec { int v; };\nvoid log_it(struct Rec *r);\nint add(int a, int b) { return a + b; }\nint run(struct Rec *r) {\n\tint x = add(1, 2);\n\tlog_it(r);\n\tr->log_it(r);\n\treturn x;\n}\n";
        let f = CFile::parse_str(PathBuf::from("t.c"), src.to_string());
        let calls = f.call_sites();
        let run = calls
            .iter()
            .find(|c| c.name == "run")
            .expect("run function calls");
        let callees: Vec<String> = run
            .calls
            .iter()
            .map(|c| match &c.callee {
                Callee::Path(p) => p.clone(),
                Callee::Method { receiver, name } => format!("{receiver}.{name}"),
            })
            .collect();
        assert!(callees.iter().any(|c| c == "add"));
        assert!(callees.iter().any(|c| c == "log_it"));
        assert!(callees.iter().any(|c| c == "r.log_it"));
        // add's own body has no calls.
        let add_calls = calls.iter().find(|c| c.name == "add").unwrap();
        assert!(add_calls.calls.is_empty());
    }

    #[test]
    fn semantic_model_collects_file_semantics() {
        let src = "// File docs.\n#include <stdio.h>\n\n// Add sums.\nint add(int a, int b) { return a + b; }\n";
        let f = CFile::parse_str(PathBuf::from("t.c"), src.to_string());
        let model = f.semantic_model();
        assert_eq!(model.language, Language::C);
        assert!(model.symbols.iter().any(|s| s.name == "add"));
        assert_eq!(model.imports.len(), 1);
        assert_eq!(model.file_doc, "File docs.\nAdd sums.");
        let add_idx = model.symbols.iter().position(|s| s.name == "add").unwrap();
        assert_eq!(model.symbol_docs[add_idx].as_deref(), Some("Add sums."));
    }

    #[test]
    fn semantic_model_reports_include_next_as_unsupported() {
        let src = "#include_next <foo.h>\nint f(void) { return 0; }\n";
        let f = CFile::parse_str(PathBuf::from("t.c"), src.to_string());
        let model = f.semantic_model();
        assert!(model
            .diagnostics
            .iter()
            .any(|d| d.kind == strata_core::diagnostics::DiagnosticKind::UnsupportedConstruct));
        // Ordinary includes produce no unsupported-construct diagnostics.
        let f = CFile::parse_str(
            PathBuf::from("t.c"),
            "#include <stdio.h>\nint f(void) { return 0; }\n".to_string(),
        );
        assert!(!f
            .semantic_model()
            .diagnostics
            .iter()
            .any(|d| d.kind == strata_core::diagnostics::DiagnosticKind::UnsupportedConstruct));
    }

    #[test]
    fn visibility_marks_static_only() {
        let f = CFile::parse_str(
            PathBuf::from("t.c"),
            "static int hidden(void) { return 0; }\nint exported(void) { return 0; }\n".to_string(),
        );
        let vis_of = |name: &str| {
            f.symbols()
                .iter()
                .find(|s| s.name == name)
                .unwrap_or_else(|| panic!("{name}"))
                .visibility
                .clone()
        };
        assert_eq!(vis_of("hidden").as_deref(), Some("private"));
        // Default extern linkage is deliberately unrecorded.
        assert_eq!(vis_of("exported"), None);
    }

    #[test]
    fn attributes_record_gnu_and_c23_forms() {
        let f = CFile::parse_str(
            PathBuf::from("t.c"),
            "__attribute__((unused)) static int f(void) { return 0; }\nint g [[maybe_unused]] (void);\n__attribute__((unused, format(printf, 1, 2))) int h(void) { return 0; }\n"
                .to_string(),
        );
        let attrs_of = |name: &str| {
            f.symbols()
                .iter()
                .find(|s| s.name == name)
                .unwrap_or_else(|| panic!("{name}"))
                .attributes
                .clone()
        };
        assert_eq!(attrs_of("f"), vec!["unused".to_string()]);
        assert_eq!(attrs_of("g"), vec!["maybe_unused".to_string()]);
        assert_eq!(
            attrs_of("h"),
            vec!["unused".to_string(), "format(printf, 1, 2)".to_string()]
        );
    }
}

#[cfg(test)]
mod depth_tests {
    use super::*;
    use std::path::PathBuf;

    const DEPTH: usize = 20_000;

    fn deep_file() -> CFile {
        let mut src = String::from("int f(void) { return ");
        src.push_str(&"(".repeat(DEPTH));
        src.push('1');
        src.push_str(&")".repeat(DEPTH));
        src.push_str("; }");
        CFile::parse_str(PathBuf::from("deep.c"), src)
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
