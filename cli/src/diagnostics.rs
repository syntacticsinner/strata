//! `strata diagnostics`: read `diagnostic` facts back out of a fact
//! store and emit the versioned `strata-diagnostics/1` payload
//! (`docs/architecture/payload-catalog.md`, roadmap 2G/G2).
//!
//! Diagnostics enter the store as facts (producers `dataflow.parse`,
//! `entities.parse`, analysis engines) via `dataflow --db`,
//! `entities --db`, and `analyze`; this command is the read side.

use std::collections::BTreeSet;

use rusqlite::Result as SqliteResult;
use serde_json::{json, Value};

use strata_core::diagnostics::Diagnostic;
use strata_core::fact_store::{FactQuery, FactStore};

/// Schema name for the diagnostics payload.
pub const DIAGNOSTICS_SCHEMA: &str = "strata-diagnostics/1";

/// What one `diagnostics` query produced.
#[derive(Debug, Default)]
pub struct DiagnosticsReport {
    /// Diagnostics successfully deserialized from fact payloads.
    pub diagnostics: Vec<Diagnostic>,
    /// Fact rows whose payload did not parse as `Diagnostic`.
    pub malformed: usize,
    /// Distinct files the returned diagnostics point at.
    pub files: usize,
    /// Total matching rows before deserialization.
    pub matched: usize,
    /// Next-page cursor from keyset pagination, when more rows exist.
    pub cursor: Option<i64>,
}

/// Query `diagnostic` facts matching `query` and assemble the
/// `strata-diagnostics/1` payload.
pub fn collect(store: &FactStore, query: &FactQuery) -> SqliteResult<DiagnosticsReport> {
    let (rows, cursor) = store.query_page(query)?;
    let mut report = DiagnosticsReport {
        matched: rows.len(),
        cursor,
        ..Default::default()
    };
    let mut files = BTreeSet::new();
    for row in &rows {
        match serde_json::from_str::<Diagnostic>(&row.data) {
            Ok(d) => {
                files.insert(d.file.clone());
                report.diagnostics.push(d);
            }
            Err(_) => report.malformed += 1,
        }
    }
    report.files = files.len();
    Ok(report)
}

/// The `strata-diagnostics/1` document for `report`.
pub fn payload(report: &DiagnosticsReport) -> Value {
    json!({
        "schema": DIAGNOSTICS_SCHEMA,
        "diagnostics": report.diagnostics,
        "coverage": {
            "matched_rows": report.matched,
            "malformed_rows": report.malformed,
            "files_with_diagnostics": report.files,
        },
    })
}

/// Human-readable rendering of one diagnostic for text output.
pub fn format_diagnostic(d: &Diagnostic) -> String {
    let severity = serde_json::to_value(d.severity)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default();
    let kind = serde_json::to_value(d.kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default();
    let mut pos = format!("{}:{}", d.row + 1, d.col);
    if let (Some(r), Some(c)) = (d.end_row, d.end_col) {
        pos.push_str(&format!("-{}:{}", r + 1, c));
    }
    format!(
        "{} {} {}:{}: {} ({})",
        severity, kind, d.file, pos, d.message, d.producer
    )
}
