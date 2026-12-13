//! Concept definitions: executable rules and explainable classification.
//!
//! First increment of roadmap item 1.8 (workflow-level concept definition).
//! A [`ConceptDefinition`] declares which entity kinds it applies to, the
//! evidence that is required, optional supporting evidence, counterevidence,
//! and how much support is needed for a confident [`Verdict`]. Evaluation is
//! deterministic and every classification carries the evidence that produced
//! it, per `docs/architecture/concepts.md` and the evidence-first decision.
//!
//! This module is deliberately language-agnostic: callers build
//! [`EntityProfile`]s from whatever frontends and build models they have.
//! The CLI (`strata concepts`) currently populates profiles from scanned
//! files, the Rust/Python frontends, and the Makefile build model.

use std::collections::BTreeMap;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::fact_store::{Certainty, Provenance};
use crate::variant::Variant;

/// Producer name recorded in the provenance of `concept_classification`
/// facts. [`FactStore::delete_for_source`](crate::fact_store::FactStore::delete_for_source)
/// uses it (with the repository scope stored in `Provenance::source`) for
/// replace-on-rerun invalidation.
pub const PRODUCER: &str = "concept-engine";

/// Kind of entity a concept can apply to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    #[default]
    File,
    Function,
    Module,
    Class,
    /// Catch-all for kinds without a dedicated variant.
    Other(String),
}

impl EntityKind {
    pub fn as_str(&self) -> &str {
        match self {
            EntityKind::File => "file",
            EntityKind::Function => "function",
            EntityKind::Module => "module",
            EntityKind::Class => "class",
            EntityKind::Other(s) => s.as_str(),
        }
    }
}

/// Stable identity of a classified entity.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityRef {
    pub kind: EntityKind,
    /// Unique within a run, e.g. `file:app/src/lib.rs` or
    /// `function:app/src/lib.rs::transform_record`.
    pub id: String,
    /// Display name (file path or symbol name).
    pub name: String,
}

/// A source range within a file (zero-based rows/columns).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRange {
    pub start_row: usize,
    pub start_col: usize,
    pub end_row: usize,
    pub end_col: usize,
}

/// Where an entity lives in source, for concept-to-code navigation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityLocation {
    /// Repo-relative file path (`/` separators).
    pub file: String,
    /// `None` for whole-file entities.
    pub range: Option<SourceRange>,
}

impl EntityLocation {
    /// Compact display form, e.g. `app/src/lib.rs:9-17` or `app/src/lib.rs`.
    pub fn display(&self) -> String {
        match self.range {
            Some(r) => format!("{}:{}-{}", self.file, r.start_row + 1, r.end_row + 1),
            None => self.file.clone(),
        }
    }
}

/// Evidence-bearing view of an entity, populated by the caller.
///
/// All matching predicates are substring checks; callers should normalize
/// what they put here (paths use `/` separators relative to the repo root).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EntityProfile {
    pub entity: EntityRef,
    /// Language display name (e.g. "Rust"), if known.
    pub language: Option<String>,
    /// Documentation text associated with the entity: doc comments for
    /// functions, module docs for files. May be empty.
    pub doc: String,
    /// Source text in scope for this entity: whole file for file entities,
    /// the item's own text for functions.
    pub source: String,
    /// Kinds of symbols this entity declares. For file/module entities these
    /// are the symbols found inside; for function entities this is
    /// `["function"]` (the entity itself).
    pub symbol_kinds: Vec<String>,
    /// Build targets whose recipes or prerequisites mention this entity's
    /// file (empty when the build model does not reference it).
    pub stages: Vec<String>,
    /// Names of targets transitively depended on by `stages` (via the build
    /// dependency graph), excluding `stages` themselves.
    pub depends_on: Vec<String>,
    /// Names of targets that transitively depend on `stages`.
    pub required_by: Vec<String>,
    /// Whether the entity is a generated artifact.
    pub generated: bool,
    /// Whether the entity is a pipeline entry point (e.g. `fn main`,
    /// `if __name__ == "__main__"`).
    pub entry_point: bool,
    /// Entities this entity calls (resolved call-graph callees, as entity
    /// names like `format_name` or `Type::method`). Empty when no call
    /// graph evidence is available.
    pub calls: Vec<String>,
    /// Entities that call this entity (resolved call-graph callers).
    pub called_by: Vec<String>,
    /// The configuration variant this entity exists under, when the
    /// caller can derive one (e.g. `#[cfg]`/`//go:build`/preprocessor
    /// constraints, planning 2F/F2 variant applicability). `None` for
    /// agnostic entities and callers without variant evidence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<Variant>,
    /// Source location for navigation from a concept classification down
    /// to code. `None` when the caller cannot locate the entity.
    pub location: Option<EntityLocation>,
    /// Persisted data-flow analysis findings for this entity, keyed by
    /// fact family (`dead_store`, `unused_variable`, `unreachable_block`,
    /// `dead_branch`, `tainted_use`) with finding counts (planning
    /// 2F/F2 data-flow evidence). Populated only when the caller supplies
    /// fact-store evidence — `strata concepts --db`, `strata query --db`,
    /// and `strata analyze` read stored analysis facts; runs without a
    /// store leave this empty and data-flow predicates never match.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dataflow: BTreeMap<String, usize>,
}

/// Lowercased match fields for [`EntityProfile`], computed once per
/// profile instead of once per predicate evaluation — `source`
/// haystacks can be whole files, so per-eval `to_lowercase` dominated
/// `classify` on large repositories (roadmap 4.1).
#[derive(Debug, Default)]
struct LoweredProfile {
    name: String,
    doc: String,
    source: String,
    language: String,
    calls: Vec<String>,
    called_by: Vec<String>,
    stages: Vec<String>,
    depends_on: Vec<String>,
    required_by: Vec<String>,
}

impl LoweredProfile {
    fn from_profile(profile: &EntityProfile) -> Self {
        Self {
            name: profile.entity.name.to_lowercase(),
            doc: profile.doc.to_lowercase(),
            source: profile.source.to_lowercase(),
            language: profile.language.clone().unwrap_or_default().to_lowercase(),
            calls: profile.calls.iter().map(|c| c.to_lowercase()).collect(),
            called_by: profile.called_by.iter().map(|c| c.to_lowercase()).collect(),
            stages: profile.stages.iter().map(|s| s.to_lowercase()).collect(),
            depends_on: profile
                .depends_on
                .iter()
                .map(|s| s.to_lowercase())
                .collect(),
            required_by: profile
                .required_by
                .iter()
                .map(|s| s.to_lowercase())
                .collect(),
        }
    }

    fn haystack(&self, field: &str) -> &str {
        match field {
            "name" => &self.name,
            "doc" => &self.doc,
            "source" => &self.source,
            "language" => &self.language,
            _ => "",
        }
    }

    fn contains(&self, field: &str, needle: &str) -> bool {
        self.haystack(field).contains(&needle.to_lowercase())
    }
}

/// An executable evidence check evaluated against an [`EntityProfile`].
///
/// `Any` predicates take owned vectors and all pattern payloads are owned
/// strings because definitions can be built in code or parsed from
/// versioned definition files (`core::concept_file`); recursive `Any`
/// nesting is allowed but kept shallow in practice.
#[derive(Debug, Clone)]
pub enum Predicate {
    /// Entity kind matches (e.g. `KindIs("function")`).
    KindIs(String),
    /// Language name contains the substring (case-insensitive).
    LanguageContains(String),
    /// Entity name contains the substring (case-insensitive).
    NameContains(String),
    /// Documentation text contains the substring (case-insensitive).
    DocContains(String),
    /// Source text contains the substring (case-insensitive).
    SourceContains(String),
    /// Entity declares a symbol of this kind (`symbol_kinds` membership).
    HasSymbolKind(String),
    /// Entity is associated with at least one build stage.
    InBuildStage,
    /// Entity's stages transitively depend on at least one other target.
    StageDependsOnAny,
    /// At least one other target transitively depends on entity's stages.
    StageRequiredByAny,
    /// Entity's stages depend on a target whose name contains `pattern`.
    StageDependsOn(String),
    /// A target whose name contains `pattern` transitively depends on
    /// entity's stages.
    StageRequiredBy(String),
    /// Entity is a generated artifact.
    Generated,
    /// Entity is a pipeline entry point.
    EntryPoint,
    /// Entity calls a function whose entity name contains `pattern`
    /// (case-insensitive). Requires call-graph evidence in the profile.
    Calls(String),
    /// Entity is called by a function whose entity name contains
    /// `pattern` (case-insensitive). Requires call-graph evidence.
    CalledBy(String),
    /// At least one sub-predicate matches.
    Any(Vec<Predicate>),
    /// Every sub-predicate matches (vocabulary v3). Useful inside
    /// `any` groups, where sibling ops are otherwise disjunctive.
    All(Vec<Predicate>),
    /// The sub-predicate does not match (vocabulary v3).
    Not(Box<Predicate>),
    /// At least one of the entity's build-stage names contains
    /// `pattern` (case-insensitive) — direct stage-name evidence,
    /// complementing the dependency-relation stage predicates.
    StageNameContains(String),
    /// The entity's recorded variant constraints contain `pattern`
    /// (case-insensitive) — variant/config applicability evidence
    /// (planning 2F/F2). Matches against rendered atoms
    /// (`platform:…`, `build-type:…`, `cfg:…`, `version:lang=…`); an
    /// entity with no variant evidence never matches.
    VariantContains(String),
    /// The entity has at least `min` persisted data-flow findings of
    /// the `analysis` fact family (vocabulary v4; planning 2F/F2
    /// data-flow evidence). `analysis` names a finding family such as
    /// `dead_store`, `unused_variable`, `unreachable_block`,
    /// `dead_branch`, `tainted_use`, or `null_use`. Requires fact-store evidence in
    /// the profile (`strata concepts --db`/`query --db`/`analyze`);
    /// entities without stored analysis facts never match.
    DataflowEvidence { analysis: String, min: usize },
}

impl Predicate {
    /// Evaluate the predicate, returning whether it matched and a
    /// human-readable description of the check (used as evidence text).
    pub fn evaluate(&self, profile: &EntityProfile) -> (bool, String) {
        self.evaluate_lowered(profile, &LoweredProfile::from_profile(profile))
    }

    /// [`Predicate::evaluate`] with the profile's lowercase haystacks
    /// precomputed — `classify` hoists this to once per profile.
    fn evaluate_lowered(
        &self,
        profile: &EntityProfile,
        lowered: &LoweredProfile,
    ) -> (bool, String) {
        match self {
            Predicate::KindIs(kind) => (
                profile.entity.kind.as_str() == kind.as_str(),
                format!("entity kind is \"{kind}\""),
            ),
            Predicate::LanguageContains(pat) => (
                lowered.contains("language", pat),
                format!("language contains \"{pat}\""),
            ),
            Predicate::NameContains(pat) => (
                lowered.contains("name", pat),
                format!("name contains \"{pat}\""),
            ),
            Predicate::DocContains(pat) => (
                lowered.contains("doc", pat),
                format!("doc contains \"{pat}\""),
            ),
            Predicate::SourceContains(pat) => (
                lowered.contains("source", pat),
                format!("source contains \"{pat}\""),
            ),
            Predicate::HasSymbolKind(kind) => (
                profile.symbol_kinds.iter().any(|k| k == kind),
                format!("declares a \"{kind}\" symbol"),
            ),

            Predicate::InBuildStage => (
                !profile.stages.is_empty(),
                "participates in a build stage".to_string(),
            ),
            Predicate::StageDependsOnAny => (
                !profile.depends_on.is_empty(),
                "build stage depends on other stages".to_string(),
            ),
            Predicate::StageRequiredByAny => (
                !profile.required_by.is_empty(),
                "build stage is required by other stages".to_string(),
            ),
            Predicate::StageDependsOn(pat) => {
                let needle = pat.to_lowercase();
                let hit = lowered.depends_on.iter().any(|t| t.contains(&needle));
                (hit, format!("build stage depends on \"{pat}\""))
            }
            Predicate::StageRequiredBy(pat) => {
                let needle = pat.to_lowercase();
                let hit = lowered.required_by.iter().any(|t| t.contains(&needle));
                (hit, format!("build stage is required by \"{pat}\""))
            }
            Predicate::Generated => (profile.generated, "entity is generated".to_string()),
            Predicate::EntryPoint => (profile.entry_point, "entity is an entry point".to_string()),
            Predicate::Calls(pat) => {
                let needle = pat.to_lowercase();
                let hit = lowered.calls.iter().any(|c| c.contains(&needle));
                (hit, format!("calls \"{pat}\""))
            }
            Predicate::CalledBy(pat) => {
                let needle = pat.to_lowercase();
                let hit = lowered.called_by.iter().any(|c| c.contains(&needle));
                (hit, format!("called by \"{pat}\""))
            }
            Predicate::Any(subs) => {
                let mut matched_descs = Vec::new();
                let mut all_descs = Vec::new();
                let mut matched = false;
                for sub in subs {
                    let (m, d) = sub.evaluate_lowered(profile, lowered);
                    matched |= m;
                    if m {
                        matched_descs.push(d.clone());
                    }
                    all_descs.push(d);
                }
                let desc = if matched {
                    format!("any of: {}", matched_descs.join("; "))
                } else {
                    format!("any of: {}", all_descs.join("; "))
                };
                (matched, desc)
            }
            Predicate::All(subs) => {
                let mut unmatched_descs = Vec::new();
                let mut all_descs = Vec::new();
                let mut matched = true;
                for sub in subs {
                    let (m, d) = sub.evaluate_lowered(profile, lowered);
                    matched &= m;
                    if !m {
                        unmatched_descs.push(d.clone());
                    }
                    all_descs.push(d);
                }
                let desc = if matched {
                    format!("all of: {}", all_descs.join("; "))
                } else {
                    format!("all of (failed: {})", unmatched_descs.join("; "))
                };
                (matched, desc)
            }
            Predicate::Not(sub) => {
                let (m, d) = sub.evaluate_lowered(profile, lowered);
                (!m, format!("not ({d})"))
            }
            Predicate::StageNameContains(pat) => {
                let needle = pat.to_lowercase();
                let hit = lowered.stages.iter().any(|s| s.contains(&needle));
                (hit, format!("build stage name contains \"{pat}\""))
            }
            Predicate::VariantContains(pat) => {
                let hit = profile
                    .variant
                    .as_ref()
                    .is_some_and(|v| variant_haystack(v).contains(&pat.to_lowercase()));
                (hit, format!("variant constraints contain \"{pat}\""))
            }
            Predicate::DataflowEvidence { analysis, min } => {
                let count = profile.dataflow.get(analysis).copied().unwrap_or(0);
                (
                    count >= *min,
                    format!("{count} \"{analysis}\" data-flow finding(s), need {min}"),
                )
            }
        }
    }
}

/// Render a [`Variant`] as a lowercase space-joined atom haystack for
/// [`Predicate::VariantContains`]: `platform:…`, `build-type:…`,
/// `cfg:…` per feature/cfg atom, and `version:lang=…` per declared
/// version.
fn variant_haystack(v: &Variant) -> String {
    let mut atoms = Vec::new();
    if let Some(p) = &v.platform {
        atoms.push(format!("platform:{p}"));
    }
    if let Some(b) = &v.build_type {
        atoms.push(format!("build-type:{b}"));
    }
    for f in &v.features {
        atoms.push(format!("cfg:{f}"));
    }
    for (lang, ver) in &v.versions {
        atoms.push(format!("version:{lang}={ver}"));
    }
    atoms.join(" ").to_lowercase()
}

/// Classification confidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// All required evidence present, enough supporting evidence, no
    /// counterevidence.
    Match,
    /// Required evidence present but supporting evidence is weak.
    Candidate,
    /// Required evidence missing or counterevidence present.
    Rejected,
}

impl Verdict {
    pub fn as_str(&self) -> &'static str {
        match self {
            Verdict::Match => "match",
            Verdict::Candidate => "candidate",
            Verdict::Rejected => "rejected",
        }
    }
}

/// One piece of evaluated evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceItem {
    /// Human-readable description of the predicate that was checked.
    pub description: String,
    /// Whether the predicate matched.
    pub matched: bool,
}

/// The result of applying a [`ConceptDefinition`] to an [`EntityProfile`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Classification {
    pub entity: EntityRef,
    pub concept: String,
    pub concept_version: u32,
    pub verdict: Verdict,
    /// Number of supporting predicates that matched.
    pub supporting_hits: usize,
    /// Supporting evidence required for a `Match` verdict.
    pub min_supporting: usize,
    /// Matched supporting predicates (evidence for the classification).
    pub supporting: Vec<EvidenceItem>,
    /// Supporting predicates that did not match (absent evidence that would
    /// have strengthened the classification).
    pub absent_supporting: Vec<EvidenceItem>,
    /// Matched counterevidence predicates.
    pub counterevidence: Vec<EvidenceItem>,
    /// Required predicates that did not match.
    pub absent_required: Vec<EvidenceItem>,
    /// All required predicate outcomes (matched and unmatched), so the
    /// classification shows the full required-evidence picture.
    pub required: Vec<EvidenceItem>,
    /// Other concepts that also produced a non-rejected verdict for this
    /// entity. Filled in by the runner, not by [`evaluate`].
    pub alternatives: Vec<String>,
    /// Explanations produced by concept-to-concept relations
    /// ([`ConceptDefinition::relations`]): verdict downgrades and
    /// informational notes. Filled in by [`classify`], not [`evaluate`].
    #[serde(default)]
    pub relation_notes: Vec<String>,
    pub provenance: Provenance,
}

/// A relationship from one concept to another (planning 2F/F4).
/// Relations are evaluated as a post-pass in [`classify`]: they can
/// downgrade a `Match` to `Candidate` and always leave an explanatory
/// [`Classification::relation_notes`] entry. They never promote a
/// verdict and never reject outright.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationKind {
    /// This concept is a specialization of `concept`: a non-rejected
    /// self-classification whose target classifies the same entity as
    /// `Rejected` is downgraded to `Candidate`.
    SubconceptOf,
    /// This concept and `concept` cannot both be `Match` on the same
    /// entity: the weaker classification (fewer supporting hits, then
    /// lexicographically greater name) is downgraded to `Candidate`.
    MutuallyExclusiveWith,
    /// `concept` is an alternative label for the same role; matching
    /// both is informational only.
    AlternativeTo,
    /// This concept requires `concept` to also classify the entity
    /// non-rejected: a `Match` self-classification is downgraded to
    /// `Candidate` when the target is missing or `Rejected`.
    Requires,
}

/// One declared relationship between concepts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConceptRelation {
    pub relation: RelationKind,
    /// Name of the related concept.
    pub concept: String,
}

/// An executable concept definition.
///
/// Definitions are built in code ([`builtin_definitions`]) or parsed from
/// versioned TOML files by [`crate::concept_file`]. `docs/architecture/
/// concepts.md` lists additional fields (relationships to other concepts,
/// scope and configuration, human confirmation, evolvable test suites)
/// that are not yet modeled; see the module docs and roadmap item 1.8
/// notes.
#[derive(Debug, Clone)]
pub struct ConceptDefinition {
    pub name: String,
    pub version: u32,
    /// Entity kinds this concept applies to (matched against
    /// [`EntityKind::as_str`]). Entities of other kinds are not classified.
    pub applies_to: Vec<String>,
    /// Predicates that must all match for any non-rejected verdict.
    pub required: Vec<Predicate>,
    /// Predicates that strengthen the classification when matched.
    pub supporting: Vec<Predicate>,
    /// Predicates that contradict the concept; any match rejects.
    pub counterevidence: Vec<Predicate>,
    /// Supporting hits needed for `Verdict::Match`.
    pub min_supporting: usize,
    /// Where the concept is documented or defined.
    pub source_links: Vec<String>,
    /// Assumptions baked into the rule set, recorded in provenance.
    pub assumptions: Vec<String>,
    /// Relationships to other concepts, applied as a post-pass by
    /// [`classify`] (planning 2F/F4).
    pub relations: Vec<ConceptRelation>,
}

/// Apply `def` to `profile`.
///
/// Returns `None` when the entity kind is outside `applies_to` — such
/// entities are not classified at all rather than reported as rejected.
pub fn evaluate(def: &ConceptDefinition, profile: &EntityProfile) -> Option<Classification> {
    evaluate_lowered(def, profile, &LoweredProfile::from_profile(profile))
}

/// [`evaluate`] with the profile's lowercase haystacks precomputed;
/// [`classify`] hoists this to once per profile (roadmap 4.1).
fn evaluate_lowered(
    def: &ConceptDefinition,
    profile: &EntityProfile,
    lowered: &LoweredProfile,
) -> Option<Classification> {
    if !def
        .applies_to
        .iter()
        .any(|k| k.as_str() == profile.entity.kind.as_str())
    {
        return None;
    }

    let mut absent_required = Vec::new();
    let mut required = Vec::new();
    for p in &def.required {
        let (matched, desc) = p.evaluate_lowered(profile, lowered);
        required.push(EvidenceItem {
            description: desc.clone(),
            matched,
        });
        if !matched {
            absent_required.push(EvidenceItem {
                description: desc,
                matched: false,
            });
        }
    }

    let mut supporting = Vec::new();
    let mut absent_supporting = Vec::new();
    for p in &def.supporting {
        let (matched, desc) = p.evaluate_lowered(profile, lowered);
        let item = EvidenceItem {
            description: desc,
            matched,
        };
        if matched {
            supporting.push(item);
        } else {
            absent_supporting.push(item);
        }
    }

    let mut counterevidence = Vec::new();
    for p in &def.counterevidence {
        let (matched, desc) = p.evaluate_lowered(profile, lowered);
        if matched {
            counterevidence.push(EvidenceItem {
                description: desc,
                matched: true,
            });
        }
    }

    let verdict = if !absent_required.is_empty() || !counterevidence.is_empty() {
        Verdict::Rejected
    } else if supporting.len() >= def.min_supporting {
        Verdict::Match
    } else {
        Verdict::Candidate
    };

    Some(Classification {
        entity: profile.entity.clone(),
        concept: def.name.clone(),
        concept_version: def.version,
        verdict,
        supporting_hits: supporting.len(),
        min_supporting: def.min_supporting,
        supporting,
        absent_supporting,
        counterevidence,
        absent_required,
        required,
        alternatives: Vec::new(),
        relation_notes: Vec::new(),
        provenance: Provenance {
            source: def.name.clone(),
            producer: PRODUCER.to_string(),
            configuration: None,
            assumptions: def.assumptions.clone(),
            certainty: Certainty::Likely,
            ..Default::default()
        },
    })
}

/// Apply every definition in `defs` to `profiles`, returning all
/// classifications. Entities whose kind no definition applies to are
/// skipped. Each classification's `alternatives` lists the other concepts
/// that also produced a non-rejected verdict for the same entity.
pub fn classify(defs: &[ConceptDefinition], profiles: &[EntityProfile]) -> Vec<Classification> {
    // Profile×definition evaluation is embarrassingly parallel; the
    // indexed `flat_map_iter` collect preserves profile/definition
    // order so classifications stay deterministic (roadmap 4.1
    // rayon contract).
    let mut out: Vec<Classification> = profiles
        .par_iter()
        .flat_map_iter(|profile| {
            let lowered = LoweredProfile::from_profile(profile);
            defs.iter()
                .filter_map(|def| evaluate_lowered(def, profile, &lowered))
                .collect::<Vec<_>>()
        })
        .collect();
    // Alternatives: other non-rejected concepts for the same entity.
    // Group row indices by entity once so each classification scans
    // only its own entity's rows — the previous all-pairs scan was
    // quadratic in the classification count and dominated `corpus
    // run` concepts timing on large repos.
    let mut rows_by_entity: std::collections::BTreeMap<String, Vec<usize>> =
        std::collections::BTreeMap::new();
    for (i, c) in out.iter().enumerate() {
        rows_by_entity
            .entry(c.entity.id.clone())
            .or_default()
            .push(i);
    }
    for i in 0..out.len() {
        let alts: Vec<String> = {
            let entity_id = out[i].entity.id.as_str();
            let concept = out[i].concept.as_str();
            rows_by_entity
                .get(entity_id)
                .map(|rows| {
                    rows.iter()
                        .filter(|&&j| {
                            let o = &out[j];
                            o.concept != concept && o.verdict != Verdict::Rejected
                        })
                        .map(|&j| out[j].concept.clone())
                        .collect()
                })
                .unwrap_or_default()
        };
        out[i].alternatives = alts;
    }
    apply_relations(defs, &mut out);
    out
}

/// Apply declared concept relations as a post-pass over `out`
/// (planning 2F/F4). Relations only ever downgrade `Match` to
/// `Candidate` and append [`Classification::relation_notes`]; see
/// [`RelationKind`] for per-relation semantics.
fn apply_relations(defs: &[ConceptDefinition], out: &mut [Classification]) {
    let def_by_name: std::collections::BTreeMap<&str, &ConceptDefinition> =
        defs.iter().map(|d| (d.name.as_str(), d)).collect();

    for i in 0..out.len() {
        let (entity_id, concept_name) = (out[i].entity.id.clone(), out[i].concept.clone());
        let Some(def) = def_by_name.get(concept_name.as_str()).copied() else {
            continue;
        };
        for rel in &def.relations {
            let target = out
                .iter()
                .position(|c| c.entity.id == entity_id && c.concept == rel.concept);
            let target_verdict = target.map(|j| out[j].verdict);
            let downgrade = |c: &mut Classification, note: String| {
                if c.verdict == Verdict::Match {
                    c.verdict = Verdict::Candidate;
                }
                c.relation_notes.push(note);
            };
            match rel.relation {
                RelationKind::Requires => {
                    let satisfied = matches!(
                        target_verdict,
                        Some(Verdict::Match) | Some(Verdict::Candidate)
                    );
                    if !satisfied {
                        downgrade(
                            &mut out[i],
                            format!(
                                "requires concept \"{}\" to classify this entity",
                                rel.concept
                            ),
                        );
                    }
                }
                RelationKind::MutuallyExclusiveWith => {
                    if out[i].verdict == Verdict::Match && target_verdict == Some(Verdict::Match) {
                        let j = target.unwrap();
                        // Weaker supporting evidence loses; ties go to
                        // the lexicographically smaller concept name.
                        let i_weaker = out[i].supporting_hits < out[j].supporting_hits
                            || (out[i].supporting_hits == out[j].supporting_hits
                                && out[i].concept > out[j].concept);
                        if i_weaker {
                            downgrade(
                                &mut out[i],
                                format!("conflicts with \"{}\" (mutually exclusive)", rel.concept),
                            );
                        } else {
                            downgrade(
                                &mut out[j],
                                format!("conflicts with \"{}\" (mutually exclusive)", concept_name),
                            );
                        }
                    }
                }
                RelationKind::SubconceptOf => {
                    if target_verdict == Some(Verdict::Rejected) {
                        downgrade(
                            &mut out[i],
                            format!(
                                "subconcept of \"{}\" which rejected this entity",
                                rel.concept
                            ),
                        );
                    }
                }
                RelationKind::AlternativeTo => {
                    if matches!(
                        target_verdict,
                        Some(Verdict::Match) | Some(Verdict::Candidate)
                    ) {
                        out[i]
                            .relation_notes
                            .push(format!("alternative to \"{}\"", rel.concept));
                    }
                }
            }
        }
    }
}

/// Filters for concept-to-code queries.
#[derive(Debug, Clone, Default)]
pub struct QueryFilter {
    /// Only classifications of this concept.
    pub concept: Option<String>,
    /// Only classifications with this verdict.
    pub verdict: Option<Verdict>,
    /// Only classifications of entities with this kind.
    pub entity_kind: Option<String>,
}

/// A query result: a classification joined with its entity's location and
/// source text (for optional display).
pub struct QueryHit<'a> {
    pub classification: &'a Classification,
    pub location: Option<&'a EntityLocation>,
    /// The entity's source text as captured in its profile.
    pub source: &'a str,
}

/// Query classifications, joining each with its entity profile for
/// navigation. Profiles are matched to classifications by entity id.
///
/// This is the read side of the concept-to-code direction described in
/// `docs/architecture/concepts.md` ("Show me all adapters"): results carry
/// the evidence chain plus a source location.
pub fn query<'a>(
    classifications: &'a [Classification],
    profiles: &'a [EntityProfile],
    filter: &QueryFilter,
) -> Vec<QueryHit<'a>> {
    classifications
        .iter()
        .filter(|c| {
            filter
                .concept
                .as_ref()
                .is_none_or(|name| &c.concept == name)
                && filter.verdict.is_none_or(|v| c.verdict == v)
                && filter
                    .entity_kind
                    .as_ref()
                    .is_none_or(|k| c.entity.kind.as_str() == k)
        })
        .map(|c| {
            let profile = profiles.iter().find(|p| p.entity.id == c.entity.id);
            QueryHit {
                classification: c,
                location: profile.and_then(|p| p.location.as_ref()),
                source: profile.map(|p| p.source.as_str()).unwrap_or(""),
            }
        })
        .collect()
}

/// The built-in concept catalog for the vertical slice.
///
/// `data-transformer`: an entity that converts data from one representation
/// to another within a pipeline. Required evidence is deliberately minimal
/// (it is or contains a function, and its name or docs signal a
/// transformation role); pipeline position and parse/emit mechanics are
/// supporting evidence; test code is counterevidence.
pub fn builtin_definitions() -> Vec<ConceptDefinition> {
    vec![ConceptDefinition {
        name: "data-transformer".to_string(),
        version: 3,
        applies_to: vec!["file".to_string(), "function".to_string()],
        required: vec![
            Predicate::Any(vec![
                Predicate::KindIs("function".to_string()),
                Predicate::HasSymbolKind("function".to_string()),
            ]),
            Predicate::Any(vec![
                Predicate::NameContains("transform".to_string()),
                Predicate::NameContains("convert".to_string()),
                Predicate::NameContains("format".to_string()),
                Predicate::NameContains("summar".to_string()),
                Predicate::NameContains("report".to_string()),
                Predicate::NameContains("normaliz".to_string()),
                Predicate::NameContains("encod".to_string()),
                Predicate::NameContains("decod".to_string()),
                Predicate::DocContains("transform".to_string()),
                Predicate::DocContains("convert".to_string()),
                Predicate::DocContains("format".to_string()),
                Predicate::DocContains("summar".to_string()),
                Predicate::DocContains("report".to_string()),
                Predicate::DocContains("normaliz".to_string()),
            ]),
        ],
        supporting: vec![
            Predicate::InBuildStage,
            Predicate::StageDependsOnAny,
            Predicate::StageRequiredByAny,
            Predicate::Any(vec![
                Predicate::SourceContains("parse".to_string()),
                Predicate::SourceContains("split".to_string()),
                Predicate::SourceContains("json".to_string()),
                Predicate::SourceContains("loads".to_string()),
                Predicate::SourceContains("stdin".to_string()),
                Predicate::SourceContains("open".to_string()),
                Predicate::SourceContains("input".to_string()),
            ]),
            Predicate::Any(vec![
                Predicate::SourceContains("print".to_string()),
                Predicate::SourceContains("write".to_string()),
                Predicate::SourceContains("format!".to_string()),
                Predicate::SourceContains("writeln".to_string()),
                Predicate::SourceContains("dump".to_string()),
                Predicate::SourceContains("emit".to_string()),
                Predicate::SourceContains("to_string".to_string()),
                Predicate::SourceContains("output".to_string()),
            ]),
            // Call-graph evidence: the entity calls a parse/format/emit
            // style helper (resolved edges from the Rust and Python call
            // graphs; unresolved calls provide no evidence).
            Predicate::Any(vec![
                Predicate::Calls("format".to_string()),
                Predicate::Calls("parse".to_string()),
                Predicate::Calls("convert".to_string()),
                Predicate::Calls("transform".to_string()),
                Predicate::Calls("emit".to_string()),
                Predicate::Calls("write".to_string()),
                Predicate::Calls("load".to_string()),
                Predicate::Calls("read".to_string()),
            ]),
            // Reverse call-graph evidence: the entity is invoked by a
            // pipeline/report/entry-point driver, suggesting it is a
            // pipeline stage helper rather than a leaf utility.
            Predicate::Any(vec![
                Predicate::CalledBy("report".to_string()),
                Predicate::CalledBy("pipeline".to_string()),
                Predicate::CalledBy("driver".to_string()),
                Predicate::CalledBy("main".to_string()),
                Predicate::CalledBy("entry".to_string()),
            ]),
        ],
        counterevidence: vec![Predicate::Any(vec![
            Predicate::SourceContains("#[test]".to_string()),
            Predicate::SourceContains("#[cfg(test)]".to_string()),
            Predicate::SourceContains("def test_".to_string()),
            Predicate::SourceContains("import unittest".to_string()),
            Predicate::SourceContains("mod tests".to_string()),
        ])],
        min_supporting: 2,
        source_links: vec!["docs/architecture/concepts.md".to_string()],
        assumptions: vec![
            "Role signals are name/doc keyword matches plus resolved \
             call-graph edges from Rust and Python frontends \
             (syntax-directed); unresolved calls provide no call evidence"
                .to_string(),
            "Pipeline stages come from Makefile recipe/prerequisite mentions \
             plus canonical BuildProject target mentions (sources, outputs, \
             command consumes/produces) across lowered manifests; Maven/Gradle \
             have no canonical lowering yet"
                .to_string(),
            "Function entities inherit their containing file's build-stage \
             evidence"
                .to_string(),
        ],
        relations: vec![],
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(kind: &str, name: &str) -> EntityProfile {
        EntityProfile {
            entity: EntityRef {
                kind: match kind {
                    "file" => EntityKind::File,
                    "function" => EntityKind::Function,
                    "module" => EntityKind::Module,
                    "class" => EntityKind::Class,
                    other => EntityKind::Other(other.to_string()),
                },
                id: format!("{kind}:{name}"),
                name: name.to_string(),
            },
            ..Default::default()
        }
    }

    fn transformer_profile() -> EntityProfile {
        let mut p = profile("function", "transform_record");
        p.language = Some("Rust".to_string());
        p.doc = "Transform one input record into a JSON line.".to_string();
        p.source =
            "let (name, amount) = line.split_once(',')?; amount.parse(); format!(...)".to_string();
        p.symbol_kinds = vec!["function".to_string()];
        p
    }

    #[test]
    fn predicate_matching_is_case_insensitive() {
        let p = transformer_profile();
        let (m, _) = Predicate::NameContains("TRANSFORM".to_string()).evaluate(&p);
        assert!(m);
        let (m, _) = Predicate::DocContains("json line".to_string()).evaluate(&p);
        assert!(m);
    }

    #[test]
    fn variant_contains_matches_rendered_atoms() {
        let mut p = transformer_profile();
        p.variant = Some(Variant {
            platform: Some("windows".to_string()),
            features: ["serde".to_string(), "any(unix,windows)".to_string()]
                .into_iter()
                .collect(),
            versions: [("rust".to_string(), "1.85".to_string())]
                .into_iter()
                .collect(),
            ..Default::default()
        });
        for (pat, expected) in [
            ("platform:windows", true),
            ("PLATFORM:WINDOWS", true),
            ("cfg:serde", true),
            ("cfg:any(unix", true),
            ("version:rust=1.85", true),
            ("platform:linux", false),
            ("cfg:tokio", false),
        ] {
            let (m, _) = Predicate::VariantContains(pat.to_string()).evaluate(&p);
            assert_eq!(m, expected, "pattern {pat}");
        }
        // No variant evidence never matches.
        let p2 = transformer_profile();
        let (m, _) = Predicate::VariantContains("cfg:".to_string()).evaluate(&p2);
        assert!(!m);
    }

    #[test]
    fn v3_combinators_and_stage_name_predicate() {
        let mut p = transformer_profile();
        p.stages = vec!["build".to_string(), "test-all".to_string()];
        p.source = "no markers here".to_string();
        p.doc.clear();

        // `all` requires every sub-predicate.
        let all = Predicate::All(vec![
            Predicate::StageNameContains("test".to_string()),
            Predicate::Not(Box::new(Predicate::SourceContains("unsafe".to_string()))),
        ]);
        let (m, _) = all.evaluate(&p);
        assert!(m);

        // `not` inverts; a failing `all` arm reports the failure.
        let (m, desc) = Predicate::Not(Box::new(Predicate::Generated)).evaluate(&p);
        assert!(m);
        assert!(desc.contains("not"));
        let all_fail = Predicate::All(vec![
            Predicate::StageNameContains("test".to_string()),
            Predicate::Not(Box::new(Predicate::SourceContains("markers".to_string()))),
        ]);
        let (m, desc) = all_fail.evaluate(&p);
        assert!(!m);
        assert!(desc.contains("failed"));

        // Stage-name matching is case-insensitive substring.
        let (m, _) = Predicate::StageNameContains("TEST-ALL".to_string()).evaluate(&p);
        assert!(m);
        let (m, _) = Predicate::StageNameContains("deploy".to_string()).evaluate(&p);
        assert!(!m);
        // No stage evidence never matches.
        let p2 = transformer_profile();
        let (m, _) = Predicate::StageNameContains("build".to_string()).evaluate(&p2);
        assert!(!m);
    }

    #[test]
    fn dataflow_evidence_matches_family_counts() {
        let mut p = transformer_profile();
        p.dataflow.insert("dead_store".to_string(), 2);
        p.dataflow.insert("tainted_use".to_string(), 1);

        // min defaults handled at parse time; evaluate takes the
        // resolved count threshold.
        let (m, desc) = Predicate::DataflowEvidence {
            analysis: "dead_store".to_string(),
            min: 2,
        }
        .evaluate(&p);
        assert!(m);
        assert!(desc.contains("dead_store"));

        // Below the threshold does not match.
        let (m, _) = Predicate::DataflowEvidence {
            analysis: "dead_store".to_string(),
            min: 3,
        }
        .evaluate(&p);
        assert!(!m);

        // Unknown family and empty evidence never match.
        let (m, _) = Predicate::DataflowEvidence {
            analysis: "unreachable_block".to_string(),
            min: 1,
        }
        .evaluate(&p);
        assert!(!m);
        let p2 = transformer_profile();
        let (m, _) = Predicate::DataflowEvidence {
            analysis: "dead_store".to_string(),
            min: 1,
        }
        .evaluate(&p2);
        assert!(!m);
    }

    #[test]
    fn called_by_matches_caller_entity_names() {
        let mut p = transformer_profile();
        p.called_by = vec!["Greeter::report".to_string()];
        let (m, desc) = Predicate::CalledBy("report".to_string()).evaluate(&p);
        assert!(m);
        assert!(desc.contains("report"));

        // Case-insensitive and matches any caller in the set.
        let (m, _) = Predicate::CalledBy("GREETER".to_string()).evaluate(&p);
        assert!(m);

        // No call-graph evidence -> no match.
        let p2 = transformer_profile();
        let (m, _) = Predicate::CalledBy("report".to_string()).evaluate(&p2);
        assert!(!m);
    }

    #[test]
    fn any_predicate_reports_matched_alternative() {
        let p = transformer_profile();
        let pred = Predicate::Any(vec![
            Predicate::NameContains("nonexistent".to_string()),
            Predicate::NameContains("transform".to_string()),
        ]);
        let (m, desc) = pred.evaluate(&p);
        assert!(m);
        assert!(desc.contains("transform"));
    }

    #[test]
    fn match_verdict_with_strong_evidence() {
        let mut p = transformer_profile();
        p.stages = vec!["transform".to_string()];
        p.depends_on = vec!["build".to_string()];
        p.required_by = vec!["report".to_string()];
        let def = &builtin_definitions()[0];
        let c = evaluate(def, &p).unwrap();
        assert_eq!(c.verdict, Verdict::Match);
        assert!(c.supporting_hits >= c.min_supporting);
        assert!(c.absent_required.is_empty());
        assert!(c.counterevidence.is_empty());
    }

    #[test]
    fn candidate_verdict_with_weak_support() {
        // Required evidence only: a function named format_name with a doc
        // mention but no pipeline or IO signals.
        let mut p = profile("function", "format_name");
        p.doc = "Format a record name for display.".to_string();
        p.source = "name.trim().to_uppercase()".to_string();
        p.symbol_kinds = vec!["function".to_string()];
        let def = &builtin_definitions()[0];
        let c = evaluate(def, &p).unwrap();
        assert_eq!(c.verdict, Verdict::Candidate);
        assert!(!c.absent_required.is_empty() || c.supporting_hits < c.min_supporting);
    }

    #[test]
    fn rejected_when_required_evidence_absent() {
        let mut p = profile("function", "helper");
        p.source = "fn helper() {}".to_string();
        p.symbol_kinds = vec!["function".to_string()];
        let def = &builtin_definitions()[0];
        let c = evaluate(def, &p).unwrap();
        assert_eq!(c.verdict, Verdict::Rejected);
        assert!(!c.absent_required.is_empty());
    }

    #[test]
    fn rejected_on_counterevidence() {
        let mut p = transformer_profile();
        p.stages = vec!["test".to_string()];
        p.depends_on = vec!["build".to_string()];
        p.source.push_str("\n#[test]\nfn it_works() {}");
        let def = &builtin_definitions()[0];
        let c = evaluate(def, &p).unwrap();
        assert_eq!(c.verdict, Verdict::Rejected);
        assert!(!c.counterevidence.is_empty());
    }

    #[test]
    fn inapplicable_kinds_are_not_classified() {
        let p = profile("class", "Widget");
        let def = &builtin_definitions()[0];
        assert!(evaluate(def, &p).is_none());
    }

    #[test]
    fn stage_predicates_match_target_names() {
        let mut p = profile("file", "scripts/report.py");
        p.stages = vec!["report".to_string()];
        p.depends_on = vec!["transform".to_string(), "build".to_string()];
        p.required_by = vec!["all".to_string()];
        assert!(Predicate::InBuildStage.evaluate(&p).0);
        assert!(
            Predicate::StageDependsOn("transform".to_string())
                .evaluate(&p)
                .0
        );
        assert!(Predicate::StageRequiredBy("all".to_string()).evaluate(&p).0);
        assert!(
            !Predicate::StageDependsOn("codegen".to_string())
                .evaluate(&p)
                .0
        );
    }

    #[test]
    fn query_filters_and_joins_locations() {
        let mut p = transformer_profile();
        p.location = Some(EntityLocation {
            file: "app/src/lib.rs".to_string(),
            range: Some(SourceRange {
                start_row: 8,
                start_col: 0,
                end_row: 16,
                end_col: 1,
            }),
        });
        let defs = builtin_definitions();
        let profiles = [p];
        let cs = classify(&defs, &profiles);
        assert_eq!(cs.len(), 1);

        // No filter: one hit with location and source.
        let hits = query(&cs, &profiles, &QueryFilter::default());
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].location.as_ref().unwrap().display(),
            "app/src/lib.rs:9-17"
        );
        assert!(hits[0].source.contains("split_once"));

        // Verdict filter excludes non-matches.
        let hits = query(
            &cs,
            &profiles,
            &QueryFilter {
                verdict: Some(Verdict::Rejected),
                ..Default::default()
            },
        );
        assert!(hits.is_empty());

        // Kind filter.
        let hits = query(
            &cs,
            &profiles,
            &QueryFilter {
                entity_kind: Some("file".to_string()),
                ..Default::default()
            },
        );
        assert!(hits.is_empty());
    }

    #[test]
    fn classify_fills_alternatives() {
        let defs = vec![
            ConceptDefinition {
                name: "a".to_string(),
                version: 1,
                applies_to: vec!["function".to_string()],
                required: vec![],
                supporting: vec![],
                counterevidence: vec![],
                min_supporting: 0,
                source_links: vec![],
                assumptions: vec![],
                relations: vec![],
            },
            ConceptDefinition {
                name: "b".to_string(),
                version: 1,
                applies_to: vec!["function".to_string()],
                required: vec![],
                supporting: vec![],
                counterevidence: vec![],
                min_supporting: 0,
                source_links: vec![],
                assumptions: vec![],
                relations: vec![],
            },
        ];
        let p = profile("function", "f");
        let results = classify(&defs, &[p]);
        assert_eq!(results.len(), 2);
        // With no required/supporting/counter predicates both match (0 >= 0),
        // so each lists the other as an alternative.
        assert_eq!(results[0].alternatives, vec!["b".to_string()]);
        assert_eq!(results[1].alternatives, vec!["a".to_string()]);
    }

    fn bare_def(name: &str, relations: Vec<ConceptRelation>) -> ConceptDefinition {
        ConceptDefinition {
            name: name.to_string(),
            version: 1,
            applies_to: vec!["function".to_string()],
            required: vec![],
            supporting: vec![],
            counterevidence: vec![],
            min_supporting: 0,
            source_links: vec![],
            assumptions: vec![],
            relations,
        }
    }

    fn rel(kind: RelationKind, concept: &str) -> ConceptRelation {
        ConceptRelation {
            relation: kind,
            concept: concept.to_string(),
        }
    }

    #[test]
    fn requires_relation_downgrades_when_target_rejected() {
        // `a` matches trivially; `b` has an unsatisfiable required
        // predicate so it rejects. `a` requires `b` -> Candidate.
        let mut b = bare_def("b", vec![]);
        b.required = vec![Predicate::NameContains("zzz".to_string())];
        let defs = vec![bare_def("a", vec![rel(RelationKind::Requires, "b")]), b];
        let results = classify(&defs, &[profile("function", "f")]);
        let a = results.iter().find(|c| c.concept == "a").unwrap();
        assert_eq!(a.verdict, Verdict::Candidate);
        assert!(a
            .relation_notes
            .iter()
            .any(|n| n.contains("requires concept \"b\"")));
    }

    #[test]
    fn requires_relation_keeps_match_when_target_matches() {
        let defs = vec![
            bare_def("a", vec![rel(RelationKind::Requires, "b")]),
            bare_def("b", vec![]),
        ];
        let results = classify(&defs, &[profile("function", "f")]);
        let a = results.iter().find(|c| c.concept == "a").unwrap();
        assert_eq!(a.verdict, Verdict::Match);
        assert!(a.relation_notes.is_empty());
    }

    #[test]
    fn mutually_exclusive_downgrades_weaker_match() {
        // Both match with equal support; the lexicographically greater
        // name ("b") loses.
        let defs = vec![
            bare_def("a", vec![rel(RelationKind::MutuallyExclusiveWith, "b")]),
            bare_def("b", vec![]),
        ];
        let results = classify(&defs, &[profile("function", "f")]);
        let a = results.iter().find(|c| c.concept == "a").unwrap();
        let b = results.iter().find(|c| c.concept == "b").unwrap();
        assert_eq!(a.verdict, Verdict::Match);
        assert_eq!(b.verdict, Verdict::Candidate);
        assert!(b
            .relation_notes
            .iter()
            .any(|n| n.contains("mutually exclusive")));
    }

    #[test]
    fn subconcept_of_downgrades_when_parent_rejected() {
        let mut parent = bare_def("parent", vec![]);
        parent.required = vec![Predicate::NameContains("zzz".to_string())];
        let defs = vec![
            bare_def("child", vec![rel(RelationKind::SubconceptOf, "parent")]),
            parent,
        ];
        let results = classify(&defs, &[profile("function", "f")]);
        let child = results.iter().find(|c| c.concept == "child").unwrap();
        assert_eq!(child.verdict, Verdict::Candidate);
        assert!(child
            .relation_notes
            .iter()
            .any(|n| n.contains("subconcept of \"parent\"")));
    }

    #[test]
    fn alternative_to_is_informational() {
        let defs = vec![
            bare_def("a", vec![rel(RelationKind::AlternativeTo, "b")]),
            bare_def("b", vec![]),
        ];
        let results = classify(&defs, &[profile("function", "f")]);
        let a = results.iter().find(|c| c.concept == "a").unwrap();
        assert_eq!(a.verdict, Verdict::Match);
        assert!(a
            .relation_notes
            .iter()
            .any(|n| n.contains("alternative to \"b\"")));
    }
}
