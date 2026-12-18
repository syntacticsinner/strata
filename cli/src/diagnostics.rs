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
use strata_core::suppress::{partition_suppressed, MatchFields};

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
    /// Diagnostics partitioned out by `[[suppress]]` rules
    /// (`apply_suppressions`, X28 remainder).
    pub suppressed: usize,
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

/// The diagnostic kind as the stored `diag_kind` column renders it.
pub(crate) fn kind_name(d: &Diagnostic) -> String {
    serde_json::to_value(d.kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Partition `[[suppress]]`-matched diagnostics out of `report`
/// (X28 remainder — `finding = "diagnostic"` rules now have a
/// consumer). Suppression is a view-layer filter: facts stay in the
/// store, `strata explain`/`export` still see everything, and the
/// suppressed count stays visible in output. `entity` substrings
/// match `"<producer> <file>"`; `path` globs match the diagnostic's
/// file relativized to the config root; `rule_id` exact-matches
/// `Diagnostic.rule_id`.
pub fn apply_suppressions(report: &mut DiagnosticsReport, db_path: &str) {
    let (rules, root) = crate::findings::suppressions_for(db_path);
    if rules.is_empty() {
        return;
    }
    let today = strata_core::suppress::today();
    let (active, suppressed) =
        partition_suppressed(&report.diagnostics, &rules, today, |d| MatchFields {
            rule: "diagnostic".to_string(),
            diag_kind: Some(kind_name(d)),
            rule_id: d.rule_id.clone(),
            entity_text: format!("{} {}", d.producer, d.file),
            path: Some(crate::findings::match_path(&d.file, &root)),
        });
    report.suppressed = suppressed.len();
    if !suppressed.is_empty() {
        report.diagnostics = active.into_iter().cloned().collect();
        report.files = report
            .diagnostics
            .iter()
            .map(|d| d.file.clone())
            .collect::<BTreeSet<_>>()
            .len();
    }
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
            "suppressed": report.suppressed,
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
