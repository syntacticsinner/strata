//! Java language frontend (roadmap 2C, Java slice).
//!
//! Tier 1 (syntax parsing via tree-sitter-java) and Tier 2 (local
//! semantics: package/import/type/method/constructor/field
//! declarations, comments) are implemented. Cross-file/package
//! resolution is not yet implemented; results declare their tier per
//! `docs/architecture/frontend-model.md`.
//!
//! Covers `.java` files (the scanner maps them to
//! [`Language::Java`]).
//!
//! # Documented subset
//!
//! - Symbols: `package` clause (as a `Module` symbol plus
//!   [`JavaFile::package_name`]), `import` declarations (as `Use`
//!   symbols and canonical [`Import`]s), top-level and member
//!   `class`/`interface`/`enum`/`record`/`@interface` declarations
//!   (nested types carry `::`-joined [`Symbol::container`] scopes),
//!   `method_declaration`s and `constructor_declaration`s/
//!   `compact_constructor_declaration`s (as `Function`), `field_declaration`s
//!   and `constant_declaration`s (one symbol per declarator), and
//!   `enum_constant`s (as `Variant` — X12; `container` carries the
//!   enum's scope). JPMS `module` declarations are
//!   recorded as `Module` symbols.
//! - Imports: single-type (`import a.b.C` → module `a.b`, name `C`),
//!   wildcard (`import a.b.*`), and `import static` forms. Static
//!   imports are recorded identically to member imports — the `static`
//!   modifier itself is not modeled.
//! - Calls: `method_invocation` (`f()`, `recv.f()`, `this.f()`,
//!   `super.f()`, `Type.f()` — receiver text recorded verbatim),
//!   `object_creation_expression` (`new Foo(...)`/`new a.b.Foo(...)`
//!   recorded as a path callee with the type path as written), and
//!   `explicit_constructor_invocation` (`this(...)`/`super(...)`
//!   recorded as `this`/`super` path callees). Calls inside lambda
//!   bodies and local classes are attributed to the enclosing
//!   function-like; calls in field initializers, static/instance
//!   initializer blocks, annotation defaults, and module directives
//!   are not recorded. `method_reference`s (`x::y`) are not modeled.
//! - Generics, annotations, and type parameters are parsed
//!   syntactically; type arguments/annotations are not part of symbol
//!   identity.
//! - Local variables, parameters, and record components produce no
//!   symbols.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use strata_core::scan::Language;
use strata_core::semantic_model::{attached_docs, file_doc_text, SEMANTIC_SCHEMA_VERSION};
use tree_sitter::{Node, Parser, Tree};

use crate::model::{
    range_of, CallSite, Callee, Comment, FunctionCalls, Import, ImportedName, SemanticFile, Symbol,
    SymbolKind, Tier,
};

use crate::depth::DepthGuard;

/// Highest frontend tier this module currently supports.
pub mod cfg;

pub const SUPPORTED_TIER: Tier = Tier::Two;

/// A parsed Java source file. Owns the tree-sitter tree and source text.
pub struct JavaFile {
    path: PathBuf,
    source: String,
    tree: Tree,
}

impl JavaFile {
    /// Parse a Java source file from disk.
    pub fn parse(path: &Path) -> io::Result<Self> {
        let source = fs::read_to_string(path)?;
        Ok(Self::parse_str(path.to_path_buf(), source))
    }

    /// Parse in-memory source.
    pub fn parse_str(path: PathBuf, source: String) -> Self {
        let mut parser = Parser::new();
        let language: tree_sitter::Language = tree_sitter_java::LANGUAGE.into();
        parser
            .set_language(&language)
            .expect("java grammar must load");
        let tree = parser.parse(&source, None).expect("parse must succeed");
        JavaFile { path, source, tree }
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
        crate::diagnostics::tree_diagnostics(&self.tree, &self.path, &self.source, "java")
    }

    /// The syntax tree's root node kind (`program` for Java).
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
    /// `Symbol::container` carries the `::`-joined enclosing type
    /// qualifier (`Outer` for a member of `Outer`, `Outer::Inner` for
    /// a member of a nested type), matching
    /// [`FunctionCalls::container`].
    pub fn symbols(&self) -> Vec<Symbol> {
        let mut out = Vec::new();
        let mut scopes: Vec<String> = Vec::new();
        collect_symbols(&self.tree.root_node(), &self.source, &mut scopes, &mut out);
        out
    }

    /// The declared package name from the `package` clause, if present
    /// (dotted form, e.g. `com.example.app`).
    pub fn package_name(&self) -> Option<String> {
        let root = self.tree.root_node();
        let mut cursor = root.walk();
        let clause = root
            .children(&mut cursor)
            .find(|c| c.kind() == "package_declaration")?;
        let text = node_text(&clause, &self.source);
        let name = text
            .trim()
            .trim_start_matches("package")
            .trim()
            .trim_end_matches(';')
            .trim();
        if name.is_empty() {
            None
        } else {
            Some(name.to_string())
        }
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

    /// All `import` declarations in the file, in source order (Tier
    /// 2), lowered to the canonical [`Import`] form. See the module
    /// docs for the normalization rules.
    pub fn imports(&self) -> Vec<Import> {
        self.detailed_imports()
            .into_iter()
            .map(|d| d.import)
            .collect()
    }

    /// All `import` declarations with their `static` modifier flag.
    /// The canonical [`Import`] form does not record `static`; the
    /// project layer needs it to distinguish `import a.b.C` (type `C`
    /// in package `a.b`) from `import static a.b.C.m` (member `m` of
    /// type `a.b.C`).
    pub fn detailed_imports(&self) -> Vec<DetailedImport> {
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "import_declaration" {
                out.push(java_import_detailed(&node, &self.source));
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                stack.push(child);
            }
        }
        out.reverse();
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
            "java.parse_error".to_string(),
            serde_json::json!(self.has_error()),
        );
        SemanticFile {
            schema_version: SEMANTIC_SCHEMA_VERSION,
            language: Language::Java,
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

    /// Call expressions grouped by enclosing function-like node
    /// (`method_declaration`, `constructor_declaration`,
    /// `compact_constructor_declaration`). Calls inside lambdas and
    /// local classes are attributed to the enclosing function-like.
    pub fn call_sites(&self) -> Vec<FunctionCalls> {
        let mut out = Vec::new();
        let mut scopes: Vec<String> = Vec::new();
        collect_function_calls(&self.tree.root_node(), &self.source, &mut scopes, &mut out);
        out
    }
}

/// Whether a comment counts as Java documentation. All comments count
/// (same convention as the other frontends).
fn is_doc_comment(_text: &str) -> bool {
    true
}

fn node_text<'a>(node: &Node, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or("")
}

/// Collapse all whitespace runs to single spaces for stable comparison.
fn normalize_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Type-declaration node kinds that open a `::`-joined container
/// scope for their members.
fn is_type_decl(kind: &str) -> bool {
    matches!(
        kind,
        "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "annotation_type_declaration"
    )
}

/// Function-like node kinds that get their own [`FunctionCalls`]
/// entry (and `Function` symbols where named).
fn is_function_like(kind: &str) -> bool {
    matches!(
        kind,
        "method_declaration" | "constructor_declaration" | "compact_constructor_declaration"
    )
}

/// The declared name of a type-declaration node (`name` field).
fn type_decl_name(node: &Node, source: &str) -> String {
    node.child_by_field_name("name")
        .map(|n| node_text(&n, source).to_string())
        .unwrap_or_default()
}

/// The `::`-joined container qualifier for the current scope, or
/// `None` at file scope.
fn container_of(scopes: &[String]) -> Option<String> {
    if scopes.is_empty() {
        None
    } else {
        Some(scopes.join("::"))
    }
}

/// Depth-first symbol collection carrying the enclosing type scopes.
/// Type declarations push their qualified name for their subtree;
/// every other declaration emits at most one symbol (per declarator
/// for `field`/`constant` declarations).
fn collect_symbols(node: &Node, source: &str, scopes: &mut Vec<String>, out: &mut Vec<Symbol>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "package_declaration" => {
            let name = node_text(node, source)
                .trim()
                .trim_start_matches("package")
                .trim()
                .trim_end_matches(';')
                .trim()
                .to_string();
            if !name.is_empty() {
                out.push(Symbol {
                    name,
                    kind: SymbolKind::Module,
                    range: range_of(node),
                    detail: String::new(),
                    container: None,
                    signature: String::new(),
                    attributes: Vec::new(),
                    visibility: None,
                });
            }
            return;
        }
        "module_declaration" => {
            // JPMS `module com.foo { ... }` — name may be an identifier
            // or scoped_identifier.
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(&n, source).to_string())
                .unwrap_or_else(|| {
                    node_text(node, source)
                        .trim()
                        .trim_start_matches("module")
                        .trim()
                        .trim_end_matches('{')
                        .trim()
                        .to_string()
                });
            if !name.is_empty() {
                out.push(Symbol {
                    name,
                    kind: SymbolKind::Module,
                    range: range_of(node),
                    detail: String::new(),
                    container: None,
                    signature: String::new(),
                    attributes: Vec::new(),
                    visibility: None,
                });
            }
            return;
        }
        "import_declaration" => {
            let text = node_text(node, source)
                .trim()
                .trim_end_matches(';')
                .to_string();
            if !text.is_empty() {
                out.push(Symbol {
                    name: text.clone(),
                    kind: SymbolKind::Use,
                    range: range_of(node),
                    detail: text,
                    container: None,
                    signature: String::new(),
                    attributes: Vec::new(),
                    visibility: None,
                });
            }
            return;
        }
        _ => {}
    }

    if is_type_decl(node.kind()) {
        let name = type_decl_name(node, source);
        if name.is_empty() {
            return;
        }
        let kind = if node.kind() == "enum_declaration" {
            SymbolKind::Enum
        } else {
            SymbolKind::Class
        };
        let container = container_of(scopes);
        out.push(Symbol {
            name: name.clone(),
            kind,
            range: range_of(node),
            detail: String::new(),
            container,
            signature: String::new(),
            attributes: java_attributes(node, source),
            visibility: java_visibility(node, source),
        });
        scopes.push(name.clone());
        for_each_named_child(node, |child| {
            collect_symbols(child, source, scopes, out);
        });
        scopes.pop();
        return;
    }

    match node.kind() {
        "method_declaration" => {
            if let Some(sym) = method_symbol(node, source, scopes) {
                out.push(sym);
            }
        }
        "constructor_declaration" | "compact_constructor_declaration" => {
            if let Some(sym) = constructor_symbol(node, source, scopes) {
                out.push(sym);
            }
        }
        "annotation_type_element_declaration" => {
            if let Some(sym) = annotation_element_symbol(node, source, scopes) {
                out.push(sym);
            }
        }
        "field_declaration" | "constant_declaration" => {
            let kind = if node.kind() == "field_declaration" {
                SymbolKind::Variable
            } else {
                SymbolKind::Const
            };
            let signature = node
                .child_by_field_name("type")
                .map(|n| normalize_ws(node_text(&n, source)))
                .unwrap_or_default();
            let container = container_of(scopes);
            for child in named_children(node) {
                if child.kind() != "variable_declarator" {
                    continue;
                }
                let name = child
                    .child_by_field_name("name")
                    .map(|n| node_text(&n, source).to_string())
                    .unwrap_or_default();
                if name.is_empty() {
                    continue;
                }
                out.push(Symbol {
                    name,
                    kind,
                    range: range_of(&child),
                    detail: String::new(),
                    container: container.clone(),
                    signature: signature.clone(),
                    attributes: java_attributes(node, source),
                    visibility: java_visibility(node, source),
                });
            }
            // Field initializers can contain anonymous class declarations;
            // descend so nested types still produce symbols.
            for_each_named_child(node, |child| {
                if is_type_decl(child.kind()) {
                    collect_symbols(child, source, scopes, out);
                }
            });
            return;
        }
        "enum_constant" => {
            // X12: enum constants are variants of the enclosing enum;
            // `container` already carries the enum's scope (the
            // `enum_declaration` arm pushes its name before
            // descending). `detail` uses the Rust variant payload
            // vocabulary — Java constants have no payload.
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(&n, source).to_string())
                .unwrap_or_default();
            if !name.is_empty() {
                out.push(Symbol {
                    name,
                    kind: SymbolKind::Variant,
                    range: range_of(node),
                    detail: "unit".to_string(),
                    container: container_of(scopes),
                    signature: String::new(),
                    attributes: java_attributes(node, source),
                    visibility: java_visibility(node, source),
                });
            }
            // An enum constant may carry an anonymous class body.
            for_each_named_child(node, |child| {
                if is_type_decl(child.kind()) {
                    collect_symbols(child, source, scopes, out);
                }
            });
            return;
        }
        _ => {}
    }

    for_each_named_child(node, |child| collect_symbols(child, source, scopes, out));
}

fn method_symbol(node: &Node, source: &str, scopes: &[String]) -> Option<Symbol> {
    let name = node
        .child_by_field_name("name")
        .map(|n| node_text(&n, source).to_string())
        .unwrap_or_default();
    if name.is_empty() {
        return None;
    }
    let ret = node
        .child_by_field_name("type")
        .map(|n| normalize_ws(node_text(&n, source)))
        .unwrap_or_default();
    let params = node
        .child_by_field_name("parameters")
        .map(|n| normalize_ws(node_text(&n, source)))
        .unwrap_or_default();
    let signature = if ret.is_empty() {
        params
    } else {
        normalize_ws(&format!("{ret} {params}"))
    };
    Some(Symbol {
        name,
        kind: SymbolKind::Function,
        range: range_of(node),
        detail: String::new(),
        container: container_of(scopes),
        signature,
        attributes: java_attributes(node, source),
        visibility: java_visibility(node, source),
    })
}

fn constructor_symbol(node: &Node, source: &str, scopes: &[String]) -> Option<Symbol> {
    let name = node
        .child_by_field_name("name")
        .map(|n| node_text(&n, source).to_string())
        .unwrap_or_default();
    if name.is_empty() {
        return None;
    }
    let params = node
        .child_by_field_name("parameters")
        .or_else(|| {
            // compact_constructor_declaration uses `parameters` too in
            // the current grammar; fall back to scanning children.
            named_children(node)
                .into_iter()
                .find(|c| c.kind() == "formal_parameters")
        })
        .map(|n| normalize_ws(node_text(&n, source)))
        .unwrap_or_default();
    Some(Symbol {
        name,
        kind: SymbolKind::Function,
        range: range_of(node),
        detail: "constructor".to_string(),
        container: container_of(scopes),
        signature: params,
        attributes: java_attributes(node, source),
        visibility: java_visibility(node, source),
    })
}

fn annotation_element_symbol(node: &Node, source: &str, scopes: &[String]) -> Option<Symbol> {
    // `@interface` elements look like `String value() default "";` —
    // method-shaped declarations without a body.
    let name = node
        .child_by_field_name("name")
        .map(|n| node_text(&n, source).to_string())
        .unwrap_or_default();
    if name.is_empty() {
        return None;
    }
    let ty = node
        .child_by_field_name("type")
        .map(|n| normalize_ws(node_text(&n, source)))
        .unwrap_or_default();
    Some(Symbol {
        name,
        kind: SymbolKind::Function,
        range: range_of(node),
        detail: "annotation-element".to_string(),
        container: container_of(scopes),
        signature: ty,
        attributes: java_attributes(node, source),
        visibility: java_visibility(node, source),
    })
}

/// Effective access for a declaration: an explicit `public`/
/// `private`/`protected` modifier from the declaration's `modifiers`
/// child wins; otherwise the JLS default applies — `public` for
/// members of interfaces and annotation types (and enum constants,
/// which are implicitly `public static final`), `package` for
/// class/enum/record members, nested types, and top-level types
/// (see [`Symbol::visibility`]).
fn java_visibility(node: &Node, _source: &str) -> Option<String> {
    for child in named_children(node) {
        if child.kind() != "modifiers" {
            continue;
        }
        for m in child.children(&mut child.walk()) {
            let v = match m.kind() {
                "public" => Some("public"),
                "private" => Some("private"),
                "protected" => Some("protected"),
                _ => None,
            };
            if let Some(v) = v {
                return Some(v.to_string());
            }
        }
    }
    java_default_visibility(node)
}

/// JLS implicit-access default for `node` based on its nearest
/// enclosing type declaration.
fn java_default_visibility(node: &Node) -> Option<String> {
    if node.kind() == "enum_constant" {
        return Some("public".to_string());
    }
    let mut ancestor = node.parent();
    while let Some(a) = ancestor {
        match a.kind() {
            "interface_declaration" | "annotation_type_declaration" => {
                return Some("public".to_string());
            }
            "class_declaration" | "enum_declaration" | "record_declaration" => {
                return Some("package".to_string());
            }
            _ => {}
        }
        ancestor = a.parent();
    }
    Some("package".to_string())
}

/// Annotation texts (`@`-stripped, whitespace-normalized) from the
/// declaration's `modifiers` child, in source order — e.g. `Test`,
/// `org.junit.jupiter.api.Test`, `ParameterizedTest(name = "x")`.
fn java_attributes(node: &Node, source: &str) -> Vec<String> {
    let mut attrs = Vec::new();
    for child in named_children(node) {
        if child.kind() != "modifiers" {
            continue;
        }
        for m in named_children(&child) {
            if !matches!(m.kind(), "marker_annotation" | "annotation") {
                continue;
            }
            let text = normalize_ws(node_text(&m, source).trim().trim_start_matches('@'));
            if !text.is_empty() {
                attrs.push(text);
            }
        }
    }
    attrs
}

/// Depth-first collection of [`FunctionCalls`] entries. Type scopes
/// are tracked so method containers match [`collect_symbols`].
/// Function-like bodies are not descended into while collecting calls
/// for an outer function-like (each gets its own entry); lambda bodies
/// and local classes are descended into.
fn collect_function_calls(
    node: &Node,
    source: &str,
    scopes: &mut Vec<String>,
    out: &mut Vec<FunctionCalls>,
) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if is_type_decl(node.kind()) {
        let name = type_decl_name(node, source);
        if name.is_empty() {
            return;
        }
        scopes.push(name.clone());
        for_each_named_child(node, |child| {
            collect_function_calls(child, source, scopes, out);
        });
        scopes.pop();
        return;
    }

    if is_function_like(node.kind()) {
        let (name, detail_ctor) = function_like_name(node, source);
        if name.is_empty() {
            return;
        }
        let container = container_of(scopes);
        let mut calls = Vec::new();
        for_each_named_child(node, |child| {
            collect_java_calls(child, source, &mut calls);
        });
        out.push(FunctionCalls {
            name,
            container,
            range: range_of(node),
            calls,
        });
        let _ = detail_ctor;
        return;
    }

    for_each_named_child(node, |child| {
        collect_function_calls(child, source, scopes, out);
    });
}

/// Name for a function-like node: the `name` field for methods and
/// constructors (compact constructors included).
fn function_like_name(node: &Node, source: &str) -> (String, bool) {
    (
        node.child_by_field_name("name")
            .map(|n| node_text(&n, source).to_string())
            .unwrap_or_default(),
        node.kind() != "method_declaration",
    )
}

/// Depth-first collection of call expressions within one
/// function-like body. Nested function-likes are not descended into
/// (they get their own [`FunctionCalls`] entry); everything else —
/// including lambda bodies and local classes — is.
fn collect_java_calls(node: &Node, source: &str, out: &mut Vec<CallSite>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "method_invocation" => {
            if let Some(callee) = invocation_callee(node, source) {
                out.push(CallSite {
                    callee,
                    range: range_of(node),
                });
            }
        }
        "object_creation_expression" => {
            if let Some(callee) = creation_callee(node, source) {
                out.push(CallSite {
                    callee,
                    range: range_of(node),
                });
            }
        }
        "explicit_constructor_invocation" => {
            // `this(...)` / `super(...)` constructor delegation.
            let target = node
                .child_by_field_name("constructor")
                .map(|n| node_text(&n, source).to_string())
                .unwrap_or_default();
            if !target.is_empty() {
                out.push(CallSite {
                    callee: Callee::Path(target),
                    range: range_of(node),
                });
            }
        }
        _ => {}
    }
    if is_function_like(node.kind()) || is_type_decl(node.kind()) {
        return;
    }
    for_each_named_child(node, |child| collect_java_calls(child, source, out));
}

/// Callee of a `method_invocation`: `name(...)` → [`Callee::Path`],
/// `<object>.name(...)` → [`Callee::Method`] with the receiver text
/// verbatim (`this`, `super`, `Type`, `a.b.c`, ...).
fn invocation_callee(call: &Node, source: &str) -> Option<Callee> {
    let name = call
        .child_by_field_name("name")
        .map(|n| node_text(&n, source).to_string())
        .unwrap_or_default();
    if name.is_empty() {
        return None;
    }
    match call.child_by_field_name("object") {
        Some(object) => {
            let receiver = node_text(&object, source).trim().to_string();
            if receiver.is_empty() {
                Some(Callee::Path(name))
            } else {
                Some(Callee::Method { receiver, name })
            }
        }
        None => Some(Callee::Path(name)),
    }
}

/// Callee of an `object_creation_expression` (`new T(...)`): the
/// type path as written (`Foo`, `Outer.Inner`, `a.b.C`) as a
/// [`Callee::Path`]. Array creations (`new int[3]`) produce no callee.
fn creation_callee(node: &Node, source: &str) -> Option<Callee> {
    let ty = node.child_by_field_name("type")?;
    let name = type_path_text(&ty, source);
    if name.is_empty() {
        None
    } else {
        Some(Callee::Path(name))
    }
}

/// The dotted type path of a `_simple_type` node: `type_identifier`
/// text, the scoped name inside `scoped_type_identifier`, the name
/// child of `generic_type`/`annotated_type` (type arguments and
/// annotations stripped). Array types yield an empty string.
fn type_path_text(node: &Node, source: &str) -> String {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return String::new();
    }
    match node.kind() {
        "array_type" | "void_type" | "dimensions" => return String::new(),
        "type_identifier" | "identifier" | "scoped_identifier" | "scoped_type_identifier" => {
            return node_text(node, source).trim().to_string();
        }
        _ => {}
    }
    for child in named_children(node) {
        match child.kind() {
            "annotation" | "marker_annotation" | "type_arguments" | "dimensions"
            | "dimensions_expr" => continue,
            _ => return type_path_text(&child, source),
        }
    }
    String::new()
}

/// An [`Import`] plus the `static` modifier flag from its
/// `import_declaration` (not representable in the canonical form).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailedImport {
    pub import: Import,
    /// `import static ...` — imports static members of a type rather
    /// than a type from a package.
    pub is_static: bool,
}

/// Extract a [`DetailedImport`] from an `import_declaration`.
///
/// `import a.b.C` → module `a.b`, names `[C]`; `import a.b.*` →
/// module `a.b`, wildcard; `import static a.b.C.m` keeps the same
/// [`Import`] shape (module `a.b.C`, names `[m]`) with `is_static`.
fn java_import_detailed(node: &Node, source: &str) -> DetailedImport {
    // `static` is an anonymous token child, so scan all children.
    let is_static = {
        let mut cursor = node.walk();
        let found = node.children(&mut cursor).any(|c| c.kind() == "static");
        found
    };
    DetailedImport {
        import: java_import(node, source),
        is_static,
    }
}

/// Extract a canonical [`Import`] from an `import_declaration`.
///
/// `import a.b.C` → module `a.b`, names `[C]`; `import a.b.*` →
/// module `a.b`, wildcard; `import static a.b.C.m` is recorded the
/// same way (the `static` modifier is not modeled).
fn java_import(node: &Node, source: &str) -> Import {
    // The path is the text between `import`/`static` and `;`.
    let text = node_text(node, source).trim();
    let mut body = text.trim_start_matches("import").trim();
    if let Some(rest) = body.strip_prefix("static") {
        body = rest.trim();
    }
    let body = body.trim_end_matches(';').trim();
    let (module, names, wildcard) = if let Some(prefix) = body.strip_suffix(".*") {
        (prefix.trim_end_matches('.').to_string(), Vec::new(), true)
    } else {
        match body.rfind('.') {
            Some(idx) => (
                body[..idx].to_string(),
                vec![ImportedName {
                    name: body[idx + 1..].to_string(),
                    alias: None,
                }],
                false,
            ),
            None => (
                String::new(),
                vec![ImportedName {
                    name: body.to_string(),
                    alias: None,
                }],
                false,
            ),
        }
    };
    Import {
        module,
        alias: None,
        names,
        level: 0,
        wildcard,
        range: range_of(node),
    }
}

fn named_children<'a>(node: &Node<'a>) -> Vec<Node<'a>> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return Vec::new();
    }
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

fn for_each_named_child<'a>(node: &Node<'a>, mut f: impl FnMut(&Node<'a>)) {
    for child in named_children(node) {
        f(&child);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn parse(source: &str) -> JavaFile {
        JavaFile::parse_str(PathBuf::from("Sample.java"), source.to_string())
    }

    #[test]
    fn parses_package_and_imports() {
        let f = parse(
            "package com.example.app;\n\
             import java.util.List;\n\
             import java.util.*;\n\
             import static java.lang.Math.max;\n\
             public class Sample {}\n",
        );
        assert_eq!(f.package_name().as_deref(), Some("com.example.app"));
        let imports = f.imports();
        assert_eq!(imports.len(), 3);
        assert_eq!(imports[0].module, "java.util");
        assert_eq!(imports[0].names[0].name, "List");
        assert!(imports[1].wildcard);
        assert_eq!(imports[1].module, "java.util");
        assert_eq!(imports[2].module, "java.lang.Math");
        assert_eq!(imports[2].names[0].name, "max");
    }

    #[test]
    fn collects_type_and_member_symbols() {
        let f = parse(
            "package p;\n\
             public class Outer {\n\
             \x20   private int count;\n\
             \x20   public Outer() {}\n\
             \x20   public int size(String prefix, int n) { return n; }\n\
             \x20   static class Inner { void run() {} }\n\
             }\n\
             interface Iface { int value() default 0; }\n\
             enum Color { RED, GREEN(1); }\n\
             record Point(int x, int y) {}\n",
        );
        let syms = f.symbols();
        let names: Vec<(&str, &str, Option<&str>)> = syms
            .iter()
            .map(|s| (s.name.as_str(), s.kind.name(), s.container.as_deref()))
            .collect();
        assert!(names.contains(&("p", "module", None)));
        assert!(names.contains(&("Outer", "class", None)));
        assert!(names.contains(&("count", "variable", Some("Outer"))));
        assert!(names.contains(&("Outer", "function", Some("Outer"))));
        assert!(names.contains(&("size", "function", Some("Outer"))));
        assert!(names.contains(&("Inner", "class", Some("Outer"))));
        assert!(names.contains(&("run", "function", Some("Outer::Inner"))));
        assert!(names.contains(&("Iface", "class", None)));
        assert!(names.contains(&("value", "function", Some("Iface"))));
        assert!(names.contains(&("Color", "enum", None)));
        assert!(names.contains(&("RED", "variant", Some("Color"))));
        assert!(names.contains(&("Point", "class", None)));
    }

    #[test]
    fn enum_constants_are_variant_symbols() {
        // X12: `enum_constant`s carry `Variant` kind, the enum's scope
        // as container, and the unit payload tag.
        let f = parse("enum Level { LOW, HIGH(3); }\n");
        let syms = f.symbols();
        for name in ["LOW", "HIGH"] {
            let v = syms
                .iter()
                .find(|s| s.name == name)
                .unwrap_or_else(|| panic!("missing variant {name}"));
            assert_eq!(v.kind, SymbolKind::Variant);
            assert_eq!(v.detail, "unit");
            assert_eq!(v.container.as_deref(), Some("Level"));
        }
    }

    #[test]
    fn collects_call_sites() {
        let f = parse(
            "class A {\n\
             \x20   void m() {\n\
             \x20       helper();\n\
             \x20       this.field.call();\n\
             \x20       new B().go();\n\
             \x20       Runnable r = () -> go();\n\
             \x20   }\n\
             \x20   A() { super(); }\n\
             }\n",
        );
        let calls = f.call_sites();
        assert_eq!(calls.len(), 2);
        let m = calls.iter().find(|c| c.name == "m").unwrap();
        let texts: Vec<String> = m
            .calls
            .iter()
            .map(|c| match &c.callee {
                Callee::Path(p) => format!("path:{p}"),
                Callee::Method { receiver, name } => format!("{receiver}.{name}"),
            })
            .collect();
        assert!(texts.contains(&"path:helper".to_string()));
        assert!(texts.contains(&"this.field.call".to_string()));
        assert!(texts.contains(&"path:B".to_string()));
        assert!(texts.contains(&"path:go".to_string())); // lambda body attributed to m
        let ctor = calls.iter().find(|c| c.name == "A").unwrap();
        assert!(ctor
            .calls
            .iter()
            .any(|c| matches!(&c.callee, Callee::Path(p) if p == "super")));
    }

    #[test]
    fn semantic_model_is_lowered() {
        let f = parse("package p;\nclass A { void m() { n(); } }\n");
        let sf = f.semantic_model();
        assert_eq!(sf.language, Language::Java);
        assert_eq!(sf.schema_version, SEMANTIC_SCHEMA_VERSION);
        assert!(sf.symbols.iter().any(|s| s.name == "A"));
        assert!(sf.calls.iter().any(|c| c.name == "m"));
        assert!(sf.extensions.contains_key("java.parse_error"));
    }

    #[test]
    fn reports_parse_diagnostics() {
        let f = parse("class A { void m( { }\n");
        assert!(f.has_error());
        assert!(!f.diagnostics().is_empty());
    }

    #[test]
    fn annotations_recorded_on_declarations() {
        let f = parse(
            "class A {\n    @Test\n    void check() {}\n    @org.junit.jupiter.api.Test\n    void other() {}\n    void plain() {}\n}\n",
        );
        let attrs_of = |name: &str| {
            f.symbols()
                .iter()
                .find(|s| s.name == name)
                .unwrap_or_else(|| panic!("{name}"))
                .attributes
                .clone()
        };
        assert_eq!(attrs_of("check"), vec!["Test".to_string()]);
        assert_eq!(
            attrs_of("other"),
            vec!["org.junit.jupiter.api.Test".to_string()]
        );
        assert!(attrs_of("plain").is_empty());
    }

    #[test]
    fn visibility_records_access_modifiers() {
        let f = parse(
            "public class A {\n    public void m() {}\n    private void n() {}\n    protected void p() {}\n    void q() {}\n}\n",
        );
        let vis_of = |name: &str| {
            f.symbols()
                .iter()
                .find(|s| s.name == name)
                .unwrap_or_else(|| panic!("{name}"))
                .visibility
                .clone()
        };
        assert_eq!(vis_of("A").as_deref(), Some("public"));
        assert_eq!(vis_of("m").as_deref(), Some("public"));
        assert_eq!(vis_of("n").as_deref(), Some("private"));
        assert_eq!(vis_of("p").as_deref(), Some("protected"));
        // Package-private class-member default.
        assert_eq!(vis_of("q").as_deref(), Some("package"));
    }

    #[test]
    fn visibility_records_implicit_interface_and_type_defaults() {
        let f = parse(
            "interface I {\n    void m();\n    int X = 1;\n    class C {}\n}\nenum E {\n    A, B;\n    void n() {}\n}\n",
        );
        let vis_of = |name: &str, kind: SymbolKind| {
            f.symbols()
                .iter()
                .find(|s| s.name == name && s.kind == kind)
                .unwrap_or_else(|| panic!("{name}"))
                .visibility
                .clone()
        };
        // Interface members and nested types are implicitly public.
        assert_eq!(vis_of("m", SymbolKind::Function).as_deref(), Some("public"));
        assert_eq!(vis_of("X", SymbolKind::Const).as_deref(), Some("public"));
        assert_eq!(vis_of("C", SymbolKind::Class).as_deref(), Some("public"));
        // Enum constants are implicitly public; other enum members
        // follow class rules (package-private default).
        assert_eq!(vis_of("A", SymbolKind::Variant).as_deref(), Some("public"));
        assert_eq!(
            vis_of("n", SymbolKind::Function).as_deref(),
            Some("package")
        );
        // Top-level types without a modifier are package-private.
        assert_eq!(vis_of("I", SymbolKind::Class).as_deref(), Some("package"));
        assert_eq!(vis_of("E", SymbolKind::Enum).as_deref(), Some("package"));
    }
}

#[cfg(test)]
mod depth_tests {
    use super::*;
    use std::path::PathBuf;

    const DEPTH: usize = 20_000;

    fn deep_file() -> JavaFile {
        let mut src = String::from("class A { int f() { return ");
        src.push_str(&"(".repeat(DEPTH));
        src.push('1');
        src.push_str(&")".repeat(DEPTH));
        src.push_str("; } }");
        JavaFile::parse_str(PathBuf::from("deep.java"), src)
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
