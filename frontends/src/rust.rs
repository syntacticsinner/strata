//! Rust language frontend.
//!
//! Tier 1 (syntax parsing via tree-sitter) and Tier 2 (local semantics:
//! symbol declarations, imports, comments) are implemented. Tier 3
//! cross-file resolution is not yet implemented; results declare their
//! tier per `docs/architecture/frontend-model.md`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tree_sitter::{Node, Parser, Tree};

pub use crate::model::{Comment, Position, Symbol, SymbolKind, TextRange, Tier};

pub mod cfg;

/// How a call's callee was written at the call site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Callee {
    /// `name(...)` or `a::b::name(...)` — a path or plain identifier.
    Path(String),
    /// `recv.name(...)` — a field/method call.
    Method { receiver: String, name: String },
}

/// One call expression found inside a function body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSite {
    pub callee: Callee,
    /// Source range of the whole call expression.
    pub range: TextRange,
}

/// Calls found within one `function_item` (free function or impl method).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionCalls {
    /// Function name as written (not qualified by impl type).
    pub name: String,
    /// Range of the `function_item` node.
    pub range: TextRange,
    pub calls: Vec<CallSite>,
}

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

    /// The syntax tree's root node kind (e.g. `source_file`).
    pub fn root_kind(&self) -> &'static str {
        self.tree.root_node().kind()
    }

    /// S-expression rendering of the syntax tree, for debugging and
    /// tests that assert on parse shape.
    pub fn to_sexp(&self) -> String {
        self.tree.root_node().to_sexp()
    }

    /// All symbol declarations in the file, in source order (Tier 2).
    pub fn symbols(&self) -> Vec<Symbol> {
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            if let Some(sym) = symbol_for_node(&node, &self.source) {
                out.push(sym);
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                stack.push(child);
            }
        }
        // Stack-based DFS is reversed; restore source order.
        out.reverse();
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
                    range: TextRange::of(&node),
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
                    range: TextRange::of(&func),
                    calls,
                }
            })
            .collect()
    }
}

/// Depth-first collection of `call_expression` nodes. Nested items
/// (including nested `function_item`s) are skipped — they produce their
/// own `FunctionCalls` entries — while closures are descended into so
/// their calls are attributed to the enclosing function.
fn collect_calls(node: Node, source: &str, out: &mut Vec<CallSite>) {
    if node.kind() == "call_expression" {
        if let Some(callee) = callee_for(&node, source) {
            out.push(CallSite {
                callee,
                range: TextRange::of(&node),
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

fn node_text<'a>(node: &Node, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or("")
}

fn symbol_for_node(node: &Node, source: &str) -> Option<Symbol> {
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
        _ => String::new(),
    };

    Some(Symbol {
        name,
        kind,
        range: TextRange::of(node),
        detail,
        signature,
    })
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
        // Method inside impl is also discovered.
        assert!(symbols.iter().any(|s| s.name == "method"));
    }
}
