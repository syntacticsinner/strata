//! Go language frontend.
//!
//! Tier 1 (syntax parsing via tree-sitter) and Tier 2 (local semantics:
//! package/function/method/type/const/var declarations, imports,
//! comments) are implemented. Cross-file/cross-package resolution is not
//! yet implemented; results declare their tier per
//! `docs/architecture/frontend-model.md`.
//!
//! # Documented subset
//!
//! - Symbols: `package` clause, `func` declarations, methods (with the
//!   receiver type recorded in `detail`), `type` specs/aliases (struct ->
//!   `Struct`, interface -> `Trait`, everything else -> `TypeAlias`; the
//!   underlying type text is recorded in `signature`), `const`/`var`
//!   specs (one symbol per declared name; declared types in `signature`).
//! - `call_sites` covers `function_declaration` and
//!   `method_declaration` bodies. Calls inside `func_literal`s are
//!   attributed to the enclosing named function. Selector calls
//!   (`pkg.F()`, `x.M()`) are recorded as [`Callee::Method`] with the
//!   operand text as receiver; plain identifiers as [`Callee::Path`].
//!   Type conversions (`T(x)`) and generic instantiations are recorded
//!   like ordinary calls — resolution decides whether they are calls.
//! - `imports` covers single, grouped (`import ( ... )`), aliased,
//!   dot, and blank imports; paths are unquoted.
//! - `build_constraints`/`build_variant` extract `//go:build` and
//!   legacy `// +build` lines before the `package` clause and lower
//!   them to the [`Variant`] fact dimension (see [`build`] module
//!   docs for the encoding and approximations).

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

pub mod build;
pub mod cfg;

/// Highest frontend tier this module currently supports.
pub const SUPPORTED_TIER: Tier = Tier::Two;

/// A parsed Go source file. Owns the tree-sitter tree and source text.
pub struct GoFile {
    path: PathBuf,
    source: String,
    tree: Tree,
}

impl GoFile {
    /// Parse a Go source file from disk.
    pub fn parse(path: &Path) -> io::Result<Self> {
        let source = fs::read_to_string(path)?;
        Ok(Self::parse_str(path.to_path_buf(), source))
    }

    /// Parse in-memory source.
    pub fn parse_str(path: PathBuf, source: String) -> Self {
        let mut parser = Parser::new();
        let language: tree_sitter::Language = tree_sitter_go::LANGUAGE.into();
        parser
            .set_language(&language)
            .expect("go grammar must load");
        let tree = parser.parse(&source, None).expect("parse must succeed");
        GoFile { path, source, tree }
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
        crate::diagnostics::tree_diagnostics(&self.tree, &self.path, &self.source, "go")
    }

    /// The syntax tree's root node kind (`source_file` for Go).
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
    /// `const`/`var` specs declaring several names produce one symbol
    /// per name; every other declaration produces at most one.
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
        // Go visibility is name-based (spec): capitalized identifiers
        // are exported outside the package, lowercase are
        // package-scoped. Applies uniformly to funcs, methods, types,
        // fields, and vars.
        for sym in &mut out {
            sym.visibility = go_visibility(&sym.name);
        }
        out
    }

    /// The declared package name from the `package` clause, if present.
    pub fn package_name(&self) -> Option<String> {
        let root = self.tree.root_node();
        let mut cursor = root.walk();
        let clause = root
            .children(&mut cursor)
            .find(|c| c.kind() == "package_clause")?;
        let mut c2 = clause.walk();
        let ident = clause
            .children(&mut c2)
            .find(|c| c.kind() == "package_identifier");
        ident.map(|n| node_text(&n, &self.source).to_string())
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

    /// All import specs in the file, in source order (Tier 2), lowered
    /// to the canonical [`Import`] form.
    ///
    /// Covers `import "path"`, grouped `import ( ... )`, renamed
    /// (`f "path"`), dot (`. "path"`), and blank (`_ "path"`) imports.
    /// `module` is the unquoted import path; `alias` is the local name
    /// when one is written (including `.` and `_`).
    pub fn imports(&self) -> Vec<Import> {
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "import_spec" {
                out.push(go_import(&node, &self.source));
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                stack.push(child);
            }
        }
        out.reverse();
        out
    }

    /// The raw build-constraint expressions gating this file (see
    /// [`build::constraints`]). `//go:build` takes precedence over
    /// `// +build` lines. Empty when unconstrained.
    pub fn build_constraints(&self) -> Vec<String> {
        build::constraints(self)
    }

    /// The [`Variant`] under which this file's declarations hold,
    /// derived from its build constraints (see [`build::variant`]).
    /// Files without applicable constraints get the agnostic variant.
    pub fn build_variant(&self) -> Variant {
        build::variant(self)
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
            "go.parse_error".to_string(),
            serde_json::json!(self.has_error()),
        );
        SemanticFile {
            schema_version: SEMANTIC_SCHEMA_VERSION,
            language: Language::Go,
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

    /// Call expressions grouped by enclosing `function_declaration` or
    /// `method_declaration`.
    ///
    /// Calls inside `func_literal`s are attributed to the enclosing
    /// named function (there are no anonymous named declarations in
    /// Go). `go`/`defer` statements contain ordinary `call_expression`
    /// nodes and are recorded like any other call. Method calls
    /// (`recv.M()`) and package-qualified calls (`pkg.F()`) are both
    /// [`Callee::Method`] — syntactically identical selector expressions;
    /// resolution decides which they are.
    pub fn call_sites(&self) -> Vec<FunctionCalls> {
        let mut funcs = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            if matches!(node.kind(), "function_declaration" | "method_declaration") {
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
                let container = if func.kind() == "method_declaration" {
                    func.child_by_field_name("receiver")
                        .and_then(|r| receiver_type(&r, &self.source))
                } else {
                    None
                };
                let mut calls = Vec::new();
                if let Some(body) = func.child_by_field_name("body") {
                    collect_go_calls(body, &self.source, &mut calls);
                }
                FunctionCalls {
                    name,
                    container,
                    range: range_of(&func),
                    calls,
                }
            })
            .collect()
    }
}

/// Whether a comment is a Go doc comment (`//` or `/* ... */`).
fn is_doc_comment(text: &str) -> bool {
    text.starts_with("//") || text.starts_with("/*")
}

/// Extract an [`Import`] from an `import_spec` node.
fn go_import(node: &Node, source: &str) -> Import {
    let path = node
        .child_by_field_name("path")
        .map(|n| unquote(node_text(&n, source)))
        .unwrap_or_default();
    let alias = node
        .child_by_field_name("name")
        .map(|n| node_text(&n, source).to_string());
    Import {
        module: path,
        alias,
        names: Vec::new(),
        level: 0,
        wildcard: false,
        range: range_of(node),
    }
}

/// Strip surrounding quotes from an import path literal.
fn unquote(text: &str) -> String {
    text.trim()
        .trim_matches(|c| c == '"' || c == '`')
        .to_string()
}

/// Receiver base type name for a method declaration, e.g. `Server` for
/// `(s *Server)` or `(s Server[T])`. `None` when the receiver has no
/// parameters (cannot happen in valid Go).
fn receiver_type(receiver: &Node, source: &str) -> Option<String> {
    // receiver is a parameter_list; take its first parameter_declaration.
    let mut cursor = receiver.walk();
    let decl = receiver
        .children(&mut cursor)
        .find(|c| c.kind() == "parameter_declaration")?;
    let ty = decl.child_by_field_name("type")?;
    let text = node_text(&ty, source).trim();
    // Strip pointer/slice markers and generic arguments for a stable
    // base name: `*Server` -> `Server`, `Server[T]` -> `Server`.
    let base = text
        .trim_start_matches('*')
        .trim_start_matches('[')
        .trim_end_matches(']');
    let base = base.split('[').next().unwrap_or(base).trim();
    if base.is_empty() {
        None
    } else {
        Some(base.to_string())
    }
}

/// Depth-first collection of `call_expression` nodes. `func_literal`s
/// are descended into so their calls are attributed to the enclosing
/// named function; nested named declarations cannot occur in Go.
fn collect_go_calls(node: Node, source: &str, out: &mut Vec<CallSite>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if node.kind() == "call_expression" {
        if let Some(callee) = go_callee_for(&node, source) {
            out.push(CallSite {
                callee,
                range: range_of(&node),
            });
        }
    }
    if matches!(
        node.kind(),
        "function_declaration" | "method_declaration" | "type_declaration" | "import_declaration"
    ) {
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_go_calls(child, source, out);
    }
}

fn go_callee_for(call: &Node, source: &str) -> Option<Callee> {
    let f = call.child_by_field_name("function")?;
    match f.kind() {
        "identifier" | "type_identifier" | "blank_identifier" => {
            let text = node_text(&f, source).trim();
            if text.is_empty() {
                None
            } else {
                Some(Callee::Path(text.to_string()))
            }
        }
        "selector_expression" => {
            let receiver = f
                .child_by_field_name("operand")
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
            // Parenthesized callees, func literals invoked inline, and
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

fn node_text<'a>(node: &Node, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or("")
}

/// Push symbols for one node into `out`. `const_spec`/`var_spec` emit
/// one symbol per declared name; all other kinds emit at most one.
fn symbols_for_node(node: &Node, source: &str, out: &mut Vec<Symbol>) {
    match node.kind() {
        "const_spec" | "var_spec" => {
            let kind = if node.kind() == "const_spec" {
                SymbolKind::Const
            } else {
                SymbolKind::Variable
            };
            let signature = node
                .child_by_field_name("type")
                .map(|n| normalize_ws(node_text(&n, source)))
                .unwrap_or_default();
            let mut cursor = node.walk();
            for name in node.children_by_field_name("name", &mut cursor) {
                let name_text = node_text(&name, source).to_string();
                if name_text.is_empty() {
                    continue;
                }
                out.push(Symbol {
                    attributes: Vec::new(),
                    visibility: None,
                    name: name_text,
                    kind,
                    range: range_of(&name),
                    detail: String::new(),
                    container: None,
                    signature: signature.clone(),
                });
            }
        }
        "package_clause" => {
            // `package foo` — the package name is the single
            // package_identifier child.
            let mut cursor = node.walk();
            if let Some(ident) = node
                .children(&mut cursor)
                .find(|c| c.kind() == "package_identifier")
            {
                let name = node_text(&ident, source).to_string();
                out.push(Symbol {
                    attributes: Vec::new(),
                    visibility: None,
                    name,
                    kind: SymbolKind::Module,
                    range: range_of(node),
                    detail: String::new(),
                    container: None,
                    signature: String::new(),
                });
            };
        }
        "function_declaration" | "method_declaration" => {
            if let Some(sym) = func_symbol(node, source) {
                out.push(sym);
            }
        }
        "type_spec" | "type_alias" => {
            if let Some(sym) = type_symbol(node, source) {
                out.push(sym);
            }
        }
        "import_spec" => {
            let text = node_text(node, source).trim().to_string();
            if text.is_empty() {
                return;
            }
            out.push(Symbol {
                attributes: Vec::new(),
                visibility: None,
                name: text.clone(),
                kind: SymbolKind::Use,
                range: range_of(node),
                detail: text,
                container: None,
                signature: String::new(),
            });
        }
        _ => {}
    }
}

fn func_symbol(node: &Node, source: &str) -> Option<Symbol> {
    let name = node
        .child_by_field_name("name")
        .map(|n| node_text(&n, source).to_string())
        .unwrap_or_default();
    if name.is_empty() {
        return None;
    }
    let detail = if node.kind() == "method_declaration" {
        node.child_by_field_name("receiver")
            .and_then(|r| receiver_type(&r, source))
            .unwrap_or_default()
    } else {
        String::new()
    };
    // Methods are contained by their receiver base type; Go has no
    // other named nesting (func literals produce no symbols).
    let container = if detail.is_empty() {
        None
    } else {
        Some(detail.clone())
    };
    let signature = go_signature(node, source);
    Some(Symbol {
        attributes: Vec::new(),
        visibility: None,
        name,
        kind: SymbolKind::Function,
        range: range_of(node),
        detail,
        container,
        signature,
    })
}

fn type_symbol(node: &Node, source: &str) -> Option<Symbol> {
    // `type_spec` and `type_alias` both carry name+type fields; the
    // underlying type text is recorded in `signature`.
    let name_node = node.child_by_field_name("name");
    let type_node = node.child_by_field_name("type");
    let name = name_node
        .map(|n| node_text(&n, source).to_string())
        .unwrap_or_default();
    if name.is_empty() {
        return None;
    }
    let kind = match type_node.map(|n| n.kind()) {
        Some("struct_type") => SymbolKind::Struct,
        Some("interface_type") => SymbolKind::Trait,
        _ => SymbolKind::TypeAlias,
    };
    let detail = type_node
        .map(|n| normalize_ws(node_text(&n, source)))
        .unwrap_or_default();
    Some(Symbol {
        attributes: Vec::new(),
        visibility: None,
        name,
        kind,
        range: range_of(node),
        detail: detail.clone(),
        container: None,
        signature: detail,
    })
}

/// `parameters -> result` signature, whitespace-normalized. The
/// receiver is excluded (methods share the function signature shape).
fn go_signature(node: &Node, source: &str) -> String {
    let params = node
        .child_by_field_name("parameters")
        .map(|n| node_text(&n, source))
        .unwrap_or("");
    let result = node
        .child_by_field_name("result")
        .map(|n| node_text(&n, source))
        .unwrap_or("");
    if result.trim().is_empty() {
        normalize_ws(params)
    } else {
        normalize_ws(&format!("{params} -> {result}"))
    }
}

/// Collapse all whitespace runs to single spaces for stable comparison.
fn normalize_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Go export rule: a capitalized first rune makes the identifier
/// visible outside its package (`"public"`); anything else is
/// package-scoped (`"package"`). Unicode-aware via `char::is_uppercase`.
fn go_visibility(name: &str) -> Option<String> {
    let first = name.chars().next()?;
    if !first.is_alphabetic() {
        return Some("package".to_string());
    }
    Some(
        if first.is_uppercase() {
            "public"
        } else {
            "package"
        }
        .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/go-sample")
            .join(rel)
    }

    #[test]
    fn parses_fixture_package_and_functions() {
        let f = GoFile::parse(&fixture("main.go")).unwrap();
        assert!(!f.has_error());
        let symbols = f.symbols();
        let main = symbols
            .iter()
            .find(|s| s.kind == SymbolKind::Function && s.name == "main")
            .expect("main function");
        assert_eq!(main.signature, "()");
        assert!(symbols
            .iter()
            .any(|s| s.kind == SymbolKind::Module && s.name == "main"));
    }

    #[test]
    fn extracts_comments() {
        let f = GoFile::parse(&fixture("main.go")).unwrap();
        let comments = f.comments();
        assert!(comments.iter().any(|c| c.text.starts_with("//")));
    }

    #[test]
    fn detects_syntax_errors_without_failing() {
        let f = GoFile::parse_str(
            PathBuf::from("broken.go"),
            "package p\n\nfunc ok() {}\nfunc broken( {\n".to_string(),
        );
        assert!(f.has_error());
        assert!(f.symbols().iter().any(|s| s.name == "ok"));
    }

    #[test]
    fn extracts_structured_imports() {
        let src = "package p\n\nimport \"fmt\"\nimport (\n\tf \"example.com/x\"\n\t. \"example.com/y\"\n\t_ \"example.com/z\"\n)\n";
        let f = GoFile::parse_str(PathBuf::from("t.go"), src.to_string());
        let imports = f.imports();
        let view: Vec<_> = imports
            .iter()
            .map(|i| (i.module.clone(), i.alias.clone()))
            .collect();
        assert_eq!(
            view,
            vec![
                ("fmt".to_string(), None),
                ("example.com/x".to_string(), Some("f".to_string())),
                ("example.com/y".to_string(), Some(".".to_string())),
                ("example.com/z".to_string(), Some("_".to_string())),
            ]
        );
        assert!(imports
            .iter()
            .all(|i| i.range.end_byte > i.range.start_byte));
    }

    #[test]
    fn semantic_model_collects_file_semantics() {
        let src = "// Package docs.\npackage p\n\nimport \"fmt\"\n\n// Greet prints a greeting.\nfunc Greet() {\n\tfmt.Println(\"hi\")\n}\n";
        let f = GoFile::parse_str(PathBuf::from("t.go"), src.to_string());
        let model = f.semantic_model();
        assert_eq!(model.language, Language::Go);
        assert!(model.symbols.iter().any(|s| s.name == "Greet"));
        assert_eq!(model.imports.len(), 1);
        // file_doc collects every doc comment in the file.
        assert_eq!(model.file_doc, "Package docs.\nGreet prints a greeting.");
        let greet_idx = model
            .symbols
            .iter()
            .position(|s| s.name == "Greet")
            .unwrap();
        assert_eq!(
            model.symbol_docs[greet_idx].as_deref(),
            Some("Greet prints a greeting.")
        );
    }

    #[test]
    fn classifies_type_specs() {
        let src = "package p\n\ntype S struct { x int }\ntype I interface { M() }\ntype A = int\ntype L []string\n";
        let f = GoFile::parse_str(PathBuf::from("t.go"), src.to_string());
        let symbols = f.symbols();
        let kind_of = |name: &str| {
            symbols
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.kind)
                .unwrap_or_else(|| panic!("missing symbol {name}"))
        };
        assert_eq!(kind_of("S"), SymbolKind::Struct);
        assert_eq!(kind_of("I"), SymbolKind::Trait);
        assert_eq!(kind_of("A"), SymbolKind::TypeAlias);
        assert_eq!(kind_of("L"), SymbolKind::TypeAlias);

        let signature_of = |name: &str| {
            symbols
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.signature.as_str())
                .unwrap_or_else(|| panic!("missing symbol {name}"))
        };
        assert_eq!(signature_of("S"), "struct { x int }");
        assert_eq!(signature_of("I"), "interface { M() }");
        assert_eq!(signature_of("A"), "int");
        assert_eq!(signature_of("L"), "[]string");
    }

    #[test]
    fn emits_one_symbol_per_const_and_var_name() {
        let src = "package p\n\nconst (\n\ta = 1\n\tb, c = 2, 3\n\ttyped int = 4\n)\nvar d, e int\nvar f = \"x\"\n";
        let f = GoFile::parse_str(PathBuf::from("t.go"), src.to_string());
        let symbols = f.symbols();
        let names: Vec<_> = symbols
            .iter()
            .filter(|s| s.kind == SymbolKind::Const || s.kind == SymbolKind::Variable)
            .map(|s| (s.name.as_str(), s.kind))
            .collect();
        assert!(names.contains(&("a", SymbolKind::Const)));
        assert!(names.contains(&("b", SymbolKind::Const)));
        assert!(names.contains(&("c", SymbolKind::Const)));
        assert!(names.contains(&("typed", SymbolKind::Const)));
        assert!(names.contains(&("d", SymbolKind::Variable)));
        assert!(names.contains(&("e", SymbolKind::Variable)));
        assert!(names.contains(&("f", SymbolKind::Variable)));

        let signature_of = |name: &str| {
            symbols
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.signature.as_str())
                .unwrap_or_else(|| panic!("missing symbol {name}"))
        };
        assert_eq!(signature_of("typed"), "int");
        assert_eq!(signature_of("d"), "int");
        assert_eq!(signature_of("e"), "int");
        assert_eq!(signature_of("f"), "");
    }

    #[test]
    fn records_method_receiver_and_signature() {
        let f = GoFile::parse(&fixture("internal/transform/transform.go")).unwrap();
        let symbols = f.symbols();
        let method = symbols
            .iter()
            .find(|s| s.kind == SymbolKind::Function && s.name == "Format")
            .expect("Format method");
        assert_eq!(method.detail, "Record");
        assert_eq!(method.signature, "() -> string");
        // Methods are contained by their receiver base type.
        assert_eq!(method.container.as_deref(), Some("Record"));
        assert_eq!(method.qualified_name(), "Record::Format");
        let free = symbols
            .iter()
            .find(|s| s.kind == SymbolKind::Function && s.name == "TransformRecord")
            .expect("TransformRecord function");
        assert!(free.detail.is_empty());
        assert!(free.container.is_none());
        assert_eq!(free.signature, "(s string) -> string");
    }

    #[test]
    fn extracts_call_sites_with_selectors_and_literals() {
        let src = "package p\n\nfunc helper() {}\n\nfunc run() {\n\thelper()\n\tgo func() { helper() }()\n\tdefer cleanup()\n}\n\nfunc cleanup() {}\n";
        let f = GoFile::parse_str(PathBuf::from("t.go"), src.to_string());
        let calls = f.call_sites();
        let run = calls
            .iter()
            .find(|c| c.name == "run")
            .expect("run function calls");
        // helper() directly, helper() inside the func literal, cleanup()
        // via defer. The literal's own `()` invocation is a call on a
        // func_literal and is recorded as an empty-ish path — check the
        // named callees are all present.
        let callees: Vec<String> = run
            .calls
            .iter()
            .map(|c| match &c.callee {
                Callee::Path(p) => p.clone(),
                Callee::Method { receiver, name } => format!("{receiver}.{name}"),
            })
            .collect();
        assert!(callees.iter().any(|c| c == "helper"));
        assert!(callees.iter().any(|c| c == "cleanup"));
        assert_eq!(callees.iter().filter(|c| *c == "helper").count(), 2);
    }

    #[test]
    fn records_selector_calls_as_method_callees() {
        let f = GoFile::parse(&fixture("main.go")).unwrap();
        let calls = f.call_sites();
        let main = calls.iter().find(|c| c.name == "main").unwrap();
        let has = |recv: &str, name: &str| {
            main.calls.iter().any(|c| {
                matches!(&c.callee, Callee::Method { receiver, name: n }
                    if receiver == recv && n == name)
            })
        };
        assert!(has("transform", "TransformRecord"));
        assert!(has("fmt", "Println"));
    }

    #[test]
    fn visibility_follows_export_case() {
        let f = GoFile::parse_str(
            PathBuf::from("t.go"),
            "package p\n\nfunc Exported() {}\nfunc hidden() {}\ntype T struct{}\ntype t struct{}\n"
                .to_string(),
        );
        let vis_of = |name: &str| {
            f.symbols()
                .iter()
                .find(|s| s.name == name)
                .unwrap_or_else(|| panic!("{name}"))
                .visibility
                .clone()
        };
        assert_eq!(vis_of("Exported").as_deref(), Some("public"));
        assert_eq!(vis_of("hidden").as_deref(), Some("package"));
        assert_eq!(vis_of("T").as_deref(), Some("public"));
        assert_eq!(vis_of("t").as_deref(), Some("package"));
    }
}

#[cfg(test)]
mod depth_tests {
    use super::*;
    use std::path::PathBuf;

    const DEPTH: usize = 20_000;

    fn deep_file() -> GoFile {
        let mut src = String::from(
            "package p
func f() int {
	return ",
        );
        src.push_str(&"(".repeat(DEPTH));
        src.push('1');
        src.push_str(&")".repeat(DEPTH));
        src.push_str(
            "
}
",
        );
        GoFile::parse_str(PathBuf::from("deep.go"), src)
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
