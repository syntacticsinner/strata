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
//!
//! This module also owns the canonical `derived_from` link format
//! ([`fact_ref`]/[`positional_ref`]) and link resolution
//! ([`resolve_links`]) — see
//! `docs/decisions/finding-derivation-links.md`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::fact_store::{Certainty, Fact, FactStore};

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

/// Canonical prefix for stored-fact derivation links. Links have the
/// form `fact:{fact_type}:{key}` where `key` is an opaque,
/// `|`-joined identity built by [`fact_ref`]; links not starting with
/// the prefix (e.g. bare entity ids) are tolerated but do not resolve
/// through [`resolve_links`].
pub const FACT_REF_PREFIX: &str = "fact:";

/// Maximum premise links a producer should record per fact. Composed
/// analyses truncate at this bound and record the truncation in
/// `assumptions`.
pub const MAX_DERIVED_FROM: usize = 32;

fn enum_str<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|j| j.as_str().map(str::to_string))
        .unwrap_or_else(|| "?".to_string())
}

fn positional(function: &str, variable: &str, row: usize, col: usize) -> String {
    format!("{function}|{variable}|{row}|{col}")
}

fn block(function: &str, block: usize) -> String {
    format!("{function}|block:{block}")
}

/// Canonical [`Fact::provenance`]'s `derived_from` link for a stored
/// fact — the stable, position-aware identity [`resolve_links`] can
/// match back to store rows. Covers every fact family; keys are opaque
/// strings (documented per family in the module source) and may repeat
/// across configuration variants — resolution reports a match count,
/// not a single row.
pub fn fact_ref(fact: &Fact, fact_type: &str) -> String {
    let key = match fact {
        Fact::File { path, .. } => path.clone(),
        Fact::Symbol { id, .. } => id.clone(),
        Fact::SemanticEntity { entity_id, .. } => entity_id.clone(),
        Fact::Import {
            file_path,
            module,
            row,
            col,
            ..
        } => format!("{file_path}|{module}|{row}|{col}"),
        Fact::Reference {
            kind,
            text,
            file_path,
            row,
            col,
            ..
        } => format!("{file_path}|{kind}|{text}|{row}|{col}"),
        Fact::Comment {
            file_path,
            row,
            col,
            ..
        } => format!("{file_path}|{row}|{col}"),
        Fact::SymbolAttribute {
            entity_id,
            row,
            col,
            ..
        } => format!("{entity_id}|{row}|{col}"),
        Fact::SymbolVisibility {
            entity_id,
            row,
            col,
            ..
        } => format!("{entity_id}|{row}|{col}"),
        Fact::BuildTarget { name, makefile, .. } => format!("{name}|{makefile}"),
        Fact::CanonicalTarget {
            project, target, ..
        } => {
            format!("{project}|{}", target.id)
        }
        Fact::BuildEdge { project, edge, .. } => format!(
            "{project}|{}|{}|{}",
            enum_str(&edge.kind),
            edge.from,
            edge.to
        ),
        Fact::PackageDependency {
            project, package, ..
        } => format!(
            "{project}|{}|{}|{}",
            package.name,
            enum_str(&package.source),
            package.spec
        ),
        Fact::BuildUnit { project, unit, .. } => format!("{project}|{}", unit.id),
        Fact::BuildCommand {
            project, command, ..
        } => format!("{project}|{}", command.id),
        Fact::VariantSourceFact {
            project, source, ..
        } => format!(
            "{project}|{}|{}|{}",
            enum_str(&source.dimension),
            source.expression,
            source.origin
        ),
        Fact::GeneratedArtifact {
            output_path,
            generator,
            ..
        } => format!("{output_path}|{generator}"),
        Fact::ReachingDefinition {
            function,
            variable,
            use_row,
            use_col,
            ..
        } => positional(function, variable, *use_row, *use_col),
        Fact::Liveness {
            function, block: b, ..
        } => block(function, *b),
        Fact::UseDefChain {
            function,
            variable,
            def_row,
            def_col,
            ..
        } => positional(function, variable, *def_row, *def_col),
        Fact::AvailableVariables {
            function, block: b, ..
        } => block(function, *b),
        Fact::AvailableDefinitions {
            function, block: b, ..
        } => block(function, *b),
        Fact::DeadStore {
            function,
            variable,
            row,
            col,
            ..
        } => positional(function, variable, *row, *col),
        Fact::UnusedVariable {
            function,
            variable,
            row,
            col,
            ..
        } => positional(function, variable, *row, *col),
        Fact::UnreachableBlock {
            function, block: b, ..
        } => block(function, *b),
        Fact::DeadBranch {
            function,
            from,
            to,
            guard,
            ..
        } => format!(
            "{function}|{from}->{to}|{}",
            serde_json::to_string(guard).unwrap_or_else(|_| "?".into())
        ),
        Fact::ConstantPropagation {
            function,
            variable,
            use_row,
            use_col,
            ..
        } => positional(function, variable, *use_row, *use_col),
        Fact::IntervalBound {
            function,
            variable,
            use_row,
            use_col,
            ..
        } => positional(function, variable, *use_row, *use_col),
        Fact::TripCount {
            function,
            variable,
            row,
            col,
            ..
        } => positional(function, variable, *row, *col),
        Fact::ErrorPath {
            function, from, to, ..
        } => format!("{function}|{from}->{to}"),
        Fact::TaintedUse {
            function,
            variable,
            use_row,
            use_col,
            ..
        } => positional(function, variable, *use_row, *use_col),
        Fact::NullUse {
            function,
            variable,
            use_row,
            use_col,
            ..
        } => positional(function, variable, *use_row, *use_col),
        Fact::NoneUse {
            function,
            variable,
            use_row,
            use_col,
            ..
        } => positional(function, variable, *use_row, *use_col),
        Fact::ErrUse {
            function,
            variable,
            use_row,
            use_col,
            ..
        } => positional(function, variable, *use_row, *use_col),
        Fact::UninitializedUse {
            function,
            variable,
            use_row,
            use_col,
            definite,
            ..
        } => format!(
            "{}|{}",
            positional(function, variable, *use_row, *use_col),
            if *definite { "definite" } else { "possible" }
        ),
        Fact::AvailableExpressions {
            function, block: b, ..
        } => block(function, *b),
        Fact::FunctionSummary {
            function, summary, ..
        } => format!("{function}|{}", summary.entity.as_deref().unwrap_or("-")),
        Fact::FunctionEffects { function, .. } => function.clone(),
        Fact::CallEdge {
            caller,
            callee_text,
            callee,
            row,
            col,
            ..
        } => format!(
            "{caller}|{callee_text}|{}|{row}|{col}",
            callee.as_deref().unwrap_or("-")
        ),
        Fact::CallCandidate {
            caller,
            callee_text,
            candidate,
            row,
            col,
            ..
        } => format!("{caller}|{callee_text}|{candidate}|{row}|{col}"),
        Fact::LanguageVersion {
            name,
            version,
            kind,
            source_file,
            ..
        } => format!("{name}|{kind}|{version}|{source_file}"),
        Fact::DependencyVersion {
            name,
            version,
            ecosystem,
            source_file,
            ..
        } => format!("{ecosystem}|{name}|{version}|{source_file}"),
        Fact::LanguageCapability {
            language,
            feature,
            since,
            availability,
            source_file,
            ..
        } => format!("{language}|{feature}|{since}|{availability}|{source_file}"),
        Fact::ConceptClassification {
            concept,
            concept_version,
            entity_id,
            verdict,
            ..
        } => format!("{concept}|{concept_version}|{entity_id}|{verdict}"),
        Fact::ConceptOverride {
            concept,
            entity_id,
            verdict,
            ..
        } => format!("{concept}|{entity_id}|{verdict}"),
        Fact::Diagnostic { diagnostic, .. } => format!(
            "{}|{}|{}|{}|{}",
            diagnostic.file,
            enum_str(&diagnostic.kind),
            diagnostic.row,
            diagnostic.col,
            diagnostic.producer
        ),
        Fact::BuildProject { id, .. } => id.clone(),
    };
    format!("{FACT_REF_PREFIX}{fact_type}:{key}")
}

/// Canonical link for a position-keyed analysis fact
/// (`reaching_definition`, `constant_propagation`, `interval_bound`,
/// `tainted_use`, `null_use`, `dead_store`, `unused_variable`,
/// `use_def_chain`): `fact:{type}:{function}|{variable}|{row}|{col}`.
/// Composed analyses emit these to name premise derivations even when
/// the premise family's facts were not stored in the same run —
/// [`resolve_links`] matches them whenever matching rows exist.
pub fn positional_ref(
    fact_type: &str,
    function: &str,
    variable: &str,
    row: usize,
    col: usize,
) -> String {
    format!(
        "{FACT_REF_PREFIX}{fact_type}:{}",
        positional(function, variable, row, col)
    )
}

/// Canonical link for a block-keyed analysis fact
/// (`liveness`, `available_variables`, `available_definitions`,
/// `available_expressions`, `unreachable_block`, `dead_branch`):
/// `fact:{type}:{function}|block:{block}`.
pub fn block_ref(fact_type: &str, function: &str, block_index: usize) -> String {
    format!(
        "{FACT_REF_PREFIX}{fact_type}:{}",
        block(function, block_index)
    )
}

/// Resolution of one `derived_from` link against stored facts.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LinkResolution {
    /// The link string as recorded.
    pub link: String,
    /// Fact type parsed from a `fact:` link; `None` for links in any
    /// other form (bare entity ids, foreign schemes).
    pub fact_type: Option<String>,
    /// Number of stored facts of `fact_type` whose canonical
    /// [`fact_ref`] equals the link (0 when unresolved or the link is
    /// not a `fact:` ref).
    pub matches: usize,
}

/// Resolve `derived_from` links against the facts in `store`. Links
/// are matched by recomputing [`fact_ref`] over every fact of the
/// parsed type — O(facts of involved types) per call, intended for
/// CLI-scale explanation surfaces, not hot paths.
pub fn resolve_links(store: &FactStore, links: &[String]) -> Result<Vec<LinkResolution>, String> {
    // link -> parsed fact type (None = not a `fact:` ref)
    let mut parsed: Vec<(String, Option<String>)> = Vec::with_capacity(links.len());
    let mut types: BTreeSet<String> = BTreeSet::new();
    for link in links {
        let fact_type = link
            .strip_prefix(FACT_REF_PREFIX)
            .and_then(|rest| rest.split_once(':'))
            .map(|(t, _)| t.to_string());
        if let Some(t) = &fact_type {
            types.insert(t.clone());
        }
        parsed.push((link.clone(), fact_type));
    }
    // fact_type -> (canonical ref -> row count)
    let mut ref_counts: HashMap<String, HashMap<String, usize>> = HashMap::new();
    for t in &types {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for fact in store.query_by_type(t).map_err(|e| e.to_string())? {
            *counts.entry(fact_ref(&fact, t)).or_default() += 1;
        }
        ref_counts.insert(t.clone(), counts);
    }
    Ok(parsed
        .into_iter()
        .map(|(link, fact_type)| {
            let matches = fact_type
                .as_ref()
                .and_then(|t| ref_counts.get(t))
                .and_then(|counts| counts.get(&link))
                .copied()
                .unwrap_or(0);
            LinkResolution {
                link,
                fact_type,
                matches,
            }
        })
        .collect())
}

/// Per-family `derived_from` link resolution stats (X35 remainder).
///
/// `provenance_debt` counts how many facts *carry* links; `link_debt`
/// measures whether those links actually resolve to stored facts — a
/// family can be 100% populated yet every link dangling.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LinkDebt {
    /// Fact type owning the links.
    pub fact_type: String,
    /// Total `derived_from` entries across the family's facts.
    pub links: usize,
    /// Links matching at least one stored fact.
    pub resolved: usize,
    /// Links matching no stored fact (dangling).
    pub dangling: usize,
    /// Up to three dangling link examples.
    pub samples: Vec<String>,
}

/// Resolve every `derived_from` link in the store and group
/// resolved/dangling counts by owning fact family. Links without the
/// `fact:` prefix cannot resolve and count as dangling.
pub fn link_debt(store: &FactStore) -> Result<Vec<LinkDebt>, String> {
    let exported = store.export_facts().map_err(|e| e.to_string())?;
    let mut by_type: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut all: Vec<String> = Vec::new();
    for fact in &exported {
        for link in &fact.provenance.derived_from {
            by_type
                .entry(fact.fact_type.clone())
                .or_default()
                .push(link.clone());
            all.push(link.clone());
        }
    }
    all.sort();
    all.dedup();
    let resolutions = resolve_links(store, &all)?;
    let resolved_set: HashSet<&str> = resolutions
        .iter()
        .filter(|r| r.matches > 0)
        .map(|r| r.link.as_str())
        .collect();
    Ok(by_type
        .into_iter()
        .map(|(fact_type, links)| {
            let mut d = LinkDebt {
                fact_type,
                links: links.len(),
                resolved: 0,
                dangling: 0,
                samples: Vec::new(),
            };
            for link in links {
                if resolved_set.contains(link.as_str()) {
                    d.resolved += 1;
                } else {
                    d.dangling += 1;
                    if d.samples.len() < 3 {
                        d.samples.push(link);
                    }
                }
            }
            d
        })
        .collect())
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

    #[test]
    fn link_debt_counts_resolved_and_dangling_per_family() {
        let (dir, store) = temp_store("linkdebt");
        store
            .insert(&Fact::ReachingDefinition {
                analysis: "reaching-definitions".into(),
                function: "f".into(),
                variable: "x".into(),
                use_row: 3,
                use_col: 4,
                reaching: vec![],
                provenance: Provenance::default(),
            })
            .unwrap();
        store
            .insert(&Fact::DeadStore {
                analysis: "dead-stores".into(),
                function: "f".into(),
                variable: "x".into(),
                row: 1,
                col: 1,
                provenance: Provenance {
                    derived_from: vec![
                        "fact:reaching_definition:f|x|3|4".into(),
                        "fact:reaching_definition:f|x|9|9".into(),
                        "entity:gone".into(),
                    ],
                    ..Provenance::default()
                },
            })
            .unwrap();
        let debt = link_debt(&store).unwrap();
        assert_eq!(debt.len(), 1);
        let d = &debt[0];
        assert_eq!(d.fact_type, "dead_store");
        assert_eq!(d.links, 3);
        assert_eq!(d.resolved, 1);
        assert_eq!(d.dangling, 2);
        assert_eq!(d.samples.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
