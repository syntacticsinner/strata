//! Python language frontend.
//!
//! Tier 1 (syntax parsing via tree-sitter), Tier 2 (local semantics:
//! function/class/import declarations, comments), and Tier 3-lite
//! (`imports`, `call_sites`, and [`crate::python_project::PythonProject`]
//! module/import resolution). Dynamic imports (`importlib`,
//! `__import__`), `sys.path` manipulation, and star-import expansion are
//! out of scope — see `PythonProject` for the documented resolution
//! subset.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tree_sitter::{Node, Parser, Tree};

pub use crate::model::{
    CallSite, Callee, Comment, FunctionCalls, Position, Symbol, SymbolKind, TextRange, Tier,
};

pub mod cfg;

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

    /// All import statements in the file, in source order (Tier 2).
    ///
    /// Covers `import a.b [as x]`, `from a.b import c [as d]`, and
    /// relative `from . import x` / `from ..pkg import y` forms.
    /// `from __future__ import ...` is reported as a `From` import of
    /// `__future__`. Dynamic imports are not expressions in the grammar
    /// and are not covered.
    pub fn imports(&self) -> Vec<PyImport> {
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            match node.kind() {
                "import_statement" => {
                    let mut cursor = node.walk();
                    for name in node.children_by_field_name("name", &mut cursor) {
                        out.push(import_entry(&name, &self.source));
                    }
                }
                "import_from_statement" => {
                    out.push(from_import(&node, &self.source));
                }
                "future_import_statement" => {
                    out.push(PyImport::From {
                        level: 0,
                        module: Some("__future__".to_string()),
                        names: from_names(&node, &self.source),
                        wildcard: false,
                    });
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

    /// Call expressions grouped by enclosing `function_definition`.
    ///
    /// Every `function_definition` — module-level functions, methods,
    /// and nested functions — gets its own entry. `FunctionCalls::name`
    /// is the bare function name; `container` carries the enclosing
    /// scope qualifier (`Class` for a method, `Class::method` for a
    /// function nested inside a method). Calls inside lambdas are
    /// attributed to the enclosing function; calls in class bodies
    /// (outside any function) are not recorded. Decorator expressions
    /// are not part of the function body and are not scanned.
    pub fn call_sites(&self) -> Vec<FunctionCalls> {
        let mut out = Vec::new();
        let mut scopes = Vec::new();
        collect_py_functions(self.tree.root_node(), &self.source, &mut scopes, &mut out);
        out
    }
}

/// One import statement binding, normalized across `import` and
/// `from ... import` forms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PyImport {
    /// `import a.b` or `import a.b as x`. `alias` is the `as` name when
    /// present; without it the bound name is the first dotted segment.
    Import {
        module: String,
        alias: Option<String>,
    },
    /// `from <dots><module> import n1, n2 as m2`.
    ///
    /// `level` is the number of leading dots (0 = absolute import);
    /// `module` is the dotted module after the dots (`None` for bare
    /// `from . import x`). `names` holds `(original, bound)` pairs where
    /// `bound` is the alias when present. `wildcard` marks `import *`.
    From {
        level: usize,
        module: Option<String>,
        names: Vec<(String, String)>,
        wildcard: bool,
    },
}

/// Build a [`PyImport::Import`] from one `name` child of an
/// `import_statement` (`dotted_name` or `aliased_import`).
fn import_entry(node: &Node, source: &str) -> PyImport {
    if node.kind() == "aliased_import" {
        let module = node
            .child_by_field_name("name")
            .map(|n| dotted_text(&n, source))
            .unwrap_or_default();
        let alias = node
            .child_by_field_name("alias")
            .map(|n| node_text(&n, source).to_string());
        PyImport::Import { module, alias }
    } else {
        PyImport::Import {
            module: dotted_text(node, source),
            alias: None,
        }
    }
}

/// Build a [`PyImport::From`] from an `import_from_statement` node.
fn from_import(node: &Node, source: &str) -> PyImport {
    let module_name = node.child_by_field_name("module_name");
    let (level, module) = match module_name {
        Some(m) if m.kind() == "relative_import" => {
            let text = node_text(&m, source);
            let level = text.chars().take_while(|c| *c == '.').count();
            let rest = text[level..].trim();
            (
                level,
                if rest.is_empty() {
                    None
                } else {
                    Some(rest.to_string())
                },
            )
        }
        Some(m) => (0, Some(dotted_text(&m, source))),
        None => (0, None),
    };
    let wildcard = node
        .children(&mut node.walk())
        .any(|c| c.kind() == "wildcard_import");
    PyImport::From {
        level,
        module,
        names: from_names(node, source),
        wildcard,
    }
}

/// `(original, bound)` name pairs from the `name` fields of an import
/// statement (`dotted_name` or `aliased_import` children).
fn from_names(node: &Node, source: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut cursor = node.walk();
    for name in node.children_by_field_name("name", &mut cursor) {
        if name.kind() == "aliased_import" {
            let orig = name
                .child_by_field_name("name")
                .map(|n| dotted_text(&n, source))
                .unwrap_or_default();
            let bound = name
                .child_by_field_name("alias")
                .map(|n| node_text(&n, source).to_string())
                .unwrap_or_else(|| orig.clone());
            out.push((orig, bound));
        } else {
            let text = dotted_text(&name, source);
            out.push((text.clone(), text));
        }
    }
    out
}

/// Dotted text of a `dotted_name`/`attribute`-shaped node
/// (`a.b.c`), falling back to trimmed source text.
fn dotted_text(node: &Node, source: &str) -> String {
    if node.kind() == "dotted_name" || node.kind() == "attribute" {
        let mut parts = Vec::new();
        flatten_dotted(node, source, &mut parts);
        if !parts.is_empty() {
            return parts.join(".");
        }
    }
    node_text(node, source).trim().to_string()
}

fn flatten_dotted(node: &Node, source: &str, out: &mut Vec<String>) {
    match node.kind() {
        "identifier" => out.push(node_text(node, source).to_string()),
        "dotted_name" => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                if child.kind() == "identifier" {
                    flatten_dotted(&child, source, out);
                }
            }
        }
        "attribute" => {
            if let Some(obj) = node.child_by_field_name("object") {
                flatten_dotted(&obj, source, out);
            }
            if let Some(attr) = node.child_by_field_name("attribute") {
                flatten_dotted(&attr, source, out);
            }
        }
        _ => {
            let text = node_text(node, source).trim();
            if !text.is_empty() {
                out.push(text.to_string());
            }
        }
    }
}

/// Recursive walk collecting `function_definition` nodes with their
/// enclosing scope qualifiers. Nested definitions are visited with an
/// extended scope stack; calls are collected per function by
/// [`collect_py_calls`].
fn collect_py_functions(
    node: Node,
    source: &str,
    scopes: &mut Vec<String>,
    out: &mut Vec<FunctionCalls>,
) {
    match node.kind() {
        "function_definition" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(&n, source).to_string())
                .unwrap_or_else(|| "<anonymous>".to_string());
            let container = if scopes.is_empty() {
                None
            } else {
                Some(scopes.join("::"))
            };
            let mut calls = Vec::new();
            if let Some(body) = node.child_by_field_name("body") {
                collect_py_calls(body, source, &mut calls);
            }
            out.push(FunctionCalls {
                name: name.clone(),
                container,
                range: TextRange::of(&node),
                calls,
            });
            scopes.push(name);
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                collect_py_functions(child, source, scopes, out);
            }
            scopes.pop();
            return;
        }
        "class_definition" => {
            if let Some(name) = node.child_by_field_name("name") {
                scopes.push(node_text(&name, source).to_string());
                let mut cursor = node.walk();
                for child in node.children(&mut cursor) {
                    collect_py_functions(child, source, scopes, out);
                }
                scopes.pop();
                return;
            }
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_py_functions(child, source, scopes, out);
    }
}

/// Depth-first collection of `call` nodes. Nested `function_definition`
/// and `class_definition` nodes are skipped — they produce their own
/// `FunctionCalls` entries — while lambdas are descended into so their
/// calls are attributed to the enclosing function.
fn collect_py_calls(node: Node, source: &str, out: &mut Vec<CallSite>) {
    if node.kind() == "call" {
        if let Some(callee) = py_callee_for(&node, source) {
            out.push(CallSite {
                callee,
                range: TextRange::of(&node),
            });
        }
    }
    if matches!(node.kind(), "function_definition" | "class_definition") {
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_py_calls(child, source, out);
    }
}

fn py_callee_for(call: &Node, source: &str) -> Option<Callee> {
    let f = call.child_by_field_name("function")?;
    match f.kind() {
        "identifier" => {
            let text = node_text(&f, source).trim();
            if text.is_empty() {
                None
            } else {
                Some(Callee::Path(text.to_string()))
            }
        }
        "attribute" => {
            // `self.m(...)` / `cls.m(...)` become method callees; every
            // other attribute chain is treated as a dotted path.
            if let Some(root) = attribute_root(&f, source) {
                if root == "self" || root == "cls" {
                    let name = f
                        .child_by_field_name("attribute")
                        .map(|n| node_text(&n, source).to_string())
                        .unwrap_or_default();
                    if !name.is_empty() {
                        return Some(Callee::Method {
                            receiver: root.to_string(),
                            name,
                        });
                    }
                }
            }
            let text = dotted_text(&f, source);
            if text.is_empty() {
                None
            } else {
                Some(Callee::Path(text))
            }
        }
        _ => {
            let text = node_text(&f, source).trim();
            if text.is_empty() {
                None
            } else {
                Some(Callee::Path(text.to_string()))
            }
        }
    }
}

/// Leftmost identifier of an attribute chain (`a.b.c` -> `a`).
fn attribute_root<'a>(node: &Node, source: &'a str) -> Option<&'a str> {
    let mut cur = *node;
    loop {
        match cur.kind() {
            "attribute" => cur = cur.child_by_field_name("object")?,
            "identifier" => return Some(node_text(&cur, source)),
            _ => return None,
        }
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

    #[test]
    fn extracts_structured_imports() {
        let src = "import json\nimport os.path as p\nfrom a.b import c, d as e\nfrom . import x\nfrom ..pkg import y\nfrom .mod import z\n";
        let f = PythonFile::parse_str(PathBuf::from("t.py"), src.to_string());
        let imports = f.imports();
        assert_eq!(
            imports,
            vec![
                PyImport::Import {
                    module: "json".to_string(),
                    alias: None
                },
                PyImport::Import {
                    module: "os.path".to_string(),
                    alias: Some("p".to_string())
                },
                PyImport::From {
                    level: 0,
                    module: Some("a.b".to_string()),
                    names: vec![
                        ("c".to_string(), "c".to_string()),
                        ("d".to_string(), "e".to_string())
                    ],
                    wildcard: false
                },
                PyImport::From {
                    level: 1,
                    module: None,
                    names: vec![("x".to_string(), "x".to_string())],
                    wildcard: false
                },
                PyImport::From {
                    level: 2,
                    module: Some("pkg".to_string()),
                    names: vec![("y".to_string(), "y".to_string())],
                    wildcard: false
                },
                PyImport::From {
                    level: 1,
                    module: Some("mod".to_string()),
                    names: vec![("z".to_string(), "z".to_string())],
                    wildcard: false
                },
            ]
        );
    }

    #[test]
    fn detects_wildcard_import() {
        let f = PythonFile::parse_str(PathBuf::from("t.py"), "from helpers import *\n".to_string());
        assert_eq!(
            f.imports(),
            vec![PyImport::From {
                level: 0,
                module: Some("helpers".to_string()),
                names: vec![],
                wildcard: true
            }]
        );
    }

    #[test]
    fn extracts_call_sites_with_containers() {
        let src = r#"
import helpers

def free():
    helpers.fmt(1)
    local()

def local():
    pass

class Greeter:
    def hello(self):
        self.helper()
        Greeter.static()

    def helper(self):
        pass

    @staticmethod
    def static():
        inner()

def inner():
    pass

def outer():
    def nested():
        free()
    nested()
    f = lambda: local()
    f()
"#;
        let f = PythonFile::parse_str(PathBuf::from("t.py"), src.to_string());
        let calls = f.call_sites();
        let by_entity = |name: &str| {
            calls
                .iter()
                .find(|c| c.name == name)
                .unwrap_or_else(|| panic!("no function {name}"))
        };

        let free = by_entity("free");
        assert_eq!(free.container, None);
        assert_eq!(free.calls.len(), 2);
        assert_eq!(free.calls[0].callee, Callee::Path("helpers.fmt".into()));
        assert_eq!(free.calls[1].callee, Callee::Path("local".into()));

        let hello = by_entity("hello");
        assert_eq!(hello.container.as_deref(), Some("Greeter"));
        assert_eq!(
            hello.calls[0].callee,
            Callee::Method {
                receiver: "self".into(),
                name: "helper".into()
            }
        );
        assert_eq!(hello.calls[1].callee, Callee::Path("Greeter.static".into()));

        let static_m = by_entity("static");
        assert_eq!(static_m.container.as_deref(), Some("Greeter"));
        assert_eq!(static_m.calls[0].callee, Callee::Path("inner".into()));

        let nested = by_entity("nested");
        assert_eq!(nested.container.as_deref(), Some("outer"));
        assert_eq!(nested.calls[0].callee, Callee::Path("free".into()));

        // Lambda calls are attributed to `outer`; `f()` is a call too.
        let outer = by_entity("outer");
        assert_eq!(outer.calls.len(), 3);
        assert_eq!(outer.calls[0].callee, Callee::Path("nested".into()));
        assert_eq!(outer.calls[1].callee, Callee::Path("local".into()));
        assert_eq!(outer.calls[2].callee, Callee::Path("f".into()));
    }

    #[test]
    fn call_sites_skip_nested_bodies() {
        // Calls inside a nested def belong to the nested function, not
        // the enclosing one.
        let src = "def outer():\n    def inner():\n        target()\n    other()\n";
        let f = PythonFile::parse_str(PathBuf::from("t.py"), src.to_string());
        let calls = f.call_sites();
        let outer = calls.iter().find(|c| c.name == "outer").unwrap();
        let inner = calls.iter().find(|c| c.name == "inner").unwrap();
        assert_eq!(outer.calls.len(), 1);
        assert_eq!(outer.calls[0].callee, Callee::Path("other".into()));
        assert_eq!(inner.calls.len(), 1);
        assert_eq!(inner.calls[0].callee, Callee::Path("target".into()));
    }
}
