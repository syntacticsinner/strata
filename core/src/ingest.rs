//! External-finding ingestion (capability catalog X5 first slice —
//! `docs/planning/capability-extensions.md`; see
//! `docs/decisions/external-finding-ingestion.md`).
//!
//! Tool diagnostics are normalized into [`crate::diagnostics::Diagnostic`]
//! values so they persist as ordinary `diagnostic` facts and flow through
//! `strata diagnostics`, `strata findings`, and SARIF export unchanged.
//!
//! Second slice (2026-12-12): `ruff check --output-format=json` and
//! `eslint -f json` output. Both are JSON arrays; linter severity maps
//! to [`Severity`] and certainty is [`crate::fact_store::Certainty::Likely`]
//! per the per-tool authority policy in
//! `docs/decisions/external-finding-ingestion.md` (compiler-grade tools
//! → `Certain`, heuristic linters → `Likely`).
//!
//! rustc mapping policy:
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
use crate::fact_store::Certainty;

/// Producer tag stamped on ingested rustc diagnostics and their facts.
pub const RUSTC_PRODUCER: &str = "rustc";
/// Producer tag stamped on ingested ruff diagnostics and their facts.
pub const RUFF_PRODUCER: &str = "ruff";
/// Producer tag stamped on ingested eslint diagnostics and their facts.
pub const ESLINT_PRODUCER: &str = "eslint";

#[derive(Debug, Deserialize)]
struct RustcMessage {
    message: String,
    level: String,
    #[serde(default)]
    code: Option<RustcCode>,
    #[serde(default)]
    spans: Vec<RustcSpan>,
}

#[derive(Debug, Deserialize)]
struct RustcCode {
    #[serde(default)]
    code: Option<String>,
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
        d.rule_id = msg.code.as_ref().and_then(|c| c.code.clone());
        // ^ rustc's native rule id (`E0106`, `unused_variables`, ...).
        d.end_row = end_row;
        d.end_col = end_col;
        diagnostics.push(d);
    }
    Ok((diagnostics, skipped))
}

// ---------------------------------------------------------------------------
// ruff (`ruff check --output-format=json`)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct RuffLocation {
    row: usize,
    column: usize,
}

#[derive(Debug, Deserialize)]
struct RuffDiagnostic {
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    name: Option<String>,
    filename: String,
    location: Option<RuffLocation>,
    #[serde(default)]
    end_location: Option<RuffLocation>,
    message: String,
    #[serde(default)]
    severity: Option<String>,
}

fn ruff_severity(severity: Option<&str>) -> Severity {
    match severity {
        Some("error") | Some("fatal") => Severity::Error,
        Some("warning") => Severity::Warning,
        Some("info") => Severity::Info,
        // Lint findings without an explicit severity are warnings.
        _ => Severity::Warning,
    }
}

/// Parse `ruff check --output-format=json` output (a JSON array of
/// diagnostic objects) into diagnostics. Returns the diagnostics plus
/// the count of entries skipped for a missing location. Malformed
/// input is a hard error.
pub fn parse_ruff_json(text: &str) -> Result<(Vec<Diagnostic>, usize), String> {
    let entries: Vec<RuffDiagnostic> =
        serde_json::from_str(text).map_err(|e| format!("ruff JSON: {e}"))?;
    let mut diagnostics = Vec::new();
    let mut skipped = 0usize;
    for entry in entries {
        let Some(location) = entry.location else {
            skipped += 1;
            continue;
        };
        // ruff positions are 1-based; Diagnostic is 0-based.
        let row = location.row.saturating_sub(1);
        let col = location.column.saturating_sub(1);
        let (end_row, end_col) = match entry.end_location {
            Some(end) => (
                Some(end.row.saturating_sub(1)),
                Some(end.column.saturating_sub(1)),
            ),
            None => (None, None),
        };
        let code = entry.code.or(entry.name);
        let message = match &code {
            Some(c) => format!("[{c}] {}", entry.message),
            None => entry.message,
        };
        let mut d = Diagnostic::new(
            DiagnosticKind::AnalysisFinding,
            ruff_severity(entry.severity.as_deref()),
            message,
            entry.filename,
            row,
            col,
            RUFF_PRODUCER,
        );
        d.rule_id = code;
        d.end_row = end_row;
        d.end_col = end_col;
        diagnostics.push(d);
    }
    Ok((diagnostics, skipped))
}

// ---------------------------------------------------------------------------
// eslint (`eslint -f json` / `eslint -f json` formatter output)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct EslintMessage {
    #[serde(default, rename = "ruleId")]
    rule_id: Option<String>,
    #[serde(default)]
    severity: Option<i64>,
    message: String,
    #[serde(default)]
    line: Option<usize>,
    #[serde(default)]
    column: Option<usize>,
    #[serde(default, rename = "endLine")]
    end_line: Option<usize>,
    #[serde(default, rename = "endColumn")]
    end_column: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct EslintFileResult {
    #[serde(rename = "filePath")]
    file_path: String,
    #[serde(default)]
    messages: Vec<EslintMessage>,
}

fn eslint_severity(severity: Option<i64>) -> Option<Severity> {
    match severity {
        Some(2) => Some(Severity::Error),
        Some(1) => Some(Severity::Warning),
        // severity 0 means "off" — eslint should not emit it, skip.
        _ => None,
    }
}

/// Parse `eslint -f json` output (a JSON array of per-file result
/// objects) into diagnostics — one per message. Returns the
/// diagnostics plus the count of messages skipped for severity `off`
/// or a missing position. Malformed input is a hard error.
pub fn parse_eslint_json(text: &str) -> Result<(Vec<Diagnostic>, usize), String> {
    let files: Vec<EslintFileResult> =
        serde_json::from_str(text).map_err(|e| format!("eslint JSON: {e}"))?;
    let mut diagnostics = Vec::new();
    let mut skipped = 0usize;
    for file in files {
        for msg in file.messages {
            let (Some(severity), Some(line), Some(column)) =
                (eslint_severity(msg.severity), msg.line, msg.column)
            else {
                skipped += 1;
                continue;
            };
            // eslint positions are 1-based; Diagnostic is 0-based.
            let row = line.saturating_sub(1);
            let col = column.saturating_sub(1);
            let (end_row, end_col) = match (msg.end_line, msg.end_column) {
                (Some(er), Some(ec)) => (Some(er.saturating_sub(1)), Some(ec.saturating_sub(1))),
                _ => (None, None),
            };
            let message = match &msg.rule_id {
                Some(rule) => format!("[{rule}] {}", msg.message),
                None => msg.message,
            };
            let mut d = Diagnostic::new(
                DiagnosticKind::AnalysisFinding,
                severity,
                message,
                file.file_path.clone(),
                row,
                col,
                ESLINT_PRODUCER,
            );
            d.rule_id = msg.rule_id.clone();
            d.end_row = end_row;
            d.end_col = end_col;
            diagnostics.push(d);
        }
    }
    Ok((diagnostics, skipped))
}

/// Parse result shared by every ingest tool: diagnostics plus the
/// count of skipped entries.
pub type ParseResult = Result<(Vec<Diagnostic>, usize), String>;

/// Everything the CLI needs to ingest one tool's output format.
pub struct IngestSpec {
    /// Fact-store producer tag for the tool's diagnostics.
    pub producer: &'static str,
    /// Certainty stamped on stored facts (per-tool authority policy).
    pub certainty: Certainty,
    /// Provenance assumption recorded on stored facts.
    pub assumption: &'static str,
    /// Parse the captured output into `(diagnostics, skipped)`.
    pub parse: fn(&str) -> ParseResult,
}

/// Supported ingest tools and their normalization specs.
pub fn ingest_spec(tool: &str) -> Option<IngestSpec> {
    Some(match tool {
        "rustc" => IngestSpec {
            producer: RUSTC_PRODUCER,
            certainty: Certainty::Certain,
            assumption: "imported from rustc --error-format=json output",
            parse: parse_rustc_json,
        },
        "ruff" => IngestSpec {
            producer: RUFF_PRODUCER,
            certainty: Certainty::Likely,
            assumption: "imported from ruff --output-format=json output",
            parse: parse_ruff_json,
        },
        "eslint" => IngestSpec {
            producer: ESLINT_PRODUCER,
            certainty: Certainty::Likely,
            assumption: "imported from eslint -f json output",
            parse: parse_eslint_json,
        },
        _ => return None,
    })
}

/// Comma-separated list of supported tool names (for usage text).
pub fn supported_tools() -> &'static str {
    "rustc, ruff, eslint"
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
        assert_eq!(e.rule_id.as_deref(), Some("E0106"));

        let w = &diags[1];
        assert_eq!(w.severity, Severity::Warning);
        assert_eq!(w.row, 1);
        assert_eq!(w.rule_id.as_deref(), Some("unused_variables"));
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

    const RUFF_SAMPLE: &str = r#"[
      {"code":"F401","filename":"src/app.py","location":{"row":3,"column":8},"end_location":{"row":3,"column":11},"message":"`os` imported but unused","name":"unused-import","severity":"warning","url":"https://docs.astral.sh/ruff/rules/unused-import"},
      {"code":"E999","filename":"src/bad.py","location":{"row":1,"column":1},"message":"SyntaxError: invalid syntax","name":"syntax-error","severity":"error"},
      {"code":"I001","filename":"src/noloc.py","message":"unlocatable","name":"unsorted-imports"}
    ]"#;

    #[test]
    fn ruff_parses_array_and_prefixes_code() {
        let (diags, skipped) = parse_ruff_json(RUFF_SAMPLE).unwrap();
        assert_eq!(diags.len(), 2);
        assert_eq!(skipped, 1);

        let w = &diags[0];
        assert_eq!(w.producer, RUFF_PRODUCER);
        assert_eq!(w.severity, Severity::Warning);
        assert_eq!(w.file, "src/app.py");
        assert_eq!((w.row, w.col), (2, 7));
        assert_eq!((w.end_row, w.end_col), (Some(2), Some(10)));
        assert_eq!(w.message, "[F401] `os` imported but unused");
        assert_eq!(w.rule_id.as_deref(), Some("F401"));

        let e = &diags[1];
        assert_eq!(e.severity, Severity::Error);
        assert_eq!(e.message, "[E999] SyntaxError: invalid syntax");
        assert_eq!(e.rule_id.as_deref(), Some("E999"));
    }

    #[test]
    fn ruff_missing_severity_defaults_to_warning() {
        let (diags, _) = parse_ruff_json(
            r#"[{"code":"F841","filename":"a.py","location":{"row":1,"column":1},"message":"x"}]"#,
        )
        .unwrap();
        assert_eq!(diags[0].severity, Severity::Warning);
    }

    const ESLINT_SAMPLE: &str = r#"[
      {"filePath":"src/a.js","messages":[
        {"ruleId":"no-unused-vars","severity":2,"message":"'x' is defined but never used.","line":4,"column":7,"endLine":4,"endColumn":8},
        {"ruleId":"eqeqeq","severity":1,"message":"Expected '===' and instead saw '=='.","line":9,"column":12}
      ],"errorCount":1,"warningCount":1,"fatalErrorCount":0},
      {"filePath":"src/b.js","messages":[
        {"ruleId":null,"severity":2,"message":"Parsing error: Unexpected token","line":1,"column":1,"fatal":true}
      ],"errorCount":1,"warningCount":0,"fatalErrorCount":1}
    ]"#;

    #[test]
    fn eslint_parses_files_and_messages() {
        let (diags, skipped) = parse_eslint_json(ESLINT_SAMPLE).unwrap();
        assert_eq!(diags.len(), 3);
        assert_eq!(skipped, 0);

        let e = &diags[0];
        assert_eq!(e.producer, ESLINT_PRODUCER);
        assert_eq!(e.severity, Severity::Error);
        assert_eq!(e.file, "src/a.js");
        assert_eq!((e.row, e.col), (3, 6));
        assert_eq!((e.end_row, e.end_col), (Some(3), Some(7)));
        assert_eq!(e.message, "[no-unused-vars] 'x' is defined but never used.");
        assert_eq!(e.rule_id.as_deref(), Some("no-unused-vars"));
        // A null ruleId leaves rule_id unset.
        assert_eq!(diags[2].rule_id, None);

        assert_eq!(diags[1].severity, Severity::Warning);
        assert_eq!(diags[2].file, "src/b.js");
        // severity-0/off and positionless messages are skipped.
        let (diags, skipped) = parse_eslint_json(
            r#"[{"filePath":"a.js","messages":[
              {"ruleId":"x","severity":0,"message":"off","line":1,"column":1},
              {"ruleId":"y","severity":1,"message":"no pos"}
            ]}]"#,
        )
        .unwrap();
        assert!(diags.is_empty());
        assert_eq!(skipped, 2);
    }

    #[test]
    fn ingest_spec_covers_all_tools() {
        for tool in ["rustc", "ruff", "eslint"] {
            let spec = ingest_spec(tool).unwrap();
            assert_eq!(spec.producer, tool);
        }
        assert!(ingest_spec("pylint").is_none());
        assert_eq!(supported_tools(), "rustc, ruff, eslint");
    }
}
