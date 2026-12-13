//! Shared syntax-diagnostic extraction for tree-sitter frontends
//! (roadmap 2E/E3).
//!
//! Walks a parse tree and reports structured [`Diagnostic`]s for
//! `ERROR` nodes (outermost only — children of an error subtree are
//! not double-reported) and `is_missing` nodes (expected tokens the
//! parser recovered around). Frontends expose these via a
//! `diagnostics()` method; analyses may store them as facts.

use std::path::Path;

use strata_core::diagnostics::{Diagnostic, DiagnosticKind, Severity};
use tree_sitter::{Node, Tree};

/// Maximum snippet length, in bytes of source text.
const MAX_SNIPPET: usize = 80;

/// Extract parse diagnostics from `tree` for the file at `path`.
/// `producer` identifies the emitting frontend (e.g. `"rust"`).
pub fn tree_diagnostics(tree: &Tree, path: &Path, source: &str, producer: &str) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if node.is_error() {
            out.push(error_diagnostic(&node, path, source, producer));
            // Do not descend: everything inside an ERROR subtree is
            // part of the same syntax error.
            continue;
        }
        if node.is_missing() {
            out.push(missing_diagnostic(&node, path, source, producer));
            continue;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            stack.push(child);
        }
    }
    out
}

fn error_diagnostic(node: &Node, path: &Path, source: &str, producer: &str) -> Diagnostic {
    let mut d = Diagnostic::new(
        DiagnosticKind::ParseError,
        Severity::Error,
        format!("syntax error ({})", node.kind()),
        path.display().to_string(),
        node.start_position().row,
        node.start_position().column,
        producer,
    );
    let end = node.end_position();
    if end.row != d.row || end.column != d.col {
        d.end_row = Some(end.row);
        d.end_col = Some(end.column);
    }
    d.snippet = snippet(node, source);
    d.rule_id = Some(format!("{producer}.parse-error"));
    d
}

fn missing_diagnostic(node: &Node, path: &Path, source: &str, producer: &str) -> Diagnostic {
    let mut d = Diagnostic::new(
        DiagnosticKind::MissingToken,
        Severity::Warning,
        format!("missing `{}`", node.kind()),
        path.display().to_string(),
        node.start_position().row,
        node.start_position().column,
        producer,
    );
    let end = node.end_position();
    d.end_row = Some(end.row);
    d.end_col = Some(end.column);
    d.snippet = snippet(node, source);
    d.rule_id = Some(format!("{producer}.missing-token"));
    d
}

fn snippet(node: &Node, source: &str) -> Option<String> {
    let text = node.utf8_text(source.as_bytes()).ok()?;
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    Some(collapsed.chars().take(MAX_SNIPPET).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rust::RustFile;
    use std::path::PathBuf;

    #[test]
    fn reports_error_nodes() {
        let f = RustFile::parse_str(
            PathBuf::from("bad.rs"),
            "fn main() { let x = ; }\n".to_string(),
        );
        let ds = f.diagnostics();
        assert!(!ds.is_empty());
        assert!(ds.iter().any(|d| d.kind == DiagnosticKind::ParseError));
    }

    #[test]
    fn clean_file_has_no_diagnostics() {
        let f = RustFile::parse_str(
            PathBuf::from("ok.rs"),
            "fn main() { let x = 1; }\n".to_string(),
        );
        assert!(f.diagnostics().is_empty());
    }
}
