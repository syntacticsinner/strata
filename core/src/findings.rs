//! Finding identity and baselines for analysis facts
//! (capability catalog X3 first slice —
//! `docs/planning/capability-extensions.md`).
//!
//! A *finding* is an actionable analysis result — the defect/hint fact
//! families produced by `strata dataflow` analyses. Evidence and
//! summary facts (`constant_propagation`, `interval_bound`,
//! `available_*`, `use_def_chain`, `reaching_definition`, `liveness`,
//! `expr_uses`, `function_summary`, `function_effects`, ...) are
//! deliberately excluded: they describe program state, not defects.
//!
//! A [`FindingKey`] is the stable identity of one finding *instance*:
//! fact type + function + subject (+ qualifier where it changes
//! meaning). Source positions are excluded — they shift with unrelated
//! edits and would defeat baselines. Baselines compare as multisets:
//! N identical keys mean N finding instances, so "new" is a count
//! increase, not merely key presence.
//!
//! Known limitations (first slice):
//! - Variant-agnostic: facts from different configuration variants
//!   with the same key collapse into one multiset.
//! - `unreachable_block`/`dead_branch` subjects carry CFG block
//!   indices, which can shift when unrelated code changes the graph —
//!   expect occasional false new/resolved pairs on those types.
//! - `tainted_use`/`null_use` `call_context` and `dead_branch` guard
//!   detail beyond the rendered subject are not part of identity.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::fact_store::Fact;

/// Fact types treated as findings. Keep in sync with the `Fact`
/// variants [`finding_key`] handles.
pub const FINDING_FACT_TYPES: &[&str] = &[
    "dead_store",
    "unused_variable",
    "unreachable_block",
    "dead_branch",
    "tainted_use",
    "null_use",
    "uninitialized_use",
];

/// Stable identity of one finding instance.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FindingKey {
    /// Fact type discriminator (e.g. `dead_store`).
    pub fact_type: String,
    /// Function (or deferred-context name) containing the finding.
    pub function: String,
    /// Finding subject: variable name for variable findings,
    /// `block:<n>` / `<from>-><to>` for CFG-structure findings.
    pub subject: String,
    /// Meaning-changing qualifier (e.g. `definite`/`possible` for
    /// `uninitialized_use`); empty when irrelevant.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub qualifier: String,
}

/// On-disk baseline format (`strata-findings-baseline/1`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FindingBaseline {
    /// Schema name, always `strata-findings-baseline/1`.
    pub schema: String,
    /// One entry per finding instance (multiset — duplicates count).
    pub findings: Vec<FindingKey>,
}

/// Result of comparing current findings against a baseline.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FindingDiff {
    /// Instances present now but not (fully) in the baseline —
    /// count increases per key. The CI-gate signal.
    pub new: Vec<FindingKey>,
    /// Instances in the baseline but no longer present — count
    /// decreases per key.
    pub resolved: Vec<FindingKey>,
    /// Instances whose counts match the baseline exactly.
    pub unchanged: usize,
}

/// Extract the finding identity of a fact, or `None` when the fact is
/// not a finding family member. `fact_type` is the stored
/// discriminator (the `Fact` enum does not carry it).
pub fn finding_key(fact: &Fact, fact_type: &str) -> Option<FindingKey> {
    let key = |function: &str, subject: String, qualifier: &str| FindingKey {
        fact_type: fact_type.to_string(),
        function: function.to_string(),
        subject,
        qualifier: qualifier.to_string(),
    };
    Some(match fact {
        Fact::DeadStore {
            function, variable, ..
        } => key(function, variable.clone(), ""),
        Fact::UnusedVariable {
            function, variable, ..
        } => key(function, variable.clone(), ""),
        Fact::UnreachableBlock {
            function, block, ..
        } => key(function, format!("block:{block}"), ""),
        Fact::DeadBranch {
            function,
            from,
            to,
            guard,
            ..
        } => {
            let guard_text = serde_json::to_string(guard).unwrap_or_else(|_| "?".into());
            key(function, format!("{from}->{to} {guard_text}"), "")
        }
        Fact::TaintedUse {
            function, variable, ..
        } => key(function, variable.clone(), ""),
        Fact::NullUse {
            function, variable, ..
        } => key(function, variable.clone(), ""),
        Fact::UninitializedUse {
            function,
            variable,
            definite,
            ..
        } => key(
            function,
            variable.clone(),
            if *definite { "definite" } else { "possible" },
        ),
        _ => return None,
    })
}

/// Collect the finding keys of every finding-type fact in `facts`.
/// `facts` pairs each fact with its stored type discriminator (as
/// returned per-type by `FactStore::query_by_type`).
pub fn collect_keys<'a>(facts: impl Iterator<Item = (&'a Fact, &'a str)>) -> Vec<FindingKey> {
    facts.filter_map(|(f, t)| finding_key(f, t)).collect()
}

/// Multiset difference between `current` and `baseline` findings.
pub fn diff_findings(current: &[FindingKey], baseline: &[FindingKey]) -> FindingDiff {
    let mut cur: BTreeMap<&FindingKey, usize> = BTreeMap::new();
    for k in current {
        *cur.entry(k).or_default() += 1;
    }
    let mut base: BTreeMap<&FindingKey, usize> = BTreeMap::new();
    for k in baseline {
        *base.entry(k).or_default() += 1;
    }
    let mut diff = FindingDiff {
        new: Vec::new(),
        resolved: Vec::new(),
        unchanged: 0,
    };
    for (k, n) in &cur {
        let b = base.get(k).copied().unwrap_or(0);
        if *n > b {
            for _ in 0..(*n - b) {
                diff.new.push((*k).clone());
            }
        } else {
            diff.unchanged += b.min(*n);
        }
    }
    for (k, n) in &base {
        let c = cur.get(k).copied().unwrap_or(0);
        if *n > c {
            for _ in 0..(*n - c) {
                diff.resolved.push((*k).clone());
            }
        }
    }
    diff.new.sort();
    diff.resolved.sort();
    diff
}

/// A finding key that does not hold under every observed variant
/// (capability X6 first slice — variant-differential findings).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ConditionalFinding {
    /// The finding identity.
    pub key: FindingKey,
    /// Canonical variant strings the finding was observed under.
    pub present_under: Vec<String>,
    /// Canonical variant strings (of those observed in the store) the
    /// finding was *not* observed under.
    pub absent_under: Vec<String>,
}

/// Variant-differential view over finding facts (X6 first slice).
///
/// Groups finding keys by the canonical variant string each fact was
/// stored under and reports which findings are configuration-dependent:
/// present under some variants but absent under others. Findings
/// present under every observed variant are configuration-insensitive.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct VariantDiff {
    /// Every canonical variant string observed on finding facts
    /// (`"{}"` for variant-agnostic rows), sorted.
    pub variants: Vec<String>,
    /// Finding keys (multiset-collapsed) present under every variant.
    pub shared: Vec<FindingKey>,
    /// Finding keys absent under at least one observed variant.
    pub conditional: Vec<ConditionalFinding>,
}

/// One root-cause cluster: `tainted_use` findings that share a source
/// definition (capability X29 first slice).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct RootCauseCluster {
    /// Function containing the source definition.
    pub function: String,
    /// CFG-local source definition id — unique per function only, so
    /// `function` + `def_id` is the cluster identity.
    pub def_id: usize,
    /// Variable the source definition binds.
    pub variable: String,
    /// Source definition position (0-based row/col).
    pub row: usize,
    pub col: usize,
    /// Member finding keys — the sinks this source may taint.
    pub members: Vec<FindingKey>,
}

/// Cluster `tainted_use` facts by shared source definition (X29 first
/// slice). `facts` pairs each fact with its stored type discriminator;
/// non-`tainted_use` and non-finding facts are ignored. A finding with
/// several sources appears in each corresponding cluster. Clusters are
/// sorted by `(function, def_id)`; members are sorted deduplicated
/// keys.
pub fn taint_source_clusters<'a>(
    facts: impl Iterator<Item = (&'a Fact, &'a str)>,
) -> Vec<RootCauseCluster> {
    // (function, def_id) -> cluster under construction
    let mut clusters: BTreeMap<(String, usize), RootCauseCluster> = BTreeMap::new();
    let mut members: BTreeMap<(String, usize), BTreeSet<FindingKey>> = BTreeMap::new();
    for (fact, fact_type) in facts {
        let Fact::TaintedUse {
            function, sources, ..
        } = fact
        else {
            continue;
        };
        let Some(key) = finding_key(fact, fact_type) else {
            continue;
        };
        for source in sources {
            let id = (function.clone(), source.def_id);
            clusters
                .entry(id.clone())
                .or_insert_with(|| RootCauseCluster {
                    function: function.clone(),
                    def_id: source.def_id,
                    variable: source.variable.clone(),
                    row: source.pos.row,
                    col: source.pos.col,
                    members: Vec::new(),
                });
            members.entry(id).or_default().insert(key.clone());
        }
    }
    let mut out: Vec<RootCauseCluster> = clusters
        .into_iter()
        .map(|(id, mut c)| {
            c.members = members
                .remove(&id)
                .map(|s| s.into_iter().collect())
                .unwrap_or_default();
            c
        })
        .collect();
    out.sort_by(|a, b| (&a.function, a.def_id).cmp(&(&b.function, b.def_id)));
    out
}

/// Compute the variant differential over `(finding key, canonical
/// variant)` pairs — one pair per finding fact instance; duplicates
/// collapse (presence, not count, drives the differential).
pub fn variant_diff<'a>(findings: impl IntoIterator<Item = (FindingKey, &'a str)>) -> VariantDiff {
    // key -> set of variants it was found under
    let mut by_key: BTreeMap<FindingKey, BTreeSet<String>> = BTreeMap::new();
    let mut all: BTreeSet<String> = BTreeSet::new();
    for (key, variant) in findings {
        by_key.entry(key).or_default().insert(variant.to_string());
        all.insert(variant.to_string());
    }
    let mut diff = VariantDiff {
        variants: all.iter().cloned().collect(),
        shared: Vec::new(),
        conditional: Vec::new(),
    };
    for (key, present) in by_key {
        if present.len() == all.len() {
            diff.shared.push(key);
        } else {
            diff.conditional.push(ConditionalFinding {
                absent_under: all.difference(&present).cloned().collect(),
                present_under: present.into_iter().collect(),
                key,
            });
        }
    }
    diff
}

impl FindingBaseline {
    /// Schema tag written into every baseline file.
    pub const SCHEMA: &'static str = "strata-findings-baseline/1";

    /// Build a baseline from current finding keys.
    pub fn record(findings: Vec<FindingKey>) -> Self {
        Self {
            schema: Self::SCHEMA.to_string(),
            findings,
        }
    }

    /// Parse a baseline file, rejecting unknown schemas.
    pub fn parse(text: &str) -> Result<Self, String> {
        let b: Self = serde_json::from_str(text).map_err(|e| format!("invalid baseline: {e}"))?;
        if b.schema != Self::SCHEMA {
            return Err(format!(
                "unsupported baseline schema {:?} (expected {:?})",
                b.schema,
                Self::SCHEMA
            ));
        }
        Ok(b)
    }

    /// Serialize for writing.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    /// Compare current findings against this baseline.
    pub fn diff(&self, current: &[FindingKey]) -> FindingDiff {
        diff_findings(current, &self.findings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fact_store::Provenance;
    use crate::variant::Variant;

    fn prov() -> Provenance {
        Provenance::default()
    }

    fn key(t: &str, f: &str, s: &str) -> FindingKey {
        FindingKey {
            fact_type: t.into(),
            function: f.into(),
            subject: s.into(),
            qualifier: String::new(),
        }
    }

    #[test]
    fn dead_store_key_uses_variable() {
        let f = Fact::DeadStore {
            analysis: "dead-stores".into(),
            function: "f".into(),
            variable: "x".into(),
            row: 1,
            col: 2,
            provenance: prov(),
        };
        assert_eq!(
            finding_key(&f, "dead_store"),
            Some(key("dead_store", "f", "x"))
        );
    }

    #[test]
    fn uninitialized_key_carries_certainty() {
        let f = Fact::UninitializedUse {
            analysis: "uninitialized-uses".into(),
            function: "f".into(),
            variable: "x".into(),
            use_row: 3,
            use_col: 4,
            definite: true,
            provenance: prov(),
        };
        let k = finding_key(&f, "uninitialized_use").unwrap();
        assert_eq!(k.qualifier, "definite");
        assert_eq!(k.subject, "x");
    }

    #[test]
    fn non_finding_fact_has_no_key() {
        let f = Fact::File {
            path: "a.rs".into(),
            language: "rust".into(),
            provenance: prov(),
        };
        assert_eq!(finding_key(&f, "file"), None);
    }

    #[test]
    fn diff_reports_new_resolved_unchanged() {
        let base = vec![
            key("dead_store", "f", "x"),
            key("dead_store", "f", "x"),
            key("unused_variable", "g", "y"),
        ];
        let cur = vec![
            key("dead_store", "f", "x"),
            key("dead_store", "f", "z"),
            key("null_use", "h", "n"),
        ];
        let d = diff_findings(&cur, &base);
        // cur has 1x dead_store:x (baseline 2 -> 1 resolved),
        // 1x dead_store:z (new), 1x null_use:h:n (new);
        // baseline unused_variable:g:y fully resolves;
        // unchanged: dead_store:x count min(1,2)=1.
        assert_eq!(d.new.len(), 2);
        assert!(d.new.contains(&key("dead_store", "f", "z")));
        assert!(d.new.contains(&key("null_use", "h", "n")));
        assert_eq!(
            d.resolved,
            vec![
                key("dead_store", "f", "x"),
                key("unused_variable", "g", "y"),
            ]
        );
        assert_eq!(d.unchanged, 1);
    }

    #[test]
    fn variant_diff_separates_shared_and_conditional() {
        let agnostic = Variant::agnostic().to_canonical_string();
        let cfg = Variant::platform("linux")
            .with_feature("x")
            .to_canonical_string();
        let findings = vec![
            // present under both variants -> shared
            (key("dead_store", "f", "a"), agnostic.as_str()),
            (key("dead_store", "f", "a"), cfg.as_str()),
            // only under the cfg variant -> conditional
            (key("null_use", "g", "n"), cfg.as_str()),
        ];
        let d = variant_diff(findings);
        // BTreeSet order: `{"features"...` sorts before `"{}"`.
        assert_eq!(d.variants, vec![cfg.clone(), agnostic.clone()]);
        assert_eq!(d.shared, vec![key("dead_store", "f", "a")]);
        assert_eq!(d.conditional.len(), 1);
        let c = &d.conditional[0];
        assert_eq!(c.key, key("null_use", "g", "n"));
        assert_eq!(c.present_under, vec![cfg.clone()]);
        assert_eq!(c.absent_under, vec![agnostic]);
    }

    #[test]
    fn variant_diff_single_variant_is_all_shared() {
        let agnostic = Variant::agnostic().to_canonical_string();
        let d = variant_diff(vec![(key("dead_store", "f", "x"), agnostic.as_str())]);
        assert_eq!(d.shared.len(), 1);
        assert!(d.conditional.is_empty());
    }

    #[test]
    fn baseline_roundtrip_and_schema_check() {
        let b = FindingBaseline::record(vec![key("dead_store", "f", "x")]);
        let text = b.to_json().unwrap();
        let parsed = FindingBaseline::parse(&text).unwrap();
        assert_eq!(parsed, b);
        assert!(FindingBaseline::parse("{\"schema\":\"other/9\",\"findings\":[]}").is_err());
        assert!(FindingBaseline::parse("not json").is_err());
    }
}
