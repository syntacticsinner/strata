//! Corpus manifest format and validation (roadmap 2H/H1).
//!
//! A corpus manifest (`corpus.toml` or any `.toml` file) declares the
//! real-world projects Strata is evaluated against: pinned revisions,
//! licenses, languages, build systems, exclusions, expected
//! capabilities, known limitations, and optional baseline metrics.
//! [`CorpusManifest::load`] parses the file and [`CorpusManifest::validate`]
//! reports structural problems without failing — manifests may list
//! candidate entries that are not yet runnable.
//!
//! Manifests never vendor repositories; entries point at external
//! `repo` URLs (or local `path`s) with a pinned `revision`.

use std::fmt;
use std::path::Path;

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::{Deserialize, Serialize};

/// Manifest format version understood by this parser.
pub const MANIFEST_VERSION: u32 = 1;

/// A single corpus entry.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct CorpusEntry {
    /// Display name (`ripgrep`, `postgres-src`).
    pub project: String,
    /// Remote repository URL (`https://`, `git@`) or `file:` path.
    /// Mutually exclusive with `path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// Local filesystem path to an already-checked-out project.
    /// Mutually exclusive with `repo`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Pinned revision: commit SHA, tag, or branch name. Required
    /// when `repo` is set so runs are reproducible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    /// SPDX license identifier or expression, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Languages present (free-form tags: `rust`, `go`, `c`, `python`,
    /// `javascript`, `typescript`, `cpp`).
    #[serde(default)]
    pub languages: Vec<String>,
    /// Build systems present (`cargo`, `go`, `cmake`, `make`,
    /// `meson`, `npm`, ...).
    #[serde(default)]
    pub build_systems: Vec<String>,
    /// Subdirectory within the repository containing the project
    /// (workspace members, monorepo packages).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subdir: Option<String>,
    /// Path glob-ish prefixes excluded from scans and metrics
    /// (`tests/fixtures`, `vendor/`, `node_modules/`).
    #[serde(default)]
    pub exclusions: Vec<String>,
    /// Capabilities the project is expected to exercise, matching
    /// `strata passes` names or families (`callgraph.rust`,
    /// `dataflow.*`, `entities`, `deps`, ...).
    #[serde(default)]
    pub expected_capabilities: Vec<String>,
    /// Known limitations or unsupported constructs for this project.
    #[serde(default)]
    pub known_limitations: Vec<String>,
    /// `false` marks a candidate entry that is declared but not part
    /// of pilot runs.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Recorded baseline metrics from the last pilot run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<CorpusBaseline>,
}

fn default_true() -> bool {
    true
}

/// Baseline metrics recorded by a corpus run (roadmap 2H/H3).
///
/// Fields are optional: a run may record only what it measured.
/// `runtime_ms`/`memory_bytes` are wall-clock/resource observations,
/// not correctness signals.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct CorpusBaseline {
    /// Source files scanned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<u64>,
    /// Symbols extracted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbols: Option<u64>,
    /// Call edges recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_edges: Option<u64>,
    /// Resolved (non-unresolved) call edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_call_edges: Option<u64>,
    /// Facts stored, when `--db` was used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<u64>,
    /// Wall-clock runtime of the run in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_ms: Option<u64>,
    /// Peak memory usage in bytes, when measurable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_bytes: Option<u64>,
    /// ISO-8601 date the baseline was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recorded_at: Option<String>,
}

/// A parsed corpus manifest.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct CorpusManifest {
    /// Manifest format version; must equal [`MANIFEST_VERSION`].
    pub version: u32,
    /// Corpus entries.
    #[serde(default)]
    pub entries: Vec<CorpusEntry>,
}

/// Errors parsing a corpus manifest.
#[derive(Debug)]
pub enum CorpusError {
    /// TOML syntax error.
    Parse(toml::de::Error),
    /// Unsupported `version` field.
    Version(u32),
}

impl fmt::Display for CorpusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CorpusError::Parse(e) => write!(f, "invalid corpus manifest: {e}"),
            CorpusError::Version(v) => {
                write!(
                    f,
                    "unsupported corpus manifest version {v} (expected {MANIFEST_VERSION})"
                )
            }
        }
    }
}

impl std::error::Error for CorpusError {}

impl From<toml::de::Error> for CorpusError {
    fn from(e: toml::de::Error) -> Self {
        CorpusError::Parse(e)
    }
}

impl CorpusManifest {
    /// Parse a manifest from TOML text.
    pub fn parse(text: &str) -> Result<Self, CorpusError> {
        let manifest: CorpusManifest = toml::from_str(text)?;
        if manifest.version != MANIFEST_VERSION {
            return Err(CorpusError::Version(manifest.version));
        }
        Ok(manifest)
    }

    /// Load a manifest from a `.toml` file.
    pub fn load(path: &Path) -> std::io::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Self::parse(&text)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))
    }

    /// Structural validation problems, as human-readable strings.
    /// Empty means the manifest is well-formed; warnings do not
    /// prevent loading.
    pub fn validate(&self) -> Vec<String> {
        let mut problems = Vec::new();
        let mut names = std::collections::BTreeSet::new();
        for (i, e) in self.entries.iter().enumerate() {
            let label = format!("entry {} ({})", i + 1, e.project);
            if e.project.trim().is_empty() {
                problems.push(format!("{label}: empty project name"));
            }
            if !names.insert(e.project.clone()) {
                problems.push(format!("{label}: duplicate project name"));
            }
            match (&e.repo, &e.path) {
                (Some(_), Some(_)) => problems.push(format!("{label}: sets both repo and path")),
                (None, None) => problems.push(format!("{label}: sets neither repo nor path")),
                _ => {}
            }
            // Disabled candidates may be declared before a revision is
            // pinned; enabled repo entries must be reproducible.
            if e.enabled
                && e.repo.is_some()
                && e.revision.as_deref().unwrap_or("").trim().is_empty()
            {
                problems.push(format!(
                    "{label}: repo entries must pin a revision for reproducibility"
                ));
            }
            // Disabled candidate entries may be declared before their
            // language coverage is known.
            if e.enabled && e.languages.is_empty() {
                problems.push(format!("{label}: no languages declared"));
            }
        }
        problems
    }

    /// Entries eligible for pilot runs (`enabled = true`).
    pub fn enabled(&self) -> impl Iterator<Item = &CorpusEntry> {
        self.entries.iter().filter(|e| e.enabled)
    }
}

impl CorpusEntry {
    /// Gitignore matcher for `exclusions`, rooted at `root` so the
    /// patterns apply to the entry's scan root. Malformed patterns are
    /// skipped rather than failing the run.
    pub fn excludes_matcher(&self, root: &Path) -> Gitignore {
        let mut builder = GitignoreBuilder::new(root);
        for pat in &self.exclusions {
            let _ = builder.add_line(None, pat);
        }
        builder.build().unwrap_or_else(|_| Gitignore::empty())
    }

    /// Filesystem-safe slug for checkout directories and baseline
    /// files (`Visual Studio Code` -> `visual-studio-code`).
    pub fn slug(&self) -> String {
        let mut slug = String::new();
        let mut dash = false;
        for ch in self.project.chars() {
            if ch.is_ascii_alphanumeric() {
                if dash && !slug.is_empty() {
                    slug.push('-');
                }
                dash = false;
                slug.push(ch.to_ascii_lowercase());
            } else {
                dash = true;
            }
        }
        if slug.is_empty() {
            "entry".to_string()
        } else {
            slug
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
version = 1

[[entries]]
project = "ripgrep"
repo = "https://github.com/BurntSushi/ripgrep"
revision = "14.1.0"
license = "MIT OR Unlicense"
languages = ["rust"]
build_systems = ["cargo"]
expected_capabilities = ["callgraph.rust", "dataflow.*"]
known_limitations = ["macro-heavy crates under-resolved"]

[[entries]]
project = "candidate"
path = "../somewhere"
enabled = false
"#;

    #[test]
    fn parses_and_validates_sample() {
        let m = CorpusManifest::parse(SAMPLE).unwrap();
        assert_eq!(m.entries.len(), 2);
        assert_eq!(m.enabled().count(), 1);
        assert_eq!(m.entries[0].revision.as_deref(), Some("14.1.0"));
        assert!(m.validate().is_empty());
    }

    #[test]
    fn rejects_unpinned_repo() {
        let text = r#"
version = 1
[[entries]]
project = "x"
repo = "https://example.com/x.git"
"#;
        let m = CorpusManifest::parse(text).unwrap();
        assert!(m.validate().iter().any(|p| p.contains("revision")));
    }

    #[test]
    fn slug_sanitizes_project_names() {
        let e = CorpusEntry {
            project: "Visual Studio Code".to_string(),
            repo: None,
            path: None,
            revision: None,
            license: None,
            languages: vec![],
            build_systems: vec![],
            subdir: None,
            exclusions: vec![],
            expected_capabilities: vec![],
            known_limitations: vec![],
            enabled: true,
            baseline: None,
        };
        assert_eq!(e.slug(), "visual-studio-code");
    }

    #[test]
    fn excludes_matcher_filters_scan() {
        let e = CorpusEntry {
            project: "x".to_string(),
            repo: None,
            path: None,
            revision: None,
            license: None,
            languages: vec![],
            build_systems: vec![],
            subdir: None,
            exclusions: vec!["deps/".to_string(), "**/test/**".to_string()],
            expected_capabilities: vec![],
            known_limitations: vec![],
            enabled: true,
            baseline: None,
        };
        let m = e.excludes_matcher(Path::new("/root"));
        assert!(m
            .matched_path_or_any_parents("deps/foo.c", false)
            .is_ignore());
        assert!(m
            .matched_path_or_any_parents("src/test/x.c", false)
            .is_ignore());
        assert!(m.matched_path_or_any_parents("src/main.c", false).is_none());
    }

    #[test]
    fn rejects_bad_version_and_syntax() {
        assert!(matches!(
            CorpusManifest::parse("version = 2\n"),
            Err(CorpusError::Version(2))
        ));
        assert!(CorpusManifest::parse("version = [").is_err());
    }
}
