//! Finding explanation debt (capability catalog X35 —
//! `docs/planning/capability-extensions.md`).
//!
//! "Explanation debt" measures how much provenance/evidence envelope
//! each fact family actually populates: a finding whose fact carries
//! no `derived_from` links, no `source_kind`, and default certainty
//! cannot be explained or audited after the fact. This module counts
//! populated provenance fields per fact family so sparse families are
//! visible.
//!
//! First slice: a read-only report over `FactStore::export_facts`
//! (covers every stored family, including types this build cannot
//! deserialize). No schema changes; consumers decide which fields
//! matter per family.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::fact_store::{Certainty, FactStore};

/// Provenance-field population counts for one fact family.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FamilyDebt {
    /// Fact type discriminator (e.g. `dead_store`).
    pub fact_type: String,
    /// Total facts of this family in the store.
    pub facts: usize,
    /// Facts with `source_kind` set.
    pub source_kind: usize,
    /// Facts with `revision` set.
    pub revision: usize,
    /// Facts with `producer_version` set.
    pub producer_version: usize,
    /// Facts with at least one `derived_from` link.
    pub derived_from: usize,
    /// Facts with `configuration` set.
    pub configuration: usize,
    /// Facts with at least one assumption.
    pub assumptions: usize,
    /// Facts whose certainty is not `Unknown`.
    pub assessed_certainty: usize,
}

impl FamilyDebt {
    /// Fraction of facts populating `field` (0.0–1.0); `0.0` when the
    /// family is empty (defensive — empty families are not emitted).
    pub fn coverage(&self, field: &str) -> f64 {
        let n = match field {
            "source_kind" => self.source_kind,
            "revision" => self.revision,
            "producer_version" => self.producer_version,
            "derived_from" => self.derived_from,
            "configuration" => self.configuration,
            "assumptions" => self.assumptions,
            "assessed_certainty" => self.assessed_certainty,
            _ => return 0.0,
        };
        if self.facts == 0 {
            0.0
        } else {
            n as f64 / self.facts as f64
        }
    }
}

/// Provenance fields tracked by [`provenance_debt`], in report order.
pub const DEBT_FIELDS: &[&str] = &[
    "source_kind",
    "revision",
    "producer_version",
    "derived_from",
    "configuration",
    "assumptions",
    "assessed_certainty",
];

/// Compute per-family provenance population over every stored fact.
pub fn provenance_debt(store: &FactStore) -> Result<Vec<FamilyDebt>, String> {
    let exported = store.export_facts().map_err(|e| e.to_string())?;
    let mut by_type: BTreeMap<String, FamilyDebt> = BTreeMap::new();
    for fact in exported {
        let p = &fact.provenance;
        let d = by_type
            .entry(fact.fact_type.clone())
            .or_insert_with(|| FamilyDebt {
                fact_type: fact.fact_type.clone(),
                facts: 0,
                source_kind: 0,
                revision: 0,
                producer_version: 0,
                derived_from: 0,
                configuration: 0,
                assumptions: 0,
                assessed_certainty: 0,
            });
        d.facts += 1;
        d.source_kind += usize::from(p.source_kind.is_some());
        d.revision += usize::from(p.revision.is_some());
        d.producer_version += usize::from(p.producer_version.is_some());
        d.derived_from += usize::from(!p.derived_from.is_empty());
        d.configuration += usize::from(p.configuration.is_some());
        d.assumptions += usize::from(!p.assumptions.is_empty());
        d.assessed_certainty += usize::from(p.certainty != Certainty::Unknown);
    }
    Ok(by_type.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fact_store::{Fact, Provenance};
    use std::path::PathBuf;

    fn temp_store(tag: &str) -> (PathBuf, FactStore) {
        let dir = std::env::temp_dir().join(format!("strata-explain-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        (dir, store)
    }

    #[test]
    fn debt_counts_populated_provenance_fields() {
        let (dir, store) = temp_store("debt");
        store
            .insert(&Fact::File {
                path: "a.rs".into(),
                language: "rust".into(),
                provenance: Provenance {
                    source: "a.rs".into(),
                    producer: "test".into(),
                    certainty: Certainty::Certain,
                    source_kind: Some(crate::fact_store::SourceKind::RepositoryFile),
                    ..Provenance::default()
                },
            })
            .unwrap();
        store
            .insert(&Fact::File {
                path: "b.rs".into(),
                language: "rust".into(),
                provenance: Provenance::default(),
            })
            .unwrap();
        let debt = provenance_debt(&store).unwrap();
        assert_eq!(debt.len(), 1);
        let d = &debt[0];
        assert_eq!(d.fact_type, "file");
        assert_eq!(d.facts, 2);
        assert_eq!(d.source_kind, 1);
        assert_eq!(d.assessed_certainty, 1);
        assert_eq!(d.coverage("source_kind"), 0.5);
        assert_eq!(d.coverage("derived_from"), 0.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
