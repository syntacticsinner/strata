//! Rust language frontend.
//!
//! Tier 1 (syntax parsing via tree-sitter) and Tier 2 (local semantics:
//! symbol declarations, imports, comments) are implemented. Tier 3
//! cross-file resolution is not yet implemented; results declare their
//! tier per `docs/architecture/frontend-model.md`.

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

/// A parsed Rust source file. Owns the tree-sitter tree and source text.
pub struct RustFile {
    path: PathBuf,
    source: String,
    tree: Tree,
}

impl RustFile {
    /// Parse a Rust source file from disk.
    pub fn parse(path: &Path) -> io::Result<Self> {
        let source = fs::read_to_string(path)?;
        Ok(Self::parse_str(path.to_path_buf(), source))
    }

    /// Parse in-memory source.
    pub fn parse_str(path: PathBuf, source: String) -> Self {
        let mut parser = Parser::new();
        let language: tree_sitter::Language = tree_sitter_rust::LANGUAGE.into();
        // Parser construction with a valid grammar cannot fail in practice.
        parser
            .set_language(&language)
            .expect("rust grammar must load");
        let tree = parser.parse(&source, None).expect("parse must succeed");
        RustFile { path, source, tree }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the parse tree contains syntax errors (error recovery was
    /// needed). Tier 1 requires graceful handling of malformed input.
    pub fn has_error(&self) -> bool {
        self.tree.root_node().has_error()
    }

    /// Structured parse diagnostics (roadmap 2E/E3): `ERROR` nodes and
    /// missing tokens with source locations.
    pub fn diagnostics(&self) -> Vec<strata_core::diagnostics::Diagnostic> {
        crate::diagnostics::tree_diagnostics(&self.tree, &self.path, &self.source, "rust")
    }

    /// The syntax tree's root node kind (e.g. `source_file`).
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
    ///
    /// `Symbol::container` carries the enclosing scope qualifier:
    /// `mod`/`impl`/`trait` names and self types, and enclosing function
    /// names for items declared inside bodies — `::`-joined, matching
    /// [`FunctionCalls::container`].
    ///
    /// `Symbol::attributes` carries the item's outer `#[...]`
    /// attributes plus test-context gates (`#[cfg(test)]`-family
    /// attributes, per [`strata_core::semantic_model::is_test_marker_attribute`])
    /// inherited from enclosing `mod`/`impl`/`trait`/`fn` scopes — an
    /// item inside `#[cfg(test)] mod tests` only exists under test
    /// configuration, so the gate is recorded on every nested symbol.
    pub fn symbols(&self) -> Vec<Symbol> {
        let mut out = Vec::new();
        let mut scopes = Vec::new();
        let mut test_gates = Vec::new();
        collect_rust_symbols(
            self.tree.root_node(),
            &self.source,
            &mut scopes,
            &mut test_gates,
            &mut out,
        );
        out
    }

    /// Names of file-level `mod name;` declarations (excludes inline
    /// `mod name { ... }` bodies). Used for crate/module tree construction.
    pub fn module_decls(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "mod_item"
                && node.child_by_field_name("body").is_none()
                && node
                    .child_by_field_name("name")
                    .is_some_and(|n| !node_text(&n, &self.source).is_empty())
            {
                if let Some(name) = node.child_by_field_name("name") {
                    out.push(node_text(&name, &self.source).to_string());
                }
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                stack.push(child);
            }
        }
        out.reverse();
        out
    }

    /// All comments in the file, in source order (Tier 1).
    pub fn comments(&self) -> Vec<Comment> {
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            if matches!(node.kind(), "line_comment" | "block_comment") {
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

    /// All `use` declarations in the file, in source order, lowered to
    /// the canonical [`Import`] form (Tier 2).
    ///
    /// Use trees are expanded to single paths (`use a::{b, c}` yields one
    /// import per path) and each path lowers as `from <prefix> import
    /// <last segment>`: `use a::b::c` gives module `a::b` and name `c`;
    /// `use a::b as d` gives name `b` aliased `d`; `use a::*` gives a
    /// wildcard import of `a`. Crate-root paths (`use foo;`) have an
    /// empty `module`. `self`/`super`/`crate` prefixes are kept verbatim
    /// in `module` — resolution is the project layer's job.
    pub fn imports(&self) -> Vec<Import> {
        // Collect declaration nodes first so each declaration's expanded
        // paths stay in order (the shared stack walk yields reverse order).
        let mut decls = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "use_declaration" {
                decls.push(node);
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                stack.push(child);
            }
        }
        decls.reverse();

        let mut out = Vec::new();
        for node in decls {
            let text = node_text(&node, &self.source).trim();
            let path = text
                .strip_prefix("use")
                .unwrap_or(text)
                .trim_end_matches(';')
                .trim();
            let range = range_of(&node);
            for single in crate::project::split_use_paths(path) {
                if let Some(import) = rust_import(&single, range) {
                    out.push(import);
                }
            }
        }
        out
    }

    /// Raw `cfg(...)` predicate expressions from attributes applicable to
    /// `node`, innermost first.
    ///
    /// This includes outer `#[cfg]` attributes on enclosing items (for
    /// example an `impl` or `mod` gate applies to the functions inside
    /// it) and inner `#![cfg]` attributes on enclosing `source_file` /
    /// `declaration_list` containers. `#[cfg_attr(P, ..., cfg(Q), ...)]`
    /// contributes `Q`: the item is absent only where `P` holds and `Q`
    /// fails, so requiring `Q`'s constraints is a sound under-
    /// approximation (facts are never claimed for configurations where
    /// the item is cfg'd out); the guard `P` is not modeled.
    pub fn cfg_predicates_for(&self, node: &Node) -> Vec<String> {
        let mut predicates = Vec::new();
        let mut current = Some(*node);
        while let Some(item) = current {
            predicates.extend(immediate_cfg_predicates(&item, &self.source));
            if matches!(item.kind(), "source_file" | "declaration_list") {
                predicates.extend(inner_cfg_predicates(&item, &self.source));
            }
            current = item.parent();
        }
        predicates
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
            "rust.parse_error".to_string(),
            serde_json::json!(self.has_error()),
        );
        SemanticFile {
            schema_version: SEMANTIC_SCHEMA_VERSION,
            language: Language::Rust,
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

    /// Call expressions grouped by enclosing `function_item`.
    ///
    /// Every `function_item` — free functions, impl methods, and nested
    /// functions — gets its own entry. Calls inside nested items are
    /// attributed to the nested function; calls inside closures are
    /// attributed to the enclosing function. Macro invocations
    /// (`format!`, `writeln!`, ...) are not call expressions and are
    /// not recorded.
    pub fn call_sites(&self) -> Vec<FunctionCalls> {
        let mut funcs = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "function_item" {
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
                let name = func
                    .child_by_field_name("name")
                    .map(|n| node_text(&n, &self.source).to_string())
                    .unwrap_or_else(|| "<anonymous>".to_string());
                let mut calls = Vec::new();
                if let Some(body) = func.child_by_field_name("body") {
                    collect_calls(body, &self.source, &mut calls);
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

    /// The `function_item` node spanning `range` — as reported by
    /// [`FunctionCalls::range`] or a function [`Symbol::range`] — or
    /// `None` when no such node exists.
    ///
    /// Uses `descendant_for_byte_range` (O(depth)) rather than a
    /// whole-tree walk: call-graph construction queries this once per
    /// call edge, so the previous O(nodes) scan dominated `strata
    /// concepts`/`calls` on large crates (roadmap 4.1).
    pub fn function_node(&self, range: &TextRange) -> Option<Node<'_>> {
        self.tree
            .root_node()
            .descendant_for_byte_range(range.start_byte, range.end_byte)
            .filter(|n| {
                n.kind() == "function_item"
                    && n.start_byte() == range.start_byte
                    && n.end_byte() == range.end_byte
            })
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

/// Depth-first collection of `call_expression` nodes. Nested items
/// (including nested `function_item`s) are skipped — they produce their
/// own `FunctionCalls` entries — while closures are descended into so
/// their calls are attributed to the enclosing function.
fn collect_calls(node: Node, source: &str, out: &mut Vec<CallSite>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if node.kind() == "call_expression" {
        if let Some(callee) = callee_for(&node, source) {
            out.push(CallSite {
                callee,
                range: range_of(&node),
            });
        }
    }
    if is_nested_item(node.kind()) {
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_calls(child, source, out);
    }
}

fn is_nested_item(kind: &str) -> bool {
    matches!(
        kind,
        "function_item"
            | "struct_item"
            | "enum_item"
            | "union_item"
            | "trait_item"
            | "impl_item"
            | "mod_item"
            | "use_declaration"
            | "const_item"
            | "static_item"
            | "type_item"
            | "macro_definition"
            | "extern_crate_declaration"
    )
}

fn callee_for(call: &Node, source: &str) -> Option<Callee> {
    let f = call.child_by_field_name("function")?;
    if f.kind() == "field_expression" {
        let receiver = f
            .child_by_field_name("value")
            .map(|n| node_text(&n, source).trim().to_string())
            .unwrap_or_default();
        let name = f
            .child_by_field_name("field")
            .map(|n| node_text(&n, source).to_string())
            .unwrap_or_default();
        if name.is_empty() {
            return None;
        }
        Some(Callee::Method { receiver, name })
    } else {
        let text = node_text(&f, source).trim();
        if text.is_empty() {
            None
        } else {
            Some(Callee::Path(text.to_string()))
        }
    }
}

/// Whether a comment is a Rust doc comment (`///` or `//!`).
fn is_doc_comment(text: &str) -> bool {
    text.starts_with("///") || text.starts_with("//!")
}

/// Lower one expanded `use` path to a canonical [`Import`]. The last
/// `::` segment becomes an imported name and the prefix the module;
/// paths without `::` import from the crate root (empty `module`).
fn rust_import(path: &str, range: TextRange) -> Option<Import> {
    let (path, alias) = crate::project::split_use_alias(path.trim());
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    if let Some(module) = path.strip_suffix("::*") {
        return Some(Import {
            module: module.to_string(),
            alias: None,
            names: Vec::new(),
            level: 0,
            wildcard: true,
            range,
        });
    }
    let (module, name) = match path.rfind("::") {
        Some(pos) => (path[..pos].to_string(), path[pos + 2..].to_string()),
        None => (String::new(), path.to_string()),
    };
    Some(Import {
        module,
        alias: None,
        names: vec![ImportedName { name, alias }],
        level: 0,
        wildcard: false,
        range,
    })
}

/// `#[cfg]` predicates from `attribute_item`s immediately preceding `node`.
fn immediate_cfg_predicates(node: &Node, source: &str) -> Vec<String> {
    let mut predicates = Vec::new();
    let mut current = node.prev_named_sibling();
    while let Some(sibling) = current {
        match sibling.kind() {
            "attribute_item" => {
                predicates.extend(attribute_cfg_predicates(&sibling, source));
            }
            "line_comment" | "block_comment" => {}
            _ => break,
        }
        current = sibling.prev_named_sibling();
    }
    predicates.reverse();
    predicates
}

/// Outer `#[...]` attribute texts immediately preceding `node`, in
/// source order, whitespace-normalized (`test`, `cfg(test)`,
/// `derive(Debug, Clone)`, ...). Doc comments are plain comments in
/// the grammar and are not attributes.
fn immediate_attributes(node: &Node, source: &str) -> Vec<String> {
    let mut attrs = Vec::new();
    let mut current = node.prev_named_sibling();
    while let Some(sibling) = current {
        match sibling.kind() {
            "attribute_item" => {
                let mut cursor = sibling.walk();
                let attr = sibling
                    .named_children(&mut cursor)
                    .find(|n| n.kind() == "attribute");
                if let Some(attr) = attr {
                    let text = normalize_ws(node_text(&attr, source));
                    if !text.is_empty() {
                        attrs.push(text);
                    }
                };
            }
            "line_comment" | "block_comment" => {}
            _ => break,
        }
        current = sibling.prev_named_sibling();
    }
    attrs.reverse();
    attrs
}

/// `cfg(...)` predicate expressions from `inner_attribute_item` children
/// of a `source_file` or `declaration_list` container.
fn inner_cfg_predicates(container: &Node, source: &str) -> Vec<String> {
    let mut predicates = Vec::new();
    let mut cursor = container.walk();
    for child in container.children(&mut cursor) {
        if child.kind() == "inner_attribute_item" {
            predicates.extend(attribute_cfg_predicates(&child, source));
        }
    }
    predicates
}

/// `cfg(...)` predicate expressions contributed by one attribute item
/// (`#[...]` or `#![...]`). For `#[cfg(P)]` this is `P`; for
/// `#[cfg_attr(G, attr1, ...)]` it is the inner expression of each
/// applied `cfg(...)` attribute (recursively for nested `cfg_attr`),
/// since those are the conditions under which the item is gated out.
/// Other attributes contribute nothing.
fn attribute_cfg_predicates(attr_item: &Node, source: &str) -> Vec<String> {
    let mut cursor = attr_item.walk();
    let Some(attr) = attr_item
        .named_children(&mut cursor)
        .find(|n| n.kind() == "attribute")
    else {
        return Vec::new();
    };
    let text = node_text(&attr, source).trim();
    if let Some(inner) = call_inner(text, "cfg") {
        return vec![inner];
    }
    if let Some(args) = call_inner(text, "cfg_attr") {
        let mut predicates = Vec::new();
        cfg_attr_applied_predicates(&args, &mut predicates);
        return predicates;
    }
    Vec::new()
}

/// Strip a `name(...)` wrapper, returning the inner text. Returns `None`
/// when `text` does not start with `name` followed by a parenthesized
/// argument list.
fn call_inner(text: &str, name: &str) -> Option<String> {
    let rest = text.strip_prefix(name)?.trim_start();
    let inner = rest.strip_prefix('(')?.strip_suffix(')')?;
    Some(inner.trim().to_string())
}

/// Collect the inner expressions of `cfg(...)` attributes applied by a
/// `cfg_attr` argument list (`G, attr1, ...`). The first top-level
/// argument is the guard predicate and is skipped; non-`cfg` attributes
/// (e.g. `derive`) are ignored; nested `cfg_attr` recurses.
fn cfg_attr_applied_predicates(args: &str, out: &mut Vec<String>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    let mut segments = split_top_level_commas(args).into_iter();
    segments.next();
    for segment in segments {
        let segment = segment.trim();
        if let Some(inner) = call_inner(segment, "cfg") {
            out.push(inner);
        } else if let Some(inner) = call_inner(segment, "cfg_attr") {
            cfg_attr_applied_predicates(&inner, out);
        }
    }
}

/// Split on commas that are not nested inside parens/brackets/braces or
/// string literals.
fn split_top_level_commas(input: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escaped = false;
    let mut start = 0;
    for (i, c) in input.char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(input[start..i].to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(input[start..].to_string());
    parts
}

fn node_text<'a>(node: &Node, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or("")
}

/// Depth-first collection of symbol declarations with their enclosing
/// scope qualifiers. Scope-creating nodes (`mod_item`, `impl_item`,
/// `trait_item`, `function_item`) push their qualifier before descending
/// so nested declarations record `Symbol::container`. `test_gates`
/// carries test-marker attributes (`#[cfg(test)]`-family) inherited
/// from enclosing scopes so nested symbols record their effective test
/// context in `Symbol::attributes`.
fn collect_rust_symbols(
    node: Node,
    source: &str,
    scopes: &mut Vec<String>,
    test_gates: &mut Vec<String>,
    out: &mut Vec<Symbol>,
) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if let Some(mut sym) = symbol_for_node(&node, source, test_gates) {
        sym.container = if scopes.is_empty() {
            None
        } else {
            Some(scopes.join("::"))
        };
        out.push(sym);
    }
    let scope = rust_scope_name(&node, source);
    let mut pushed_gates = 0usize;
    if let Some(name) = &scope {
        scopes.push(name.clone());
        for attr in immediate_attributes(&node, source) {
            if strata_core::semantic_model::is_test_marker_attribute(&attr)
                && !test_gates.contains(&attr)
            {
                test_gates.push(attr);
                pushed_gates += 1;
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_rust_symbols(child, source, scopes, test_gates, out);
    }
    if scope.is_some() {
        scopes.pop();
        test_gates.truncate(test_gates.len() - pushed_gates);
    }
}

/// The scope qualifier a node contributes to nested symbols, if any:
/// `mod`/`trait` names, `impl` self types (`impl Trait for Type` scopes
/// by `Type`), and function names for items declared inside bodies.
fn rust_scope_name(node: &Node, source: &str) -> Option<String> {
    let name = match node.kind() {
        "mod_item" | "trait_item" | "function_item" | "enum_item" => node
            .child_by_field_name("name")
            .map(|n| node_text(&n, source).trim().to_string())
            .unwrap_or_default(),
        "impl_item" => node
            .child_by_field_name("type")
            .map(|n| node_text(&n, source).trim().to_string())
            .unwrap_or_default(),
        _ => return None,
    };
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

fn symbol_for_node(node: &Node, source: &str, inherited: &[String]) -> Option<Symbol> {
    let kind = match node.kind() {
        "function_item" => SymbolKind::Function,
        "struct_item" => SymbolKind::Struct,
        "enum_item" => SymbolKind::Enum,
        "union_item" => SymbolKind::Union,
        "trait_item" => SymbolKind::Trait,
        "impl_item" => SymbolKind::Impl,
        "mod_item" => SymbolKind::Module,
        "use_declaration" => SymbolKind::Use,
        "const_item" => SymbolKind::Const,
        "static_item" => SymbolKind::Static,
        "type_item" => SymbolKind::TypeAlias,
        "macro_definition" => SymbolKind::Macro,
        // X12 prerequisite: enum variants become `variant` symbols
        // whose `container` is the enum's qualified name (enum_item
        // pushes a scope in `rust_scope_name`).
        "enum_variant" => SymbolKind::Variant,
        _ => return None,
    };

    let (name, detail) = match kind {
        SymbolKind::Impl => {
            // impl blocks have no `name` field; use the self type.
            let detail = node
                .child_by_field_name("type")
                .map(|n| node_text(&n, source).to_string())
                .unwrap_or_default();
            (detail.clone(), detail)
        }
        SymbolKind::Use => {
            // Strip `use` prefix and trailing `;` for a readable path.
            let text = node_text(node, source).trim();
            let path = text
                .strip_prefix("use")
                .unwrap_or(text)
                .trim_end_matches(';')
                .trim()
                .to_string();
            (path.clone(), path)
        }
        SymbolKind::Variant => {
            // Unit / tuple / struct payload shape for X12 consumers.
            let detail = match node.child_by_field_name("body").map(|b| b.kind()) {
                Some("field_declaration_list") => "struct",
                Some("ordered_field_declaration_list") => "tuple",
                _ => "unit",
            };
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(&n, source).to_string())
                .unwrap_or_default();
            (name, detail.to_string())
        }
        _ => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(&n, source).to_string())
                .unwrap_or_default();
            (name, String::new())
        }
    };

    let signature = match kind {
        SymbolKind::Function => {
            // Signature = parameters + return type, whitespace-normalized.
            // Body changes do not affect it.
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
        SymbolKind::Impl | SymbolKind::Use => detail.clone(),
        SymbolKind::Const | SymbolKind::Static | SymbolKind::TypeAlias => node
            .child_by_field_name("type")
            .map(|n| normalize_ws(node_text(&n, source)))
            .unwrap_or_default(),
        _ => String::new(),
    };

    // Own outer attributes plus test-context gates inherited from
    // enclosing scopes (deduplicated, source order).
    let mut attributes = immediate_attributes(node, source);
    for attr in inherited {
        if !attributes.contains(attr) {
            attributes.push(attr.clone());
        }
    }

    Some(Symbol {
        name,
        kind,
        range: range_of(node),
        detail,
        container: None,
        signature,
        attributes,
        visibility: rust_visibility(node, source),
    })
}

/// Rust `visibility_modifier` → canonical visibility: `pub` →
/// `"public"`, any restricted form (`pub(crate)`, `pub(super)`,
/// `pub(in path)`) → `"restricted"`, absent → `"private"` (Rust's
/// default is unambiguously private).
fn rust_visibility(node: &Node, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() != "visibility_modifier" {
            continue;
        }
        let text = node_text(&child, source).trim();
        return Some(
            if text == "pub" {
                "public"
            } else {
                "restricted"
            }
            .to_string(),
        );
    }
    Some("private".to_string())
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
    fn parses_fixture_library_symbols() {
        let f = RustFile::parse(&fixture("app/src/lib.rs")).unwrap();
        assert!(!f.has_error());
        let symbols = f.symbols();
        let func = symbols
            .iter()
            .find(|s| s.kind == SymbolKind::Function && s.name == "transform_record")
            .expect("transform_record function");
        assert!(func.range.start_byte < func.range.end_byte);
        assert_eq!(func.range.start_row, 8);
        assert_eq!(func.signature, "(line: &str) -> Option<String>");
    }

    #[test]
    fn extracts_comments() {
        let f = RustFile::parse(&fixture("app/src/lib.rs")).unwrap();
        let comments = f.comments();
        assert!(!comments.is_empty());
        assert!(comments.iter().all(|c| c.text.starts_with("//")));
    }

    #[test]
    fn detects_syntax_errors_without_failing() {
        let f = RustFile::parse_str(
            PathBuf::from("broken.rs"),
            "fn ok() {}\nfn broken( {\n".to_string(),
        );
        assert!(f.has_error());
        // Error recovery still yields the well-formed sibling symbol.
        assert!(f.symbols().iter().any(|s| s.name == "ok"));
    }

    #[test]
    fn parses_use_declarations_and_impls() {
        let src = r#"
use std::io::{self, BufRead};
use crate::gen::GREETING;

struct Foo;
impl Foo {
    fn method(&self) {}
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let symbols = f.symbols();
        let uses: Vec<_> = symbols
            .iter()
            .filter(|s| s.kind == SymbolKind::Use)
            .collect();
        assert_eq!(uses.len(), 2);
        assert!(uses[0].name.contains("BufRead"));
        let imp = symbols
            .iter()
            .find(|s| s.kind == SymbolKind::Impl)
            .expect("impl block");
        assert_eq!(imp.name, "Foo");
        // Method inside impl is also discovered, contained by the
        // impl self type.
        let method = symbols
            .iter()
            .find(|s| s.name == "method")
            .expect("method symbol");
        assert_eq!(method.container.as_deref(), Some("Foo"));
        assert_eq!(method.qualified_name(), "Foo::method");
        assert!(imp.container.is_none());
    }

    #[test]
    fn symbol_containers_track_mod_trait_and_nested_items() {
        let src = r#"
mod inner {
    pub fn f() {}
    trait T {
        fn sig(&self);
    }
    impl T for u8 {
        fn sig(&self) {}
    }
}
fn outer() {
    fn nested() {}
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let container_of = |name: &str| {
            f.symbols()
                .iter()
                .find(|s| s.name == name)
                .and_then(|s| s.container.clone())
        };
        assert_eq!(container_of("f").as_deref(), Some("inner"));
        // `impl T for u8` scopes methods by the self type `u8`.
        assert_eq!(container_of("sig").as_deref(), Some("inner::u8"));
        assert_eq!(container_of("nested").as_deref(), Some("outer"));
        assert_eq!(container_of("outer"), None);
    }

    #[test]
    fn extracts_enum_variants_with_payload_shape() {
        let src = "pub enum E<T> {\n    Unit,\n    Tuple(i32, String),\n    Struct { x: T },\n    Disc = 4,\n}\n";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let symbols = f.symbols();
        let variant = |name: &str| {
            symbols
                .iter()
                .find(|s| s.kind == SymbolKind::Variant && s.name == name)
                .unwrap_or_else(|| panic!("missing variant {name}"))
        };
        for (name, detail) in [
            ("Unit", "unit"),
            ("Tuple", "tuple"),
            ("Struct", "struct"),
            ("Disc", "unit"),
        ] {
            let v = variant(name);
            assert_eq!(v.detail, detail, "{name} payload shape");
            assert_eq!(v.container.as_deref(), Some("E"), "{name} container");
        }
        // The enum itself is still an `enum` symbol.
        assert!(symbols
            .iter()
            .any(|s| s.kind == SymbolKind::Enum && s.name == "E"));
    }

    #[test]
    fn records_const_static_and_type_alias_types() {
        let src = "const MAX: u32 = 10;\nstatic NAME: &str = \"x\";\ntype Id = u64;\n";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let symbols = f.symbols();
        let signature_of = |name: &str| {
            symbols
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.signature.as_str())
                .unwrap_or_else(|| panic!("missing symbol {name}"))
        };
        assert_eq!(signature_of("MAX"), "u32");
        assert_eq!(signature_of("NAME"), "&str");
        assert_eq!(signature_of("Id"), "u64");
    }

    #[test]
    fn lowers_use_declarations_to_canonical_imports() {
        let src = r#"
use std::io::{self, BufRead};
use crate::gen::GREETING;
use a::b as c;
use x::y::*;
use single;
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let imports = f.imports();
        let view: Vec<_> = imports
            .iter()
            .map(|i| {
                (
                    i.module.clone(),
                    i.alias.clone(),
                    i.wildcard,
                    i.names
                        .iter()
                        .map(|n| (n.name.clone(), n.alias.clone()))
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            view,
            vec![
                (
                    "std::io".to_string(),
                    None,
                    false,
                    vec![("self".to_string(), None)]
                ),
                (
                    "std::io".to_string(),
                    None,
                    false,
                    vec![("BufRead".to_string(), None)]
                ),
                (
                    "crate::gen".to_string(),
                    None,
                    false,
                    vec![("GREETING".to_string(), None)]
                ),
                (
                    "a".to_string(),
                    None,
                    false,
                    vec![("b".to_string(), Some("c".to_string()))]
                ),
                ("x::y".to_string(), None, true, vec![]),
                (
                    "".to_string(),
                    None,
                    false,
                    vec![("single".to_string(), None)]
                ),
            ]
        );
    }

    #[test]
    fn semantic_model_collects_file_semantics() {
        let f = RustFile::parse(&fixture("app/src/lib.rs")).unwrap();
        let model = f.semantic_model();
        assert_eq!(model.language, Language::Rust);
        assert!(model.symbols.iter().any(|s| s.name == "transform_record"));
        assert!(!model.comments.is_empty());
        assert_eq!(model.symbol_docs.len(), model.symbols.len());
        // Clean parse: no diagnostics; references derive from calls.
        assert!(model.diagnostics.is_empty());
        assert!(model
            .references()
            .iter()
            .any(|r| r.text == "crate::format::format_name"));
    }

    #[test]
    fn semantic_model_carries_parse_diagnostics() {
        let f = RustFile::parse_str(
            PathBuf::from("bad.rs"),
            "fn main() { let x = ; }\n".to_string(),
        );
        let model = f.semantic_model();
        assert!(!model.diagnostics.is_empty());
        assert!(model
            .diagnostics
            .iter()
            .any(|d| d.kind == strata_core::diagnostics::DiagnosticKind::ParseError));
    }

    fn cfg_predicates_for_name(f: &RustFile, name: &str) -> Vec<String> {
        let mut stack = vec![f.tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "function_item"
                && node
                    .child_by_field_name("name")
                    .is_some_and(|n| node_text(&n, &f.source) == name)
            {
                return f.cfg_predicates_for(&node);
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                stack.push(child);
            }
        }
        panic!("function {name} not found");
    }

    #[test]
    fn cfg_predicates_for_reads_outer_cfg_attributes() {
        let src = r#"
#[cfg(feature = "serde")]
fn gated() {}

#[cfg(all(unix, target_os = "linux"))]
fn compound() {}

#[cfg_attr(feature = "x", inline)]
fn attr_only() {}

fn plain() {}

#[cfg(windows)]
mod inner {
    fn nested() {}
}
"#;
        let f = RustFile::parse_str(PathBuf::from("cfg.rs"), src.to_string());
        let predicates_for = |name: &str| cfg_predicates_for_name(&f, name);

        assert_eq!(
            predicates_for("gated"),
            vec!["feature = \"serde\"".to_string()]
        );
        assert_eq!(
            predicates_for("compound"),
            vec!["all(unix, target_os = \"linux\")".to_string()]
        );
        assert!(predicates_for("attr_only").is_empty());
        assert!(predicates_for("plain").is_empty());
        // The `mod inner` gate applies to functions inside it.
        assert_eq!(predicates_for("nested"), vec!["windows".to_string()]);
    }

    #[test]
    fn cfg_predicates_for_reads_cfg_attr_applied_cfgs() {
        let src = r#"
#[cfg_attr(feature = "x", cfg(unix))]
fn gated() {}

#[cfg_attr(all(feature = "a", windows), cfg(any(target_os = "linux", target_os = "macos")), derive(Debug))]
fn compound() {}

#[cfg_attr(feature = "x", cfg_attr(unix, cfg(test)))]
fn nested() {}

#[cfg_attr(feature = "x", inline)]
fn no_cfg() {}
"#;
        let f = RustFile::parse_str(PathBuf::from("cfg.rs"), src.to_string());
        let predicates_for = |name: &str| cfg_predicates_for_name(&f, name);

        // The guard `feature = "x"` is not a constraint; the applied
        // `cfg(unix)` is.
        assert_eq!(predicates_for("gated"), vec!["unix".to_string()]);
        assert_eq!(
            predicates_for("compound"),
            vec!["any(target_os = \"linux\", target_os = \"macos\")".to_string()]
        );
        // Nested cfg_attr recurses to the innermost applied cfg.
        assert_eq!(predicates_for("nested"), vec!["test".to_string()]);
        assert!(predicates_for("no_cfg").is_empty());
    }

    #[test]
    fn cfg_predicates_for_reads_inner_cfg_attributes() {
        let src = r#"
#![cfg(feature = "alloc")]

fn crate_gated() {}

mod inner {
    #![cfg(unix)]

    fn mod_gated() {}
}
"#;
        let f = RustFile::parse_str(PathBuf::from("cfg.rs"), src.to_string());
        let predicates_for = |name: &str| cfg_predicates_for_name(&f, name);

        assert_eq!(
            predicates_for("crate_gated"),
            vec!["feature = \"alloc\"".to_string()]
        );
        assert_eq!(
            predicates_for("mod_gated"),
            vec!["unix".to_string(), "feature = \"alloc\"".to_string()]
        );
    }

    #[test]
    fn attributes_record_outer_attrs_and_cfg_test_gates() {
        let src = r#"
#[test]
fn it_works() {}

#[cfg(test)]
mod tests {
    fn helper() {}
    #[test]
    fn case() {}
}

fn plain() {}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let attrs_of = |name: &str| {
            f.symbols()
                .iter()
                .find(|s| s.name == name)
                .unwrap_or_else(|| panic!("{name}"))
                .attributes
                .clone()
        };
        assert_eq!(attrs_of("it_works"), vec!["test".to_string()]);
        // Items inside `#[cfg(test)] mod tests` inherit the gate.
        assert_eq!(attrs_of("helper"), vec!["cfg(test)".to_string()]);
        assert_eq!(
            attrs_of("case"),
            vec!["test".to_string(), "cfg(test)".to_string()]
        );
        assert!(attrs_of("plain").is_empty());
        // The `mod tests` symbol itself records its own attribute.
        let symbols = f.symbols();
        let module = symbols
            .iter()
            .find(|s| s.name == "tests")
            .expect("tests mod");
        assert_eq!(module.attributes, vec!["cfg(test)".to_string()]);
    }

    #[test]
    fn visibility_records_pub_forms() {
        let src = r#"
pub fn a() {}
pub(crate) fn b() {}
fn c() {}
pub struct S;
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let vis_of = |name: &str| {
            f.symbols()
                .iter()
                .find(|s| s.name == name)
                .unwrap_or_else(|| panic!("{name}"))
                .visibility
                .clone()
        };
        assert_eq!(vis_of("a").as_deref(), Some("public"));
        assert_eq!(vis_of("b").as_deref(), Some("restricted"));
        assert_eq!(vis_of("c").as_deref(), Some("private"));
        assert_eq!(vis_of("S").as_deref(), Some("public"));
    }
}

#[cfg(test)]
mod depth_tests {
    use super::*;
    use std::path::PathBuf;

    const DEPTH: usize = 20_000;

    fn deep_file() -> RustFile {
        let mut src = String::from("fn f() -> i32 { ");
        src.push_str(&"(".repeat(DEPTH));
        src.push('1');
        src.push_str(&")".repeat(DEPTH));
        src.push_str(" }");
        RustFile::parse_str(PathBuf::from("deep.rust"), src)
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
