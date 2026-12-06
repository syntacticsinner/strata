//! Rust language frontend.
//!
//! Tier 1 (syntax parsing via tree-sitter) and Tier 2 (local semantics:
//! symbol declarations, imports, comments) are implemented. Tier 3
//! cross-file resolution is not yet implemented; results declare their
//! tier per `docs/architecture/frontend-model.md`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tree_sitter::{Node, Parser, Point, Tree};

/// Highest frontend tier this module currently supports.
pub const SUPPORTED_TIER: Tier = Tier::Two;

/// Frontend capability tier, per `docs/architecture/frontend-model.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Zero = 0,
    One = 1,
    Two = 2,
    Three = 3,
    Four = 4,
    Five = 5,
}

/// A source position: zero-based row/column plus byte offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub byte: usize,
    pub row: usize,
    pub column: usize,
}

impl From<Point> for Position {
    fn from(p: Point) -> Self {
        Position {
            byte: 0,
            row: p.row,
            column: p.column,
        }
    }
}

/// A half-open source range `[start, end)` in bytes and rows/columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextRange {
    pub start_byte: usize,
    pub end_byte: usize,
    pub start_row: usize,
    pub start_col: usize,
    pub end_row: usize,
    pub end_col: usize,
}

impl TextRange {
    fn of(node: &Node) -> Self {
        TextRange {
            start_byte: node.start_byte(),
            end_byte: node.end_byte(),
            start_row: node.start_position().row,
            start_col: node.start_position().column,
            end_row: node.end_position().row,
            end_col: node.end_position().column,
        }
    }
}

/// Kind of a declared symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    Function,
    Struct,
    Enum,
    Union,
    Trait,
    Impl,
    Module,
    Use,
    Const,
    Static,
    TypeAlias,
    Macro,
}

impl SymbolKind {
    pub fn name(self) -> &'static str {
        match self {
            SymbolKind::Function => "function",
            SymbolKind::Struct => "struct",
            SymbolKind::Enum => "enum",
            SymbolKind::Union => "union",
            SymbolKind::Trait => "trait",
            SymbolKind::Impl => "impl",
            SymbolKind::Module => "module",
            SymbolKind::Use => "use",
            SymbolKind::Const => "const",
            SymbolKind::Static => "static",
            SymbolKind::TypeAlias => "type",
            SymbolKind::Macro => "macro",
        }
    }
}

/// A symbol declaration found in a Rust source file (Tier 2 output).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
    pub range: TextRange,
    /// Kind-specific detail: the self type for `impl`, the use tree text for
    /// `use` declarations, empty otherwise.
    pub detail: String,
}

/// A comment extracted from source (Tier 1 output).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub range: TextRange,
    /// Raw comment text including the comment marker(s).
    pub text: String,
}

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

    Some(Symbol {
        name,
        kind,
        range: TextRange::of(node),
        detail,
    })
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
