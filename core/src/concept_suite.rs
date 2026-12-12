//! Per-concept test suites (roadmap 2F/F3;
//! `docs/architecture/concepts.md` "Concept testing").
//!
//! Each suite is a TOML file naming a concept and listing labeled
//! cases — positive, negative, ambiguous, and counterexample
//! profiles with the verdict they should produce:
//!
//! ```toml
//! concept = "data-transformer"
//! version = 3
//!
//! [[cases]]
//! name = "transform_records parses stdin and prints output"
//! expect = "match"
//! entity_kind = "function"
//! entity_name = "transform_records"
//! language = "Rust"
//! source = "let v = serde_json::from_str(line).unwrap(); println!(\"{}\", out);"
//! symbol_kinds = ["function"]
//! stages = ["build"]
//! called_by = ["main"]
//! ```
//!
//! Case fields map onto [`EntityProfile`]: `entity_kind`
//! (`file`/`function`/`module`/`class`/other), `entity_name`,
//! `language`, `doc`, `source`, `symbol_kinds`, `stages`,
//! `depends_on`, `required_by`, `generated`, `entry_point`, `calls`,
//! `called_by`, `dataflow` (fact-family name -> finding count, for
//! `dataflow_evidence` predicates). `expect` is one of `match`,
//! `candidate`,
//! `rejected`, or `unclassified` (the entity kind is outside the
//! concept's `applies_to`, so `evaluate` returns `None`).
//!
//! Suites are data, not code: they run against whatever definition
//! set the caller supplies (builtins plus `--definitions` files), so
//! the same suite validates file-defined concepts. `version`, when
//! present, is checked against the loaded definition's version and
//! reported in the suite report — it does not fail cases by itself.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::concept_file::ConceptFileError;
use crate::concepts::{
    builtin_definitions, evaluate, ConceptDefinition, EntityKind, EntityProfile, EntityRef, Verdict,
};

/// Errors produced while loading or running concept suites. Reuses
/// [`ConceptFileError`] for filesystem/parse failures.
#[derive(Debug)]
pub enum SuiteError {
    /// Filesystem or TOML parse failure.
    File(ConceptFileError),
    /// The suite file's top level is not a suite table.
    Parse { path: PathBuf, source: String },
}

impl std::fmt::Display for SuiteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SuiteError::File(e) => write!(f, "{e}"),
            SuiteError::Parse { path, source } => {
                write!(f, "invalid concept suite {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for SuiteError {}

impl From<ConceptFileError> for SuiteError {
    fn from(e: ConceptFileError) -> Self {
        SuiteError::File(e)
    }
}

/// The verdict a case expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Expect {
    /// `Verdict::Match`.
    Match,
    /// `Verdict::Candidate`.
    Candidate,
    /// `Verdict::Rejected`.
    Rejected,
    /// Entity kind outside `applies_to`; `evaluate` returns `None`.
    Unclassified,
}

impl Expect {
    fn matches(self, actual: Option<Verdict>) -> bool {
        matches!(
            (self, actual),
            (Expect::Match, Some(Verdict::Match))
                | (Expect::Candidate, Some(Verdict::Candidate))
                | (Expect::Rejected, Some(Verdict::Rejected))
                | (Expect::Unclassified, None)
        )
    }
}

/// One labeled test case.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConceptCase {
    /// Human-readable case name (required, used in reports).
    pub name: String,
    /// Expected verdict.
    pub expect: Expect,
    /// Entity kind; defaults to `function`.
    #[serde(default = "default_kind")]
    pub entity_kind: String,
    /// Display name; defaults to the case name.
    #[serde(default)]
    pub entity_name: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub doc: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub symbol_kinds: Vec<String>,
    #[serde(default)]
    pub stages: Vec<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub required_by: Vec<String>,
    #[serde(default)]
    pub generated: bool,
    #[serde(default)]
    pub entry_point: bool,
    #[serde(default)]
    pub calls: Vec<String>,
    #[serde(default)]
    pub called_by: Vec<String>,
    /// Data-flow finding counts by fact family (`dead_store`,
    /// `unused_variable`, `unreachable_block`, `dead_branch`,
    /// `tainted_use`) for `dataflow_evidence` predicates.
    #[serde(default)]
    pub dataflow: BTreeMap<String, usize>,
}

fn default_kind() -> String {
    "function".to_string()
}

/// A parsed suite file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConceptSuite {
    /// Name of the concept under test; must exist in the definition
    /// set the suite runs against.
    pub concept: String,
    /// Expected definition version (reported, not enforced).
    #[serde(default)]
    pub version: Option<u32>,
    #[serde(default)]
    pub cases: Vec<ConceptCase>,
}

/// Build the [`EntityProfile`] a case describes.
fn case_profile(case: &ConceptCase) -> EntityProfile {
    let kind = match case.entity_kind.as_str() {
        "file" => EntityKind::File,
        "function" => EntityKind::Function,
        "module" => EntityKind::Module,
        "class" => EntityKind::Class,
        other => EntityKind::Other(other.to_string()),
    };
    let name = case
        .entity_name
        .clone()
        .unwrap_or_else(|| case.name.clone());
    EntityProfile {
        entity: EntityRef {
            kind,
            id: format!("{}:{}", case.entity_kind, name),
            name,
        },
        language: case.language.clone(),
        doc: case.doc.clone(),
        source: case.source.clone(),
        symbol_kinds: case.symbol_kinds.clone(),
        stages: case.stages.clone(),
        depends_on: case.depends_on.clone(),
        required_by: case.required_by.clone(),
        generated: case.generated,
        entry_point: case.entry_point,
        calls: case.calls.clone(),
        called_by: case.called_by.clone(),
        variant: None,
        location: None,
        dataflow: case.dataflow.clone(),
    }
}

/// Load one suite file.
pub fn load_suite(path: &Path) -> Result<ConceptSuite, SuiteError> {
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
    toml::from_str(&text).map_err(|e| SuiteError::Parse {
        path: path.to_path_buf(),
        source: e.to_string(),
    })
}

/// Load suites from a `.toml` file or a directory of direct `*.toml`
/// children (sorted), mirroring `concept_file::load_paths`.
pub fn load_suites(path: &Path) -> Result<Vec<ConceptSuite>, SuiteError> {
    if path.is_file() {
        return Ok(vec![load_suite(path)?]);
    }
    if !path.is_dir() {
        return Err(SuiteError::File(ConceptFileError::NotFound {
            path: path.to_path_buf(),
        }));
    }
    let mut files: Vec<PathBuf> = fs::read_dir(path)
        .map_err(|e| ConceptFileError::Io {
            path: path.to_path_buf(),
            source: e,
        })?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "toml") && p.is_file())
        .collect();
    files.sort();
    files.iter().map(|p| load_suite(p)).collect()
}

/// The outcome of one case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CaseResult {
    pub case: String,
    pub expected: Expect,
    /// The verdict actually produced (`None` = unclassified).
    pub actual: Option<Verdict>,
    pub passed: bool,
}

/// The outcome of one suite.
#[derive(Debug, Serialize)]
pub struct SuiteReport {
    pub concept: String,
    /// Definition version the suite ran against, if found.
    pub definition_version: Option<u32>,
    /// Suite-declared expected version, if any.
    pub expected_version: Option<u32>,
    /// `None` when no definition named `concept` was supplied.
    pub results: Option<Vec<CaseResult>>,
}

impl SuiteReport {
    pub fn passed(&self) -> bool {
        self.results
            .as_ref()
            .is_some_and(|rs| rs.iter().all(|r| r.passed))
    }
    pub fn failed(&self) -> usize {
        self.results
            .as_ref()
            .map(|rs| rs.iter().filter(|r| !r.passed).count())
            .unwrap_or(0)
    }
}

/// Run a suite against a definition set (builtins + file-defined
/// concepts). A suite naming an unknown concept yields a report with
/// `results: None` and no cases — surfaced as a failure by callers.
pub fn run_suite(suite: &ConceptSuite, defs: &[ConceptDefinition]) -> SuiteReport {
    let Some(def) = defs.iter().find(|d| d.name == suite.concept) else {
        return SuiteReport {
            concept: suite.concept.clone(),
            definition_version: None,
            expected_version: suite.version,
            results: None,
        };
    };
    let results = suite
        .cases
        .iter()
        .map(|case| {
            let profile = case_profile(case);
            let actual = evaluate(def, &profile).map(|c| c.verdict);
            CaseResult {
                case: case.name.clone(),
                expected: case.expect,
                actual,
                passed: case.expect.matches(actual),
            }
        })
        .collect();
    SuiteReport {
        concept: suite.concept.clone(),
        definition_version: Some(def.version),
        expected_version: suite.version,
        results: Some(results),
    }
}

/// Convenience: run all suites in `dir` against builtins plus any
/// file definitions loaded via [`crate::concept_file::load_paths`].
pub fn run_builtin_suites(dir: &Path) -> Result<Vec<SuiteReport>, SuiteError> {
    let suites = load_suites(dir)?;
    let mut defs = builtin_definitions();
    // File-defined concepts alongside builtins when a sibling
    // `concepts/` directory exists — keeps suite fixtures self-contained.
    let concepts_dir = dir.join("concepts");
    if concepts_dir.is_dir() {
        if let Ok(extra) = crate::concept_file::load_paths(&[concepts_dir]) {
            defs.extend(extra);
        }
    }
    Ok(suites.iter().map(|s| run_suite(s, &defs)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn suite_toml() -> &'static str {
        r##"
concept = "data-transformer"
version = 3

[[cases]]
name = "positive transform"
expect = "match"
entity_name = "transform_records"
source = "serde_json::from_str(line); println!(\"{}\", out);"
symbol_kinds = ["function"]
stages = ["build"]
called_by = ["main"]

[[cases]]
name = "negative unrelated"
expect = "rejected"
entity_name = "compute_hash"
source = "let h = sha256(input);"
symbol_kinds = ["function"]

[[cases]]
name = "ambiguous weak evidence"
expect = "candidate"
entity_name = "convert_config"
source = "let x = input_value;"
symbol_kinds = ["function"]

[[cases]]
name = "counterexample test code"
expect = "rejected"
entity_name = "transform_data"
source = "#[test] fn t() { transform_data(x); }"
symbol_kinds = ["function"]

[[cases]]
name = "unclassified kind"
expect = "unclassified"
entity_kind = "module"
entity_name = "transformers"
"##
    }

    #[test]
    fn parses_and_runs_suite() {
        let dir = std::env::temp_dir().join(format!("strata-suite-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("data-transformer.toml");
        fs::write(&path, suite_toml()).unwrap();

        let suites = load_suites(&dir).unwrap();
        assert_eq!(suites.len(), 1);
        assert_eq!(suites[0].concept, "data-transformer");
        assert_eq!(suites[0].cases.len(), 5);

        let defs = builtin_definitions();
        let report = run_suite(&suites[0], &defs);
        assert_eq!(report.definition_version, Some(3));
        assert!(report.passed(), "failures: {:?}", report.results);
        assert_eq!(report.failed(), 0);
    }

    #[test]
    fn unknown_concept_reports_no_results() {
        let suite: ConceptSuite = toml::from_str(
            r#"concept = "nonexistent"
[[cases]]
name = "x"
expect = "match"
"#,
        )
        .unwrap();
        let report = run_suite(&suite, &builtin_definitions());
        assert!(report.results.is_none());
        assert!(!report.passed());
    }

    #[test]
    fn unknown_keys_are_rejected() {
        let dir = std::env::temp_dir().join(format!("strata-suite-bad-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("bad.toml"), "concept = \"x\"\nbogus_key = 1\n").unwrap();
        assert!(load_suites(&dir).is_err());
    }
}
