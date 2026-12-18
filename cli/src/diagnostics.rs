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
    /// Total matching rows examined (`collect`: the returned page;
    /// `collect_filtered`: every row consumed up to the cursor,
    /// including the row that filled the active limit).
    pub matched: usize,
    /// Diagnostics partitioned out by `[[suppress]]` rules
    /// (`apply_suppressions`, or during pagination in
    /// `collect_filtered` — AUDIT-CLI-007).
    pub suppressed: usize,
    /// Next-page cursor from keyset pagination, when more rows exist.
    /// `collect_filtered` resumes at the last *consumed* row id so
    /// suppressed rows are never skipped or double-counted.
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

/// [`collect`] with `[[suppress]]` partitioning applied *during*
/// pagination (AUDIT-CLI-007): pages are fetched until `query.limit`
/// **active** (non-suppressed) diagnostics are collected or the store
/// is exhausted, so suppressed rows do not consume `--limit` slots.
/// `suppressed` counts every suppressed row consumed up to the
/// returned cursor — each row is counted exactly once across pages
/// because the keyset cursor resumes at the last consumed row id.
/// With no suppress rules configured this is exactly [`collect`].
pub fn collect_filtered(
    store: &FactStore,
    query: &FactQuery,
    db_path: &str,
) -> SqliteResult<DiagnosticsReport> {
    let (rules, root) = crate::findings::suppressions_for(db_path);
    if rules.is_empty() {
        return collect(store, query);
    }
    let want = query.limit.unwrap_or(usize::MAX);
    let mut report = DiagnosticsReport::default();
    if want == 0 {
        return Ok(report);
    }
    let today = strata_core::suppress::today();
    let mut files = BTreeSet::new();
    let mut after = query.after_id;
    loop {
        let mut page_query = query.clone();
        page_query.after_id = after;
        let (rows, next) = store.query_page_rows(&page_query)?;
        if rows.is_empty() {
            break;
        }
        // Id of the last row consumed on this page; the keyset cursor
        // resumes strictly after it, so suppressed/malformed rows
        // counted here are never recounted.
        let mut consumed: Option<i64> = None;
        let mut hit_limit = false;
        for (row, id) in rows {
            report.matched += 1;
            let d = match serde_json::from_str::<Diagnostic>(&row.data) {
                Ok(d) => d,
                Err(_) => {
                    report.malformed += 1;
                    consumed = Some(id);
                    continue;
                }
            };
            let fields = MatchFields {
                rule: "diagnostic".to_string(),
                diag_kind: Some(kind_name(&d)),
                rule_id: d.rule_id.clone(),
                entity_text: format!("{} {}", d.producer, d.file),
                path: Some(crate::findings::match_path(&d.file, &root)),
            };
            if rules.iter().any(|s| s.matches(&fields, today)) {
                report.suppressed += 1;
                consumed = Some(id);
                continue;
            }
            if report.diagnostics.len() >= want {
                // Row `id` and everything after it stays unconsumed;
                // the cursor resumes at `consumed`.
                hit_limit = true;
                break;
            }
            files.insert(d.file.clone());
            report.diagnostics.push(d);
            consumed = Some(id);
        }
        if hit_limit {
            report.cursor = consumed;
            break;
        }
        // Whole page consumed. A full result page means more rows may
        // exist; a short page means EOF.
        if report.diagnostics.len() >= want {
            report.cursor = next;
            break;
        }
        match next {
            Some(c) => after = Some(c),
            None => break,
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
