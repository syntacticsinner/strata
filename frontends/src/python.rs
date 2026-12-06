//! Python language frontend.
//!
//! Tier 1 (syntax parsing via tree-sitter) and Tier 2 (local semantics:
//! function/class/import declarations, comments). No cross-file resolution
//! yet — dynamic imports and `sys.path` semantics are out of scope for now.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tree_sitter::{Node, Parser, Tree};

pub use crate::model::{Comment, Position, Symbol, SymbolKind, TextRange, Tier};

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

    /// The syntax tree's root node kind (`module` for Python).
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
        out.reverse();
        out
    }

    /// All comments in the file, in source order (Tier 1).
    pub fn comments(&self) -> Vec<Comment> {
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "comment" {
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
        "function_definition" => SymbolKind::Function,
        "class_definition" => SymbolKind::Class,
        "import_statement" | "import_from_statement" | "future_import_statement" => SymbolKind::Use,
        _ => return None,
    };

    let (name, detail) = if kind == SymbolKind::Use {
        // Imports have no single `name` field covering the whole statement;
        // use the trimmed statement text as both name and detail.
        let text = node_text(node, source).trim().to_string();
        (text.clone(), text)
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
    }
}
