//! Versioned concept definition files (TOML).
//!
//! `docs/architecture/concepts.md` calls for concept definitions to be
//! stored as versioned data rather than embedded in code. This module
//! parses a documented TOML subset into [`ConceptDefinition`]s:
//!
//! ```toml
//! name = "entry-point"
//! version = 1
//! applies_to = ["function"]
//! min_supporting = 1
//!
//! [[required]]
//! op = "kind_is"
//! kind = "function"
//!
//! [[supporting]]
//! op = "entry_point"
//!
//! [[counterevidence]]
//! op = "any"
//! predicates = [
//!   { op = "source_contains", pattern = "#[test]" },
//! ]
//! ```
//!
//! Each predicate is a table with an `op` tag naming the
//! [`Predicate`](crate::concepts::Predicate) variant (snake_case) plus the
//! variant's payload field: `pattern` for substring/stage/call checks,
//! `kind` for `kind_is`/`has_symbol_kind`, `predicates` for `any`, and no
//! payload for the flag predicates (`in_build_stage`, `generated`,
//! `entry_point`, `stage_depends_on_any`, `stage_required_by_any`).
//!
//! `name`, `applies_to`, and `min_supporting` are required; `version`
//! defaults to 1 and must not exceed [`CONCEPT_DEFINITION_VERSION`]
//! (newer files are rejected loudly), and the predicate lists and
//! `source_links`/`assumptions`/`relations` default to empty.
//! `dataflow_evidence` predicates (vocabulary v4) match persisted
//! data-flow finding counts on the entity profile — they only fire
//! when the caller supplies fact-store evidence (`strata concepts
//! --db`, `strata query --db`, `strata analyze`).
//! `[[relations]]` tables declare
//! concept-to-concept relations (`subconcept_of`,
//! `mutually_exclusive_with`, `alternative_to`, `requires`) applied as a
//! `classify` post-pass (planning 2F/F4). Unknown keys are errors
//! (`deny_unknown_fields`) so typos in rule files fail loudly. The
//! file's path is recorded in the definition's `assumptions`, which flow
//! into fact provenance.
//!
//! Loading accepts either a single `.toml` file or a directory whose
//! direct `*.toml` children are all loaded in sorted order
//! ([`load_paths`]). Duplicate concept names across the combined
//! builtin + file set are rejected by the caller
//! (`cli::concepts::load_definitions`).

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::concepts::{ConceptDefinition, ConceptRelation, Predicate, RelationKind};

/// Errors produced while loading concept definition files.
#[derive(Debug)]
pub enum ConceptFileError {
    /// The path does not exist or is not a file/directory.
    NotFound { path: PathBuf },
    /// A file could not be read.
    Io { path: PathBuf, source: io::Error },
    /// A file could not be parsed or failed validation.
    Parse { path: PathBuf, source: String },
}

impl fmt::Display for ConceptFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConceptFileError::NotFound { path } => {
                write!(f, "concept definition path not found: {}", path.display())
            }
            ConceptFileError::Io { path, source } => {
                write!(f, "could not read {}: {source}", path.display())
            }
            ConceptFileError::Parse { path, source } => {
                write!(f, "invalid concept definition {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for ConceptFileError {}

fn default_version() -> u32 {
    1
}

/// Version of the predicate vocabulary accepted in definition files
/// (the `op` tags of [`PredicateSpec`]). Bump when ops are added,
/// removed, or change meaning; existing files keep working as long as
/// they only use ops from their version. See the predicate catalog in
/// `docs/architecture/concepts.md`.
pub const PREDICATE_VOCABULARY_VERSION: u32 = 4;

/// Highest concept-definition `version` this loader understands.
/// Files declaring a newer version are rejected at parse time rather
/// than silently misinterpreted — when the format revs, older hosts
/// must fail loudly the same way `deny_unknown_fields` does for
/// unknown keys (planning 2F: versioned and migrated definitions).
pub const CONCEPT_DEFINITION_VERSION: u32 = 1;

/// The on-disk shape of one concept definition file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileDefinition {
    name: String,
    #[serde(default = "default_version")]
    version: u32,
    applies_to: Vec<String>,
    min_supporting: usize,
    #[serde(default)]
    required: Vec<PredicateSpec>,
    #[serde(default)]
    supporting: Vec<PredicateSpec>,
    #[serde(default)]
    counterevidence: Vec<PredicateSpec>,
    #[serde(default)]
    source_links: Vec<String>,
    #[serde(default)]
    assumptions: Vec<String>,
    #[serde(default)]
    relations: Vec<RelationSpec>,
}

/// Serde representation of a [`ConceptRelation`]: a `relation` tag
/// naming the [`RelationKind`] (snake_case) plus the target concept
/// name.
#[derive(Debug, Deserialize)]
struct RelationSpec {
    relation: RelationKind,
    concept: String,
}

/// Serde representation of a [`Predicate`]: an `op` tag plus payload.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum PredicateSpec {
    KindIs {
        kind: String,
    },
    LanguageContains {
        pattern: String,
    },
    NameContains {
        pattern: String,
    },
    DocContains {
        pattern: String,
    },
    SourceContains {
        pattern: String,
    },
    HasSymbolKind {
        kind: String,
    },
    InBuildStage,
    StageDependsOnAny,
    StageRequiredByAny,
    StageDependsOn {
        pattern: String,
    },
    StageRequiredBy {
        pattern: String,
    },
    Generated,
    EntryPoint,
    Calls {
        pattern: String,
    },
    CalledBy {
        pattern: String,
    },
    VariantContains {
        pattern: String,
    },
    Any {
        predicates: Vec<PredicateSpec>,
    },
    All {
        predicates: Vec<PredicateSpec>,
    },
    Not {
        predicate: Box<PredicateSpec>,
    },
    StageNameContains {
        pattern: String,
    },
    DataflowEvidence {
        analysis: String,
        #[serde(default)]
        min: Option<usize>,
    },
}

impl PredicateSpec {
    fn into_predicate(self) -> Predicate {
        match self {
            PredicateSpec::KindIs { kind } => Predicate::KindIs(kind),
            PredicateSpec::LanguageContains { pattern } => Predicate::LanguageContains(pattern),
            PredicateSpec::NameContains { pattern } => Predicate::NameContains(pattern),
            PredicateSpec::DocContains { pattern } => Predicate::DocContains(pattern),
            PredicateSpec::SourceContains { pattern } => Predicate::SourceContains(pattern),
            PredicateSpec::HasSymbolKind { kind } => Predicate::HasSymbolKind(kind),
            PredicateSpec::InBuildStage => Predicate::InBuildStage,
            PredicateSpec::StageDependsOnAny => Predicate::StageDependsOnAny,
            PredicateSpec::StageRequiredByAny => Predicate::StageRequiredByAny,
            PredicateSpec::StageDependsOn { pattern } => Predicate::StageDependsOn(pattern),
            PredicateSpec::StageRequiredBy { pattern } => Predicate::StageRequiredBy(pattern),
            PredicateSpec::Generated => Predicate::Generated,
            PredicateSpec::EntryPoint => Predicate::EntryPoint,
            PredicateSpec::Calls { pattern } => Predicate::Calls(pattern),
            PredicateSpec::CalledBy { pattern } => Predicate::CalledBy(pattern),
            PredicateSpec::VariantContains { pattern } => Predicate::VariantContains(pattern),
            PredicateSpec::Any { predicates } => Predicate::Any(
                predicates
                    .into_iter()
                    .map(PredicateSpec::into_predicate)
                    .collect(),
            ),
            PredicateSpec::All { predicates } => Predicate::All(
                predicates
                    .into_iter()
                    .map(PredicateSpec::into_predicate)
                    .collect(),
            ),
            PredicateSpec::Not { predicate } => {
                Predicate::Not(Box::new(predicate.into_predicate()))
            }
            PredicateSpec::StageNameContains { pattern } => Predicate::StageNameContains(pattern),
            PredicateSpec::DataflowEvidence { analysis, min } => Predicate::DataflowEvidence {
                analysis,
                min: min.unwrap_or(1),
            },
        }
    }
}

/// Parse one concept definition from TOML text. `origin` is a display
/// label (typically the file path) recorded in the definition's
/// assumptions for provenance.
pub fn parse_text(origin: &str, text: &str) -> Result<ConceptDefinition, ConceptFileError> {
    let file: FileDefinition = toml::from_str(text).map_err(|e| ConceptFileError::Parse {
        path: PathBuf::from(origin),
        source: e.to_string(),
    })?;
    if file.name.trim().is_empty() {
        return Err(ConceptFileError::Parse {
            path: PathBuf::from(origin),
            source: "concept name must not be empty".to_string(),
        });
    }
    if file.version > CONCEPT_DEFINITION_VERSION {
        return Err(ConceptFileError::Parse {
            path: PathBuf::from(origin),
            source: format!(
                "concept '{}' declares version {} but this Strata supports up to version {CONCEPT_DEFINITION_VERSION} — upgrade Strata or downgrade the definition",
                file.name, file.version
            ),
        });
    }
    if file.applies_to.is_empty() {
        return Err(ConceptFileError::Parse {
            path: PathBuf::from(origin),
            source: format!("concept '{}' has an empty applies_to list", file.name),
        });
    }
    let mut assumptions = file.assumptions;
    assumptions.push(format!("loaded from definition file {origin}"));
    Ok(ConceptDefinition {
        name: file.name,
        version: file.version,
        applies_to: file.applies_to,
        required: file
            .required
            .into_iter()
            .map(PredicateSpec::into_predicate)
            .collect(),
        supporting: file
            .supporting
            .into_iter()
            .map(PredicateSpec::into_predicate)
            .collect(),
        counterevidence: file
            .counterevidence
            .into_iter()
            .map(PredicateSpec::into_predicate)
            .collect(),
        min_supporting: file.min_supporting,
        source_links: file.source_links,
        assumptions,
        relations: file
            .relations
            .into_iter()
            .map(|r| ConceptRelation {
                relation: r.relation,
                concept: r.concept,
            })
            .collect(),
    })
}

/// Parse the concept definition in a single file.
pub fn parse_definition(path: &Path) -> Result<ConceptDefinition, ConceptFileError> {
    let text = fs::read_to_string(path).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            ConceptFileError::NotFound {
                path: path.to_path_buf(),
            }
        } else {
            ConceptFileError::Io {
                path: path.to_path_buf(),
                source: e,
            }
        }
    })?;
    parse_text(&path.display().to_string(), &text)
}

/// Load concept definitions from `paths`. Each path may be a `.toml`
/// file or a directory; directories contribute their direct `*.toml`
/// children in sorted order (non-recursive). The result preserves path
/// order, with each directory's files sorted by name.
pub fn load_paths(paths: &[PathBuf]) -> Result<Vec<ConceptDefinition>, ConceptFileError> {
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            let mut entries: Vec<PathBuf> = fs::read_dir(path)
                .map_err(|e| ConceptFileError::Io {
                    path: path.clone(),
                    source: e,
                })?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e == "toml")
                })
                .collect();
            entries.sort();
            files.extend(entries);
        } else if path.exists() {
            files.push(path.clone());
        } else {
            return Err(ConceptFileError::NotFound { path: path.clone() });
        }
    }
    files.iter().map(|p| parse_definition(p)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::concepts::{classify, EntityKind, EntityProfile, EntityRef, Verdict};

    const ENTRY_POINT: &str = r##"
name = "entry-point"
version = 1
applies_to = ["function"]
min_supporting = 1

[[required]]
op = "kind_is"
kind = "function"

[[supporting]]
op = "entry_point"

[[supporting]]
op = "name_contains"
pattern = "main"

[[counterevidence]]
op = "any"
predicates = [
  { op = "source_contains", pattern = "#[test]" },
]
"##;

    fn profile(name: &str) -> EntityProfile {
        EntityProfile {
            entity: EntityRef {
                kind: EntityKind::Function,
                id: format!("function:x.rs::{name}"),
                name: name.to_string(),
            },
            symbol_kinds: vec!["function".to_string()],
            ..Default::default()
        }
    }

    #[test]
    fn parses_definition_and_classifies() {
        let def = parse_text("entry-point.toml", ENTRY_POINT).unwrap();
        assert_eq!(def.name, "entry-point");
        assert_eq!(def.version, 1);
        assert_eq!(def.applies_to, vec!["function".to_string()]);
        assert_eq!(def.min_supporting, 1);
        assert_eq!(def.required.len(), 1);
        assert_eq!(def.supporting.len(), 2);
        assert_eq!(def.counterevidence.len(), 1);
        // Provenance records the origin file.
        assert!(def
            .assumptions
            .iter()
            .any(|a| a.contains("entry-point.toml")));

        let mut p = profile("main");
        p.entry_point = true;
        let cs = classify(&[def], &[p]);
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].verdict, Verdict::Match);
        assert_eq!(cs[0].concept_version, 1);
    }

    #[test]
    fn parses_variant_contains_op() {
        // 2F/F2 vocabulary v2: variant/config applicability predicate.
        let def = parse_text(
            "win-entry.toml",
            r##"
name = "win-entry"
version = 1
applies_to = ["function"]
min_supporting = 0

[[required]]
op = "variant_contains"
pattern = "platform:windows"
"##,
        )
        .unwrap();
        assert!(matches!(def.required[0], Predicate::VariantContains(_)));
    }

    #[test]
    fn parses_v3_combinator_and_stage_ops() {
        // 2F/F2 vocabulary v3: `all`/`not` combinators and direct
        // stage-name matching.
        let def = parse_text(
            "v3.toml",
            r##"
name = "v3-concept"
version = 1
applies_to = ["function"]
min_supporting = 0

[[required]]
op = "all"
predicates = [
  { op = "stage_name_contains", pattern = "test" },
  { op = "not", predicate = { op = "generated" } },
]
"##,
        )
        .unwrap();
        match &def.required[0] {
            Predicate::All(subs) => {
                assert!(matches!(subs[0], Predicate::StageNameContains(_)));
                assert!(matches!(subs[1], Predicate::Not(_)));
            }
            other => panic!("expected all, got {other:?}"),
        }
    }

    #[test]
    fn parses_v4_dataflow_evidence_op() {
        // 2F/F2 vocabulary v4: persisted data-flow finding counts.
        let def = parse_text(
            "smelly.toml",
            r##"
name = "smelly"
version = 1
applies_to = ["function"]
min_supporting = 0

[[supporting]]
op = "dataflow_evidence"
analysis = "dead_store"
min = 2

[[supporting]]
op = "dataflow_evidence"
analysis = "tainted_use"
"##,
        )
        .unwrap();
        match &def.supporting[0] {
            Predicate::DataflowEvidence { analysis, min } => {
                assert_eq!(analysis, "dead_store");
                assert_eq!(*min, 2);
            }
            other => panic!("expected dataflow_evidence, got {other:?}"),
        }
        // `min` defaults to 1.
        match &def.supporting[1] {
            Predicate::DataflowEvidence { analysis, min } => {
                assert_eq!(analysis, "tainted_use");
                assert_eq!(*min, 1);
            }
            other => panic!("expected dataflow_evidence, got {other:?}"),
        }
    }

    #[test]
    fn unsupported_definition_version_errors() {
        // 2F versioning: files declaring a version newer than
        // CONCEPT_DEFINITION_VERSION fail loudly instead of being
        // silently misread.
        let err = parse_text(
            "future.toml",
            "name = \"f\"\nversion = 99\napplies_to = [\"file\"]\nmin_supporting = 0\n",
        )
        .unwrap_err();
        assert!(matches!(err, ConceptFileError::Parse { .. }));
        assert!(err.to_string().contains("version 99"));
    }

    #[test]
    fn parses_relations() {
        let toml = r#"
name = "specialized"
version = 1
applies_to = ["function"]
min_supporting = 0

[[relations]]
relation = "requires"
concept = "base"

[[relations]]
relation = "mutually_exclusive_with"
concept = "other"
"#;
        let def = parse_text("rel.toml", toml).unwrap();
        assert_eq!(def.relations.len(), 2);
        assert_eq!(def.relations[0].relation, RelationKind::Requires);
        assert_eq!(def.relations[0].concept, "base");
        assert_eq!(
            def.relations[1].relation,
            RelationKind::MutuallyExclusiveWith
        );
        assert_eq!(def.relations[1].concept, "other");

        // Unknown relation kinds are parse errors.
        let bad = toml.replace("requires", "subsumes");
        assert!(parse_text("bad.toml", &bad).is_err());
    }

    #[test]
    fn missing_required_keys_error() {
        let err = parse_text("bad.toml", "name = \"x\"\n").unwrap_err();
        assert!(matches!(err, ConceptFileError::Parse { .. }));
        assert!(err.to_string().contains("bad.toml"));
    }

    #[test]
    fn unknown_keys_and_ops_error() {
        // Unknown top-level key.
        assert!(parse_text(
            "bad.toml",
            "name = \"x\"\napplies_to = [\"file\"]\nmin_supporting = 0\nbogus = 1\n"
        )
        .is_err());
        // Unknown predicate op.
        assert!(parse_text(
            "bad.toml",
            "name = \"x\"\napplies_to = [\"file\"]\nmin_supporting = 0\n\
             [[required]]\nop = \"not_a_predicate\"\n"
        )
        .is_err());
        // Missing predicate payload.
        assert!(parse_text(
            "bad.toml",
            "name = \"x\"\napplies_to = [\"file\"]\nmin_supporting = 0\n\
             [[required]]\nop = \"name_contains\"\n"
        )
        .is_err());
    }

    #[test]
    fn empty_applies_to_and_name_error() {
        assert!(parse_text(
            "bad.toml",
            "name = \"x\"\napplies_to = []\nmin_supporting = 0\n"
        )
        .is_err());
        assert!(parse_text(
            "bad.toml",
            "name = \"  \"\napplies_to = [\"file\"]\nmin_supporting = 0\n"
        )
        .is_err());
    }

    #[test]
    fn version_defaults_to_one() {
        let def = parse_text(
            "c.toml",
            "name = \"c\"\napplies_to = [\"file\"]\nmin_supporting = 0\n",
        )
        .unwrap();
        assert_eq!(def.version, 1);
    }

    #[test]
    fn flag_predicates_need_no_payload() {
        let def = parse_text(
            "c.toml",
            "name = \"c\"\nversion = 1\napplies_to = [\"file\"]\nmin_supporting = 0\n\
             [[required]]\nop = \"generated\"\n\
             [[supporting]]\nop = \"stage_depends_on_any\"\n",
        )
        .unwrap();
        assert_eq!(def.required.len(), 1);
        assert_eq!(def.supporting.len(), 1);
    }

    #[test]
    fn load_paths_reads_directory_of_toml_files() {
        let dir = std::env::temp_dir().join(format!("strata-concept-file-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("b.toml"),
            "name = \"b\"\napplies_to=[\"file\"]\nmin_supporting=0\n",
        )
        .unwrap();
        fs::write(
            dir.join("a.toml"),
            "name = \"a\"\napplies_to=[\"file\"]\nmin_supporting=0\n",
        )
        .unwrap();
        fs::write(dir.join("ignored.txt"), "not toml").unwrap();

        let defs = load_paths(std::slice::from_ref(&dir)).unwrap();
        assert_eq!(defs.len(), 2);
        // Sorted by file name: a.toml before b.toml.
        assert_eq!(defs[0].name, "a");
        assert_eq!(defs[1].name, "b");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_paths_missing_path_errors() {
        let missing = PathBuf::from("/definitely/not/here.toml");
        assert!(matches!(
            load_paths(&[missing]),
            Err(ConceptFileError::NotFound { .. })
        ));
    }
}
