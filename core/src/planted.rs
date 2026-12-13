//! Planted-bug expectation manifests for the evaluation harness
//! (capability catalog X36 — `docs/planning/capability-extensions.md`).
//!
//! A manifest lists defects deliberately injected into fixture
//! sources; `strata eval` runs the named data-flow analysis over each
//! file and checks that a fact of the expected type whose JSON payload
//! contains `contains` was produced. Recall per analysis/family is the
//! signal — precision needs external ground truth and is out of scope
//! for this slice.
//!
//! Manifest format (`expect.toml`):
//!
//! ```toml
//! [[expect]]
//! file = "rust/dead-store.rs"
//! analysis = "dead-stores"
//! fact = "dead_store"
//! contains = "stale"
//! ```
//!
//! `file` resolves relative to `--root` (default: the manifest's
//! directory). `analysis` must be a `core::dataflow::ANALYSES` name.
//! `contains` is a substring match against the stored fact payload
//! JSON, so it can target any field (`variable`, `function`, `name`,
//! ...). Multiple expectations may share a file; each distinct
//! `(file, analysis)` pair is analyzed once.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// One planted-bug expectation.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Expectation {
    /// Source file containing the planted defect, relative to the
    /// eval root.
    pub file: String,
    /// `core::dataflow::ANALYSES` name producing the expected fact.
    pub analysis: String,
    /// Fact type discriminator expected in the store (e.g.
    /// `dead_store`).
    pub fact: String,
    /// Substring that must appear in the fact payload JSON.
    pub contains: String,
}

/// Parsed expectation manifest (`[[expect]]` array).
#[derive(Debug, Default, Deserialize)]
pub struct ExpectationManifest {
    /// All expectations, in manifest order.
    #[serde(default)]
    pub expect: Vec<Expectation>,
}

/// Load and parse an expectation manifest.
pub fn load(path: &Path) -> Result<ExpectationManifest, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    toml::from_str(&text).map_err(|e| format!("invalid expectation manifest: {e}"))
}

/// Validate expectations against `root`: files must exist and
/// analyses must be known `ANALYSES` names. Returns human-readable
/// problems (empty = valid).
pub fn validate(manifest: &ExpectationManifest, root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for (i, e) in manifest.expect.iter().enumerate() {
        let label = format!("expect[{i}] ({} / {})", e.file, e.analysis);
        if e.file.is_empty() || e.fact.is_empty() || e.contains.is_empty() {
            problems.push(format!("{label}: file/fact/contains must be non-empty"));
        }
        if !crate::dataflow::ANALYSES.contains(&e.analysis.as_str()) {
            problems.push(format!(
                "{label}: unknown analysis '{}'; expected one of: {}",
                e.analysis,
                crate::dataflow::ANALYSES.join("|")
            ));
        }
        let file_path: PathBuf = root.join(&e.file);
        if !file_path.is_file() {
            problems.push(format!("{label}: no such file {}", file_path.display()));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_expect_array() {
        let m: ExpectationManifest = toml::from_str(
            r#"
[[expect]]
file = "a.rs"
analysis = "dead-stores"
fact = "dead_store"
contains = "x"

[[expect]]
file = "b.py"
analysis = "unused-variables"
fact = "unused_variable"
contains = "y"
"#,
        )
        .unwrap();
        assert_eq!(m.expect.len(), 2);
        assert_eq!(m.expect[0].analysis, "dead-stores");
        assert_eq!(m.expect[1].fact, "unused_variable");
    }

    #[test]
    fn validate_flags_missing_file_and_bad_analysis() {
        let m: ExpectationManifest = toml::from_str(
            r#"
[[expect]]
file = "nope.rs"
analysis = "not-an-analysis"
fact = "dead_store"
contains = "x"
"#,
        )
        .unwrap();
        let problems = validate(&m, Path::new("/nonexistent"));
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("unknown analysis"));
        assert!(problems[1].contains("no such file"));
    }
}
