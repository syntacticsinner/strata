//! Inter-analyzer agreement measurement (capability catalog X39 —
//! `docs/planning/capability-extensions.md`).
//!
//! Compares `diagnostic` facts produced by Strata's own engines
//! against diagnostics ingested from external tools (`rustc`,
//! `ruff`, `eslint` — see `core::ingest`). Two agreement signals are
//! reported:
//!
//! - **Positional** — an external diagnostic agrees with a Strata
//!   diagnostic when both name the same file and row.
//! - **Semantic** — [`RULE_FAMILIES`] maps Strata `{area}.{rule}`
//!   rule ids onto external native ids (`E999`, `dead_code`,
//!   `no-unreachable`, ...) that flag the same defect class; a
//!   diagnostic pair agrees semantically when both name the same
//!   file and their rule ids land in the same family, regardless of
//!   row. Semantic agreement catches the same defect reported at
//!   different positions or under different names.

use std::collections::{BTreeMap, BTreeSet};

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
    /// Rule-id histogram over the Strata side.
    pub strata_rule_ids: std::collections::BTreeMap<String, usize>,
    /// Rule-id histogram over the external side — which external
    /// rules fired, independent of positional agreement.
    pub external_rule_ids: std::collections::BTreeMap<String, usize>,
    /// Per-family semantic agreement (rule-id mapping, same file,
    /// position-agnostic). Families with no diagnostics on either
    /// side are omitted.
    pub semantic: Vec<SemanticFamily>,
}

/// A semantic rule family: Strata `{area}.{rule}` ids and external
/// native rule ids that flag the same defect class. The mapping is
/// deliberately conservative — only defect classes both sides can
/// actually emit belong here.
#[derive(Debug, Clone, Copy)]
pub struct RuleFamily {
    /// Family label used in reports.
    pub name: &'static str,
    /// Strata-side rule ids (`Diagnostic.rule_id`).
    pub strata: &'static [&'static str],
    /// External-side rule ids (ingested `rustc`/`ruff`/`eslint`
    /// native ids).
    pub external: &'static [&'static str],
}

/// Known Strata ↔ external rule-id families. Strata parse-error ids
/// are per-language (`{lang}.parse-error`/`{lang}.missing-token`,
/// producers `rust`/`python`/`go`/`c`/`cpp`/`javascript`/
/// `typescript`/`java`); ruff reports syntax errors as `E999`.
/// `deadcode.unreachable-function` corresponds to rustc's `dead_code`
/// lint and eslint's `no-unreachable` — all flag unreachable/dead
/// code, at different granularities.
pub const RULE_FAMILIES: &[RuleFamily] = &[
    RuleFamily {
        name: "dead-code",
        strata: &["deadcode.unreachable-function"],
        external: &["dead_code", "no-unreachable"],
    },
    RuleFamily {
        name: "parse-error",
        strata: &[
            "rust.parse-error",
            "rust.missing-token",
            "python.parse-error",
            "python.missing-token",
            "go.parse-error",
            "go.missing-token",
            "c.parse-error",
            "c.missing-token",
            "cpp.parse-error",
            "cpp.missing-token",
            "javascript.parse-error",
            "javascript.missing-token",
            "typescript.parse-error",
            "typescript.missing-token",
            "java.parse-error",
            "java.missing-token",
        ],
        external: &["E999"],
    },
];

/// Semantic agreement for one rule family.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SemanticFamily {
    /// Family label (see [`RULE_FAMILIES`]).
    pub family: String,
    /// Distinct Strata rule ids observed in this family.
    pub strata_rules: BTreeSet<String>,
    /// Distinct external rule ids observed in this family.
    pub external_rules: BTreeSet<String>,
    /// Strata diagnostics whose rule id maps to this family.
    pub strata_count: usize,
    /// External diagnostics whose rule id maps to this family.
    pub external_count: usize,
    /// Files where both sides reported this family.
    pub files_agreeing: usize,
    /// Strata diagnostics in files where the external side also
    /// reported this family.
    pub strata_matched: usize,
    /// External diagnostics in files where the Strata side also
    /// reported this family.
    pub external_matched: usize,
}

/// Rule ids (either vocabulary) belonging to `family`.
fn family_rules(family: &RuleFamily) -> BTreeSet<&'static str> {
    family
        .strata
        .iter()
        .chain(family.external.iter())
        .copied()
        .collect()
}

/// Compute semantic (rule-family) agreement: group each side's
/// diagnostics by family and file, then count diagnostics on files
/// where both sides appear.
fn semantic_agreement(diags: &[DiagRef], external: &BTreeSet<String>) -> Vec<SemanticFamily> {
    let mut out = Vec::new();
    for family in RULE_FAMILIES {
        let rules = family_rules(family);
        let mut s_files: BTreeMap<&str, usize> = BTreeMap::new();
        let mut e_files: BTreeMap<&str, usize> = BTreeMap::new();
        let (mut s_count, mut e_count) = (0usize, 0usize);
        let (mut s_rules, mut e_rules) = (BTreeSet::new(), BTreeSet::new());
        for d in diags {
            let Some(r) = d.rule_id.as_deref() else {
                continue;
            };
            if !rules.contains(r) {
                continue;
            }
            if external.contains(&d.producer) {
                e_count += 1;
                *e_files.entry(d.file.as_str()).or_default() += 1;
                e_rules.insert(r.to_string());
            } else {
                s_count += 1;
                *s_files.entry(d.file.as_str()).or_default() += 1;
                s_rules.insert(r.to_string());
            }
        }
        if s_count + e_count == 0 {
            continue;
        }
        let agreeing: BTreeSet<&str> = s_files
            .keys()
            .filter(|f| e_files.contains_key(*f))
            .copied()
            .collect();
        out.push(SemanticFamily {
            family: family.name.to_string(),
            strata_rules: s_rules,
            external_rules: e_rules,
            strata_count: s_count,
            external_count: e_count,
            files_agreeing: agreeing.len(),
            strata_matched: s_files
                .iter()
                .filter(|(f, _)| agreeing.contains(*f))
                .map(|(_, n)| n)
                .sum(),
            external_matched: e_files
                .iter()
                .filter(|(f, _)| agreeing.contains(*f))
                .map(|(_, n)| n)
                .sum(),
        });
    }
    out
}

/// Compute positional agreement between Strata-produced and
/// externally-ingested diagnostics. `external` names the producer
/// tags treated as external tools (typically
/// `ingest::RUSTC_PRODUCER`/`RUFF_PRODUCER`/`ESLINT_PRODUCER`).
///
/// Matching is many-to-many on `(file, row)`: one Strata diagnostic
/// can agree with several external ones at the same position and
/// vice versa. [`Agreement::semantic`] additionally reports
/// rule-family agreement per file (position-agnostic).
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
    report.semantic = semantic_agreement(diags, external);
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

    #[test]
    fn semantic_family_matches_same_file_any_row() {
        // Strata dead-code finding on row 3, rustc dead_code on row
        // 9 — different rows, same file, same family: semantic match.
        let diags = vec![
            drule("deadcode", "a.rs", 3, "deadcode.unreachable-function"),
            drule("rustc", "a.rs", 9, "dead_code"),
            // Different file: no semantic agreement.
            drule("deadcode", "b.rs", 1, "deadcode.unreachable-function"),
        ];
        let r = agreement(&diags, &external_set());
        assert_eq!(r.semantic.len(), 1);
        let s = &r.semantic[0];
        assert_eq!(s.family, "dead-code");
        assert_eq!(s.strata_count, 2);
        assert_eq!(s.external_count, 1);
        assert_eq!(s.files_agreeing, 1);
        assert_eq!(s.strata_matched, 1);
        assert_eq!(s.external_matched, 1);
    }

    #[test]
    fn semantic_family_ignores_unmapped_rule_ids() {
        let diags = vec![
            drule("oracles", "a.rs", 1, "oracles.spec-sanity"),
            drule("ruff", "a.rs", 1, "F401"),
        ];
        let r = agreement(&diags, &external_set());
        assert!(r.semantic.is_empty());
    }

    #[test]
    fn semantic_parse_error_family_covers_all_languages() {
        let diags = vec![
            drule("entities.parse", "a.py", 2, "python.parse-error"),
            drule("ruff", "a.py", 7, "E999"),
        ];
        let r = agreement(&diags, &external_set());
        assert_eq!(r.semantic.len(), 1);
        assert_eq!(r.semantic[0].family, "parse-error");
        assert_eq!(r.semantic[0].strata_matched, 1);
        assert_eq!(r.semantic[0].external_matched, 1);
    }
}
