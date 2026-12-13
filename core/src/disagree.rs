//! Inter-analyzer agreement measurement (capability catalog X39 —
//! `docs/planning/capability-extensions.md`).
//!
//! Compares `diagnostic` facts produced by Strata's own engines
//! against diagnostics ingested from external tools (`rustc`,
//! `ruff`, `eslint` — see `core::ingest`). Agreement is *positional*:
//! an external diagnostic agrees with a Strata diagnostic when both
//! name the same file and row. Semantic agreement (same underlying
//! defect described differently) is future work — the report lists
//! both sides so mismatched kinds/messages stay visible.

use std::collections::BTreeSet;

use serde::Serialize;

/// One diagnostic reduced to the fields agreement needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiagRef {
    /// Fact-level producer (`provenance.producer`): a Strata engine
    /// id or an ingest tool name.
    pub producer: String,
    /// File path as recorded on the diagnostic.
    pub file: String,
    /// 0-based row.
    pub row: usize,
    /// 0-based column.
    pub col: usize,
    /// Diagnostic kind label.
    pub kind: String,
    /// Severity label.
    pub severity: String,
    /// Stable rule id when the diagnostic carries one (ingested
    /// `rustc`/`ruff`/`eslint` diagnostics populate it; Strata-side
    /// producers mostly do not yet).
    pub rule_id: Option<String>,
    /// Human-readable message.
    pub message: String,
}

/// Per-side totals plus the unmatched diagnostics.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Agreement {
    /// Strata-side diagnostics (producers not in the external set).
    pub strata_total: usize,
    /// Strata diagnostics with at least one external diagnostic on
    /// the same file+row.
    pub strata_matched: usize,
    /// External-tool diagnostics.
    pub external_total: usize,
    /// External diagnostics with at least one Strata diagnostic on
    /// the same file+row.
    pub external_matched: usize,
    /// Strata diagnostics no external diagnostic coincides with.
    pub strata_only: Vec<DiagRef>,
    /// External diagnostics no Strata diagnostic coincides with.
    pub external_only: Vec<DiagRef>,
    /// Rule-id histogram over the Strata side (empty until Strata
    /// producers populate `rule_id`).
    pub strata_rule_ids: std::collections::BTreeMap<String, usize>,
    /// Rule-id histogram over the external side — which external
    /// rules fired, independent of positional agreement.
    pub external_rule_ids: std::collections::BTreeMap<String, usize>,
}

/// Compute positional agreement between Strata-produced and
/// externally-ingested diagnostics. `external` names the producer
/// tags treated as external tools (typically
/// `ingest::RUSTC_PRODUCER`/`RUFF_PRODUCER`/`ESLINT_PRODUCER`).
///
/// Matching is many-to-many on `(file, row)`: one Strata diagnostic
/// can agree with several external ones at the same position and
/// vice versa.
pub fn agreement(diags: &[DiagRef], external: &BTreeSet<String>) -> Agreement {
    let mut strata: Vec<&DiagRef> = Vec::new();
    let mut ext: Vec<&DiagRef> = Vec::new();
    for d in diags {
        if external.contains(&d.producer) {
            ext.push(d);
        } else {
            strata.push(d);
        }
    }

    // (file, row) -> has-match lookups via sorted key sets.
    let strata_keys: BTreeSet<(&str, usize)> =
        strata.iter().map(|d| (d.file.as_str(), d.row)).collect();
    let ext_keys: BTreeSet<(&str, usize)> = ext.iter().map(|d| (d.file.as_str(), d.row)).collect();

    let mut report = Agreement {
        strata_total: strata.len(),
        external_total: ext.len(),
        ..Default::default()
    };
    for d in &strata {
        if ext_keys.contains(&(d.file.as_str(), d.row)) {
            report.strata_matched += 1;
        } else {
            report.strata_only.push((*d).clone());
        }
    }
    for d in &ext {
        if strata_keys.contains(&(d.file.as_str(), d.row)) {
            report.external_matched += 1;
        } else {
            report.external_only.push((*d).clone());
        }
    }
    for d in &strata {
        if let Some(r) = &d.rule_id {
            *report.strata_rule_ids.entry(r.clone()).or_default() += 1;
        }
    }
    for d in &ext {
        if let Some(r) = &d.rule_id {
            *report.external_rule_ids.entry(r.clone()).or_default() += 1;
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(producer: &str, file: &str, row: usize, msg: &str) -> DiagRef {
        DiagRef {
            producer: producer.into(),
            file: file.into(),
            row,
            col: 0,
            kind: "analysis_finding".into(),
            severity: "warning".into(),
            rule_id: None,
            message: msg.into(),
        }
    }

    fn drule(producer: &str, file: &str, row: usize, rule: &str) -> DiagRef {
        DiagRef {
            rule_id: Some(rule.into()),
            ..d(producer, file, row, "msg")
        }
    }

    fn external_set() -> BTreeSet<String> {
        ["rustc", "ruff", "eslint"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    #[test]
    fn positional_match_counts_both_sides() {
        let diags = vec![
            d("dataflow.parse", "a.rs", 3, "strata parse issue"),
            d("deadcode", "a.rs", 7, "strata dead fn"),
            d("rustc", "a.rs", 3, "rustc error"),
            d("eslint", "b.js", 9, "eslint warning"),
        ];
        let r = agreement(&diags, &external_set());
        assert_eq!(r.strata_total, 2);
        assert_eq!(r.strata_matched, 1);
        assert_eq!(r.external_total, 2);
        assert_eq!(r.external_matched, 1);
        assert_eq!(r.strata_only.len(), 1);
        assert_eq!(r.strata_only[0].producer, "deadcode");
        assert_eq!(r.external_only.len(), 1);
        assert_eq!(r.external_only[0].producer, "eslint");
    }

    #[test]
    fn same_file_different_row_does_not_match() {
        let diags = vec![d("oracles", "a.rs", 3, "s"), d("ruff", "a.rs", 4, "e")];
        let r = agreement(&diags, &external_set());
        assert_eq!(r.strata_matched, 0);
        assert_eq!(r.external_matched, 0);
    }

    #[test]
    fn unknown_producer_is_strata_side() {
        let diags = vec![d("custom-tool", "a.rs", 1, "x")];
        let r = agreement(&diags, &external_set());
        assert_eq!(r.strata_total, 1);
        assert_eq!(r.external_total, 0);
    }

    #[test]
    fn rule_id_histograms_count_per_side() {
        let diags = vec![
            drule("dataflow.dead-store", "a.rs", 1, "dataflow.dead-store"),
            drule("ruff", "a.py", 2, "F401"),
            drule("ruff", "a.py", 5, "F401"),
            drule("eslint", "b.js", 1, "no-unused-vars"),
            d("oracles", "a.rs", 9, "no rule id"),
        ];
        let r = agreement(&diags, &external_set());
        assert_eq!(r.strata_rule_ids.get("dataflow.dead-store"), Some(&1));
        assert_eq!(r.strata_rule_ids.len(), 1);
        assert_eq!(r.external_rule_ids.get("F401"), Some(&2));
        assert_eq!(r.external_rule_ids.get("no-unused-vars"), Some(&1));
        assert_eq!(r.external_rule_ids.len(), 2);
    }
}
