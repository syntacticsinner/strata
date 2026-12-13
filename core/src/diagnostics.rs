//! Structured diagnostics (roadmap 2E/E3).
//!
//! Diagnostics are first-class, storable facts: parse errors, missing
//! tokens, unsupported constructs, analysis findings, and unknowns.
//! They carry a stable `kind`, a `severity`, a human-readable message,
//! and a source location so consumers never parse human text.

use serde::{Deserialize, Serialize};

/// Diagnostic severity, ordered roughly by urgency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// The construct could not be understood; analysis of it is
    /// unreliable (e.g. a tree-sitter `ERROR` node).
    Error,
    /// Suspicious but probably intentional (e.g. a missing token the
    /// parser recovered around).
    Warning,
    /// Informational note, e.g. an unsupported construct skipped by a
    /// frontend.
    Info,
    /// The analysis deliberately did not cover this area; consumers
    /// should treat results as incomplete rather than wrong.
    Unknown,
}

/// Stable diagnostic kind vocabulary. Bump-compatible additions only:
/// consumers must tolerate kinds they do not recognize.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticKind {
    /// Tree-sitter `ERROR` node: the parser could not recover cleanly.
    ParseError,
    /// Tree-sitter `is_missing` node: an expected token is absent.
    MissingToken,
    /// A construct the frontend recognizes but does not model.
    UnsupportedConstruct,
    /// A finding produced by an analysis engine.
    AnalysisFinding,
    /// An area the analysis explicitly did not cover.
    Unknown,
}

/// One structured diagnostic attached to a source location.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    /// Stable kind from [`DiagnosticKind`].
    pub kind: DiagnosticKind,
    /// How urgent the diagnostic is.
    pub severity: Severity,
    /// Human-readable message (for display; not a contract).
    pub message: String,
    /// Repository-relative or absolute file path the diagnostic
    /// belongs to.
    pub file: String,
    /// 0-based start row (tree-sitter convention, matching
    /// [`crate::dataflow::SourcePos`]).
    pub row: usize,
    /// 0-based start column in bytes.
    pub col: usize,
    /// Optional 0-based end position (exclusive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_row: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_col: Option<usize>,
    /// Short source excerpt around the diagnostic, whitespace
    /// collapsed, for display only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
    /// Stable rule identifier (`producer.rule`-style, e.g.
    /// `dataflow.dead-store`, `E0106`, `F401`, `no-unused-vars`) when
    /// the producer has one — the machine-readable contract consumers
    /// should match on instead of `message`. `None` for producers
    /// without rule identities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_id: Option<String>,
    /// Producer that emitted the diagnostic (frontend name or
    /// analysis engine id).
    pub producer: String,
}

impl Diagnostic {
    /// Build a diagnostic at a 0-based position.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        kind: DiagnosticKind,
        severity: Severity,
        message: impl Into<String>,
        file: impl Into<String>,
        row: usize,
        col: usize,
        producer: impl Into<String>,
    ) -> Self {
        Diagnostic {
            kind,
            severity,
            message: message.into(),
            file: file.into(),
            row,
            col,
            end_row: None,
            end_col: None,
            snippet: None,
            rule_id: None,
            producer: producer.into(),
        }
    }

    /// Attach a stable rule id (`{area}.{rule}`, see the `rule_id`
    /// field docs) for `strata disagree` rule-level agreement.
    pub fn with_rule_id(mut self, rule_id: &str) -> Self {
        self.rule_id = Some(rule_id.to_string());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_round_trips_json() {
        let d = Diagnostic {
            end_row: Some(3),
            end_col: Some(9),
            snippet: Some("let x = ;".to_string()),
            rule_id: Some("rust.parse.unexpected-token".to_string()),
            ..Diagnostic::new(
                DiagnosticKind::ParseError,
                Severity::Error,
                "syntax error",
                "src/main.rs",
                2,
                4,
                "rust-frontend",
            )
        };
        let v = serde_json::to_value(&d).unwrap();
        assert_eq!(v["kind"], "parse_error");
        assert_eq!(v["severity"], "error");
        let back: Diagnostic = serde_json::from_value(v).unwrap();
        assert_eq!(back, d);
    }
}
