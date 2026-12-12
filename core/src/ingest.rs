//! External-finding ingestion (capability catalog X5 first slice —
//! `docs/planning/capability-extensions.md`; see
//! `docs/decisions/external-finding-ingestion.md`).
//!
//! Tool diagnostics are normalized into [`crate::diagnostics::Diagnostic`]
//! values so they persist as ordinary `diagnostic` facts and flow through
//! `strata diagnostics`, `strata findings`, and SARIF export unchanged.
//!
//! First slice: `rustc --error-format=json` output (JSONL — one diagnostic
//! object per line). Mapping policy:
//!
//! - Top-level messages only; `children` (labels/notes/help) are ignored.
//! - Location = the primary span (`is_primary`), else the first span.
//!   Spanless top-level messages (e.g. "aborting due to N previous
//!   errors") are skipped — they carry no actionable location.
//! - `level`: `error` → [`Severity::Error`], `warning` →
//!   [`Severity::Warning`], everything else → [`Severity::Info`].
//! - Kind is always [`DiagnosticKind::AnalysisFinding`] — external
//!   analyzer output is not a parse diagnostic.
//! - rustc columns are 1-based *characters*; `Diagnostic.col` is
//!   0-based *bytes*. For ASCII sources they coincide; multibyte lines
//!   may drift — documented approximation.

use serde::Deserialize;

use crate::diagnostics::{Diagnostic, DiagnosticKind, Severity};

/// Producer tag stamped on ingested rustc diagnostics and their facts.
pub const RUSTC_PRODUCER: &str = "rustc";

#[derive(Debug, Deserialize)]
struct RustcMessage {
    message: String,
    level: String,
    #[serde(default)]
    spans: Vec<RustcSpan>,
}

#[derive(Debug, Deserialize)]
struct RustcSpan {
    file_name: String,
    line_start: usize,
    column_start: usize,
    #[serde(default)]
    line_end: Option<usize>,
    #[serde(default)]
    column_end: Option<usize>,
    #[serde(default)]
    is_primary: bool,
}

fn severity_for(level: &str) -> Severity {
    match level {
        "error" => Severity::Error,
        "warning" => Severity::Warning,
        _ => Severity::Info,
    }
}

/// Parse `rustc --error-format=json` output (one JSON object per line)
/// into diagnostics. Returns the diagnostics plus the count of skipped
/// spanless messages. Malformed lines are a hard error naming the line.
pub fn parse_rustc_json(text: &str) -> Result<(Vec<Diagnostic>, usize), String> {
    let mut diagnostics = Vec::new();
    let mut skipped = 0usize;
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let msg: RustcMessage =
            serde_json::from_str(line).map_err(|e| format!("rustc JSON line {}: {e}", i + 1))?;
        let Some(span) = msg
            .spans
            .iter()
            .find(|s| s.is_primary)
            .or_else(|| msg.spans.first())
        else {
            skipped += 1;
            continue;
        };
        // rustc positions are 1-based; Diagnostic is 0-based.
        let row = span.line_start.saturating_sub(1);
        let col = span.column_start.saturating_sub(1);
        let (end_row, end_col) = match (span.line_end, span.column_end) {
            (Some(er), Some(ec)) => (Some(er.saturating_sub(1)), Some(ec.saturating_sub(1))),
            _ => (None, None),
        };
        let mut d = Diagnostic::new(
            DiagnosticKind::AnalysisFinding,
            severity_for(&msg.level),
            msg.message,
            span.file_name.clone(),
            row,
            col,
            RUSTC_PRODUCER,
        );
        d.end_row = end_row;
        d.end_col = end_col;
        diagnostics.push(d);
    }
    Ok((diagnostics, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"message":"expected one of `!` or `::`, found `x`","level":"error","code":{"code":"E0106","explanation":null},"spans":[{"file_name":"src/lib.rs","byte_start":100,"byte_end":101,"line_start":3,"line_end":3,"column_start":9,"column_end":10,"is_primary":true,"text":[{"text":"fn f(x ) {}","highlight_start":8,"highlight_end":9}],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[]}
{"message":"unused variable: `y`","level":"warning","code":{"code":"unused_variables","explanation":null},"spans":[{"file_name":"src/lib.rs","byte_start":50,"byte_end":51,"line_start":2,"line_end":2,"column_start":5,"column_end":6,"is_primary":false,"text":[],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[]}
{"message":"aborting due to previous error","level":"error","spans":[],"children":[]}
"#;

    #[test]
    fn parses_levels_spans_and_skips_spanless() {
        let (diags, skipped) = parse_rustc_json(SAMPLE).unwrap();
        assert_eq!(diags.len(), 2);
        assert_eq!(skipped, 1);

        let e = &diags[0];
        assert_eq!(e.kind, DiagnosticKind::AnalysisFinding);
        assert_eq!(e.severity, Severity::Error);
        assert_eq!(e.file, "src/lib.rs");
        assert_eq!((e.row, e.col), (2, 8)); // 1-based -> 0-based
        assert_eq!((e.end_row, e.end_col), (Some(2), Some(9)));
        assert_eq!(e.producer, RUSTC_PRODUCER);

        let w = &diags[1];
        assert_eq!(w.severity, Severity::Warning);
        assert_eq!(w.row, 1);
    }

    #[test]
    fn empty_and_blank_lines_ok() {
        let (diags, skipped) = parse_rustc_json("\n  \n").unwrap();
        assert!(diags.is_empty());
        assert_eq!(skipped, 0);
    }

    #[test]
    fn malformed_line_names_line_number() {
        let err =
            parse_rustc_json("{\"message\":\"ok\",\"level\":\"error\",\"spans\":[]}\nnot json\n")
                .unwrap_err();
        assert!(err.contains("line 2"), "{err}");
    }
}
