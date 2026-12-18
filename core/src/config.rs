//! Per-project configuration file (`strata.toml`).
//!
//! Strata discovers an optional `strata.toml` by walking up from the scan
//! root (see [`ProjectConfig::discover`]) and applies it to file selection
//! ([`ProjectConfig::scan_extra_excludes`]), analysis defaults
//! ([`ProjectConfig::analysis_default_variant`]), and engine selection
//! ([`ProjectConfig::engine_enabled`]). The format and precedence
//! rules are documented in `docs/decisions/per-project-config-file.md`.
//!
//! # Discovery
//!
//! The nearest ancestor directory containing `strata.toml` wins. The search
//! stops after checking a directory that contains a VCS marker (`.git`,
//! `.hg`, or `.svn` — a `.git` *file* counts, covering worktrees), so a
//! config above the repository root is never picked up. A `root = true`
//! key is accepted for forward compatibility; with nearest-wins discovery
//! it currently has no additional effect.
//!
//! # Nested configs
//!
//! When a scan is driven by [`ProjectConfig::scan_options`], the scanner
//! additionally discovers `strata.toml` files inside the scanned tree
//! and applies their `[scan]` settings per subtree (see
//! [`crate::scan::ScanOptions::nested_configs`] and
//! `docs/decisions/nested-strata-config.md`). `[analysis]` and `root`
//! have no per-directory meaning and are ignored in nested files.
//!
//! # User-global defaults
//!
//! [`ProjectConfig::load_global`] loads an optional user-global
//! `strata.toml` (`$STRATA_CONFIG`, else `$XDG_CONFIG_HOME/strata/` or
//! `~/.config/strata/`). [`ProjectConfig::discover`] layers it beneath
//! the project config: `analysis.enabled` and `analysis.default_variant`
//! act as defaults the project file overrides, while `scan.*` and `root`
//! are project-only and produce warnings when set globally. When only a
//! global config exists, discovery still returns a config so engine
//! gating and provenance apply.
//!
//! # Robustness
//!
//! Unknown keys produce warnings (forward compatibility) rather than
//! errors. Type errors on known keys and unsupported `schema_version`
//! values are hard errors. Exclusion patterns use gitignore syntax and are
//! compiled into an [`ignore::gitignore::Gitignore`] matcher rooted at the
//! config file's directory, so `!` negation and directory-only patterns
//! behave as they do for git. As with git itself, a file cannot be
//! re-included when its parent directory is excluded, because excluded
//! directories are never descended into.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::Serialize;

use crate::variant::Variant;

/// Name of the per-project configuration file.
pub const CONFIG_FILE_NAME: &str = "strata.toml";

/// The only `schema_version` this build understands.
const SUPPORTED_SCHEMA_VERSION: u64 = 1;

/// Engine families valid in `[analysis] enabled`. `dataflow.<name>`
/// entries (one per [`crate::dataflow::ANALYSES`]) select individual
/// data-flow analyses.
const KNOWN_ENGINES: &[&str] = &[
    "versions",
    "deps",
    "dataflow",
    "callgraph",
    "concepts",
    "entities",
    "diff",
    "build-model",
];

/// Errors loading or parsing a `strata.toml`.
#[derive(Debug)]
pub enum ConfigError {
    /// Filesystem failure while reading the config or walking ancestors.
    Io(io::Error),
    /// The file is not valid TOML or does not match the v1 schema.
    Parse(String),
    /// `schema_version` is newer than this build supports.
    UnsupportedVersion(u64),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Io(e) => write!(f, "{e}"),
            ConfigError::Parse(msg) => write!(f, "invalid {CONFIG_FILE_NAME}: {msg}"),
            ConfigError::UnsupportedVersion(v) => write!(
                f,
                "unsupported {CONFIG_FILE_NAME} schema_version {v} (max supported: {SUPPORTED_SCHEMA_VERSION})"
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

/// A parsed `strata.toml` plus its compiled exclusion matcher.
#[derive(Debug, Serialize)]
pub struct ProjectConfig {
    /// Absolute path to the `strata.toml` file.
    pub path: PathBuf,
    /// Directory containing the config file; exclusion patterns are
    /// relative to it.
    pub root: PathBuf,
    /// Declared `schema_version` (defaults to 1 when absent).
    pub schema_version: u64,
    /// Value of the optional `root` boundary marker.
    pub root_marker: bool,
    /// `[scan] extra_excludes` patterns, verbatim.
    pub scan_extra_excludes: Vec<String>,
    /// `[scan] include_generated` (default `true`): when `false`, files
    /// detected as generated are excluded from the scan entirely.
    pub scan_include_generated: bool,
    /// Whether `scan.include_generated` was explicitly set in the file
    /// (used by nested-config discovery: only explicit settings override
    /// an ancestor's value).
    pub(crate) scan_include_generated_set: bool,
    /// `[scan] generated_dirs` patterns, verbatim: gitignore-style globs
    /// marking matching files as generated.
    pub scan_generated_dirs: Vec<String>,
    /// `[concepts] paths` entries, verbatim: directories (or files)
    /// containing project-local concept definition files, relative to
    /// the config's directory unless absolute. Project configs only.
    pub concept_paths: Vec<String>,
    /// `[concepts] disable` entries, verbatim: names of built-in
    /// concept definitions to exclude from classification. Disabling a
    /// builtin also frees its name — a project-local definition file
    /// may then redefine it (the "builtin override" path). Project
    /// configs only.
    pub concept_disable: Vec<String>,
    /// `[analysis] default_variant`, already validated.
    pub analysis_default_variant: Option<Variant>,
    /// `[analysis] enabled` engine whitelist, verbatim. `None` means all
    /// engines are enabled; `Some` restricts commands to the listed
    /// engines (see [`ProjectConfig::engine_enabled`]).
    pub analysis_enabled: Option<Vec<String>>,
    /// `[[suppress]]` finding-suppression rules (capability X28 —
    /// `docs/decisions/finding-suppressions.md`). Project configs only.
    #[serde(skip)]
    pub suppress: Vec<crate::suppress::Suppression>,
    /// Non-fatal problems (unknown keys, etc.) found while parsing.
    pub warnings: Vec<String>,
    /// `(path, fingerprint)` of the user-global `strata.toml` whose
    /// defaults were applied, when one was found.
    pub global_source: Option<(PathBuf, u64)>,
    /// Compiled gitignore matcher for `scan_extra_excludes`.
    #[serde(skip)]
    matcher: Gitignore,
    /// Compiled gitignore matcher for `scan_generated_dirs`.
    #[serde(skip)]
    generated_matcher: Gitignore,
    /// FNV-1a 64-bit fingerprint of the file contents, for provenance.
    #[serde(skip)]
    fingerprint: u64,
}

impl ProjectConfig {
    /// Discover the effective config for `start`: the nearest project
    /// `strata.toml` layered over the user-global defaults (see module
    /// docs). Returns `Ok(None)` when neither exists.
    pub fn discover(start: &Path) -> Result<Option<ProjectConfig>, ConfigError> {
        let global = Self::load_global()?;
        Self::discover_with_global(start, global.as_ref())
    }

    /// [`ProjectConfig::discover`] with an explicit global config, for
    /// tests and embedders that resolve the global file themselves.
    pub fn discover_with_global(
        start: &Path,
        global: Option<&ProjectConfig>,
    ) -> Result<Option<ProjectConfig>, ConfigError> {
        let mut dir = start.canonicalize().map_err(ConfigError::Io)?;
        if dir.is_file() {
            dir = dir.parent().map(Path::to_path_buf).unwrap_or(dir);
        }
        loop {
            let candidate = dir.join(CONFIG_FILE_NAME);
            if candidate.is_file() {
                let mut cfg = Self::load(&candidate)?;
                cfg.apply_global(global);
                return Ok(Some(cfg));
            }
            if is_vcs_root(&dir) {
                return Ok(global.map(|g| g.as_project_default(&dir)));
            }
            match dir.parent() {
                Some(parent) => dir = parent.to_path_buf(),
                None => return Ok(global.map(|g| g.as_project_default(&dir))),
            }
        }
    }

    /// Path of the user-global config file, when the environment defines
    /// one: `$STRATA_CONFIG` (explicit file path), else
    /// `$XDG_CONFIG_HOME/strata/strata.toml`, else
    /// `~/.config/strata/strata.toml`.
    pub fn global_config_path() -> Option<PathBuf> {
        if let Ok(p) = std::env::var("STRATA_CONFIG") {
            let p = PathBuf::from(p);
            return p.is_file().then_some(p);
        }
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        let path = base.join("strata").join(CONFIG_FILE_NAME);
        path.is_file().then_some(path)
    }

    /// Load the user-global `strata.toml`, if present. The file uses the
    /// same schema; project-only sections are reported as warnings when
    /// the global config is applied (see [`ProjectConfig::apply_global`]).
    pub fn load_global() -> Result<Option<ProjectConfig>, ConfigError> {
        match Self::global_config_path() {
            Some(path) => Self::load(&path).map(Some),
            None => Ok(None),
        }
    }

    /// Load and validate a specific `strata.toml` file.
    pub fn load(path: &Path) -> Result<ProjectConfig, ConfigError> {
        let bytes = fs::read(path).map_err(ConfigError::Io)?;
        let fingerprint = fnv1a64(&bytes);
        let text = String::from_utf8(bytes)
            .map_err(|_| ConfigError::Parse(format!("{}: not valid UTF-8", path.display())))?;
        let value: toml::Value = toml::from_str(&text)
            .map_err(|e| ConfigError::Parse(format!("{}: {e}", path.display())))?;
        let table = value.as_table().ok_or_else(|| {
            ConfigError::Parse(format!("{}: top level must be a table", path.display()))
        })?;

        let mut warnings = Vec::new();
        for key in table.keys() {
            if !matches!(
                key.as_str(),
                "schema_version" | "root" | "scan" | "analysis" | "concepts" | "suppress"
            ) {
                warnings.push(format!("unknown key '{key}' (ignored)"));
            }
        }

        let schema_version = match table.get("schema_version") {
            None => 1,
            Some(v) => v
                .as_integer()
                .map(|n| n.max(0) as u64)
                .ok_or_else(|| ConfigError::Parse("schema_version must be an integer".into()))?,
        };
        if schema_version > SUPPORTED_SCHEMA_VERSION {
            return Err(ConfigError::UnsupportedVersion(schema_version));
        }

        let root_marker = match table.get("root") {
            None => false,
            Some(v) => v
                .as_bool()
                .ok_or_else(|| ConfigError::Parse("root must be a boolean".into()))?,
        };

        let mut scan_extra_excludes = Vec::new();
        let mut scan_generated_dirs = Vec::new();
        let mut scan_include_generated = true;
        let mut scan_include_generated_set = false;
        if let Some(scan) = table.get("scan") {
            let scan = scan
                .as_table()
                .ok_or_else(|| ConfigError::Parse("[scan] must be a table".into()))?;
            for key in scan.keys() {
                if !matches!(
                    key.as_str(),
                    "extra_excludes" | "include_generated" | "generated_dirs"
                ) {
                    warnings.push(format!("unknown [scan] key '{key}' (ignored)"));
                }
            }
            if let Some(v) = scan.get("extra_excludes") {
                let arr = v.as_array().ok_or_else(|| {
                    ConfigError::Parse("scan.extra_excludes must be an array".into())
                })?;
                for item in arr {
                    scan_extra_excludes.push(
                        item.as_str()
                            .ok_or_else(|| {
                                ConfigError::Parse(
                                    "scan.extra_excludes entries must be strings".into(),
                                )
                            })?
                            .to_string(),
                    );
                }
            }
            if let Some(v) = scan.get("include_generated") {
                scan_include_generated = v.as_bool().ok_or_else(|| {
                    ConfigError::Parse("scan.include_generated must be a boolean".into())
                })?;
                scan_include_generated_set = true;
            }
            if let Some(v) = scan.get("generated_dirs") {
                let arr = v.as_array().ok_or_else(|| {
                    ConfigError::Parse("scan.generated_dirs must be an array".into())
                })?;
                for item in arr {
                    scan_generated_dirs.push(
                        item.as_str()
                            .ok_or_else(|| {
                                ConfigError::Parse(
                                    "scan.generated_dirs entries must be strings".into(),
                                )
                            })?
                            .to_string(),
                    );
                }
            }
        }

        let mut concept_paths = Vec::new();
        let mut concept_disable = Vec::new();
        if let Some(concepts) = table.get("concepts") {
            let concepts = concepts
                .as_table()
                .ok_or_else(|| ConfigError::Parse("[concepts] must be a table".into()))?;
            for key in concepts.keys() {
                if key != "paths" && key != "disable" {
                    warnings.push(format!("unknown [concepts] key '{key}' (ignored)"));
                }
            }
            if let Some(v) = concepts.get("paths") {
                let arr = v
                    .as_array()
                    .ok_or_else(|| ConfigError::Parse("concepts.paths must be an array".into()))?;
                for item in arr {
                    concept_paths.push(
                        item.as_str()
                            .ok_or_else(|| {
                                ConfigError::Parse("concepts.paths entries must be strings".into())
                            })?
                            .to_string(),
                    );
                }
            }
            if let Some(v) = concepts.get("disable") {
                let arr = v.as_array().ok_or_else(|| {
                    ConfigError::Parse("concepts.disable must be an array".into())
                })?;
                for item in arr {
                    concept_disable.push(
                        item.as_str()
                            .ok_or_else(|| {
                                ConfigError::Parse(
                                    "concepts.disable entries must be strings".into(),
                                )
                            })?
                            .to_string(),
                    );
                }
            }
        }

        let mut analysis_default_variant = None;
        let mut analysis_enabled = None;
        if let Some(analysis) = table.get("analysis") {
            let analysis = analysis
                .as_table()
                .ok_or_else(|| ConfigError::Parse("[analysis] must be a table".into()))?;
            for key in analysis.keys() {
                if !matches!(key.as_str(), "default_variant" | "enabled") {
                    warnings.push(format!("unknown [analysis] key '{key}' (ignored)"));
                }
            }
            if let Some(v) = analysis.get("default_variant") {
                analysis_default_variant = Some(parse_variant(v, &mut warnings)?);
            }
            if let Some(v) = analysis.get("enabled") {
                let arr = v.as_array().ok_or_else(|| {
                    ConfigError::Parse("analysis.enabled must be an array".into())
                })?;
                let mut list = Vec::new();
                for item in arr {
                    let name = item.as_str().ok_or_else(|| {
                        ConfigError::Parse("analysis.enabled entries must be strings".into())
                    })?;
                    if is_known_engine(name) {
                        list.push(name.to_string());
                    } else {
                        warnings.push(format!(
                            "unknown engine '{name}' in analysis.enabled (ignored)"
                        ));
                    }
                }
                analysis_enabled = Some(list);
            }
        }

        // `[[suppress]]` finding-suppression rules (X28). Entries
        // missing the required `finding` key warn-and-skip; malformed
        // field types are parse errors like the other sections.
        let mut suppressions = Vec::new();
        if let Some(v) = table.get("suppress") {
            let arr = v
                .as_array()
                .ok_or_else(|| ConfigError::Parse("[[suppress]] must be an array".into()))?;
            for item in arr {
                let t = item.as_table().ok_or_else(|| {
                    ConfigError::Parse("[[suppress]] entries must be tables".into())
                })?;
                for key in t.keys() {
                    if !matches!(
                        key.as_str(),
                        "finding" | "kind" | "rule_id" | "entity" | "path" | "until" | "note"
                    ) {
                        warnings.push(format!("unknown [[suppress]] key '{key}' (ignored)"));
                    }
                }
                let opt_str = |key: &str| -> Result<Option<String>, ConfigError> {
                    match t.get(key) {
                        None => Ok(None),
                        Some(v) => v.as_str().map(|s| Some(s.to_string())).ok_or_else(|| {
                            ConfigError::Parse(format!("[[suppress]] {key} must be a string"))
                        }),
                    }
                };
                let Some(finding) = opt_str("finding")? else {
                    warnings.push(
                        "[[suppress]] entry missing required 'finding' (ignored)".to_string(),
                    );
                    continue;
                };
                let until = match t.get("until") {
                    None => None,
                    Some(v) => {
                        let s = v
                            .as_str()
                            .map(str::to_string)
                            .or_else(|| v.as_datetime().map(|d| d.to_string()))
                            .ok_or_else(|| {
                                ConfigError::Parse(
                                    "[[suppress]] until must be a date (YYYY-MM-DD)".into(),
                                )
                            })?;
                        Some(s.parse::<jiff::civil::Date>().map_err(|_| {
                            ConfigError::Parse(format!(
                                "[[suppress]] until '{s}' is not a valid YYYY-MM-DD date"
                            ))
                        })?)
                    }
                };
                suppressions.push(crate::suppress::Suppression {
                    finding,
                    kind: opt_str("kind")?,
                    rule_id: opt_str("rule_id")?,
                    entity: opt_str("entity")?,
                    path: opt_str("path")?,
                    until,
                    note: opt_str("note")?,
                });
            }
        }

        let root = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let mut builder = GitignoreBuilder::new(&root);
        for pat in &scan_extra_excludes {
            builder
                .add_line(None, pat)
                .map_err(|e| ConfigError::Parse(format!("invalid exclude pattern '{pat}': {e}")))?;
        }
        let matcher = builder
            .build()
            .map_err(|e| ConfigError::Parse(format!("invalid exclude patterns: {e}")))?;

        let mut generated_builder = GitignoreBuilder::new(&root);
        for pat in &scan_generated_dirs {
            generated_builder.add_line(None, pat).map_err(|e| {
                ConfigError::Parse(format!("invalid generated_dirs pattern '{pat}': {e}"))
            })?;
        }
        let generated_matcher = generated_builder
            .build()
            .map_err(|e| ConfigError::Parse(format!("invalid generated_dirs patterns: {e}")))?;

        Ok(ProjectConfig {
            path: path.to_path_buf(),
            root,
            schema_version,
            root_marker,
            scan_extra_excludes,
            scan_include_generated,
            scan_include_generated_set,
            scan_generated_dirs,
            concept_paths,
            concept_disable,
            analysis_default_variant,
            analysis_enabled,
            suppress: suppressions,
            warnings,
            global_source: None,
            matcher,
            generated_matcher,
            fingerprint,
        })
    }

    /// Whether `path` is excluded by `scan.extra_excludes`. `is_dir`
    /// should reflect the file type so directory-only patterns apply
    /// correctly. Ancestor directories are checked too, so a path beneath
    /// an excluded directory reports excluded even when queried directly
    /// (callers that prune during traversal, like the scanner, rely on the
    /// same semantics).
    pub fn is_excluded(&self, path: &Path, is_dir: bool) -> bool {
        if path.is_absolute() && !path.starts_with(&self.root) {
            return false;
        }
        for (depth, ancestor) in path.ancestors().enumerate() {
            let dir = depth > 0 || is_dir;
            if self.matcher.matched(ancestor, dir).is_ignore() {
                return true;
            }
            if ancestor == self.root || ancestor.as_os_str().is_empty() {
                break;
            }
        }
        false
    }

    /// The compiled exclusion matcher, for callers that walk trees
    /// themselves (e.g. [`crate::scan::scan_repository_filtered`]).
    pub fn matcher(&self) -> &Gitignore {
        &self.matcher
    }

    /// Resolve `[concepts] paths` to filesystem paths: absolute entries
    /// pass through; relative entries resolve against the config's
    /// directory (`root`).
    pub fn concept_definition_paths(&self) -> Vec<PathBuf> {
        self.concept_paths
            .iter()
            .map(|p| {
                let pb = PathBuf::from(p);
                if pb.is_absolute() {
                    pb
                } else {
                    self.root.join(pb)
                }
            })
            .collect()
    }

    /// The compiled matcher for `[scan] generated_dirs` patterns.
    pub fn generated_matcher(&self) -> &Gitignore {
        &self.generated_matcher
    }

    /// `Some(value)` when `scan.include_generated` was explicitly set in
    /// the file, `None` when unset — used by nested-config discovery so
    /// only explicit settings override an ancestor's value.
    pub fn include_generated_override(&self) -> Option<bool> {
        self.scan_include_generated_set
            .then_some(self.scan_include_generated)
    }

    /// [`crate::scan::ScanOptions`] derived from this config, for
    /// [`crate::scan::scan_repository_opts`]. Nested `strata.toml` files
    /// inside the scanned tree are discovered and applied per
    /// [`crate::scan::ScanOptions::nested_configs`].
    pub fn scan_options(&self) -> crate::scan::ScanOptions<'_> {
        crate::scan::ScanOptions {
            excludes: Some(&self.matcher),
            include_generated: self.scan_include_generated,
            generated_dirs: Some(&self.generated_matcher),
            nested_configs: true,
            applied_config: Some(&self.path),
        }
    }

    /// Whether the named engine is enabled by `[analysis] enabled`.
    ///
    /// `engine` is a family name (`"versions"`, `"callgraph"`,
    /// `"concepts"`, `"diff"`, `"build-model"`) or a qualified data-flow
    /// name (`"dataflow.<analysis>"`). A family entry enables all of its
    /// qualified entries; a qualified entry enables only itself. When
    /// `analysis.enabled` is absent every engine is enabled.
    pub fn engine_enabled(&self, engine: &str) -> bool {
        let Some(list) = &self.analysis_enabled else {
            return true;
        };
        if list.iter().any(|e| e == engine) {
            return true;
        }
        match engine.split_once('.') {
            Some((family, _)) => list.iter().any(|e| e == family),
            None => false,
        }
    }

    /// Apply user-global defaults beneath this (project) config.
    ///
    /// `analysis.enabled` and `analysis.default_variant` are inherited
    /// only when the project file leaves them unset — the project config
    /// stays authoritative. `scan.*` and `root` are project-only; when
    /// the global file sets them, warnings are recorded instead.
    fn apply_global(&mut self, global: Option<&ProjectConfig>) {
        let Some(g) = global else { return };
        self.global_source = Some((g.path.clone(), g.fingerprint));
        if self.analysis_enabled.is_none() {
            self.analysis_enabled = g.analysis_enabled.clone();
        }
        if self.analysis_default_variant.is_none() {
            self.analysis_default_variant = g.analysis_default_variant.clone();
        }
        self.warnings
            .extend(global_scope_warnings(g, "user-global strata.toml"));
    }

    /// Build the effective config when no project `strata.toml` exists:
    /// the global file's analysis defaults plus empty project-only
    /// sections, rooted at `dir` (the scan start's directory).
    fn as_project_default(&self, dir: &Path) -> ProjectConfig {
        let root = dir.to_path_buf();
        let builder = GitignoreBuilder::new(&root);
        let mut warnings = self.warnings.clone();
        warnings.extend(global_scope_warnings(self, "user-global strata.toml"));
        ProjectConfig {
            path: self.path.clone(),
            root,
            schema_version: self.schema_version,
            root_marker: false,
            scan_extra_excludes: Vec::new(),
            scan_include_generated: true,
            scan_include_generated_set: false,
            scan_generated_dirs: Vec::new(),
            concept_paths: Vec::new(),
            concept_disable: Vec::new(),
            analysis_default_variant: self.analysis_default_variant.clone(),
            analysis_enabled: self.analysis_enabled.clone(),
            suppress: Vec::new(),
            warnings,
            global_source: Some((self.path.clone(), self.fingerprint)),
            matcher: builder.build().unwrap_or_else(|_| Gitignore::empty()),
            generated_matcher: Gitignore::empty(),
            fingerprint: self.fingerprint,
        }
    }

    /// FNV-1a 64-bit fingerprint of the config file contents. Stable across
    /// runs and platforms; used for provenance, not security.
    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    /// Provenance assumption string recording that this config influenced
    /// the analysis, for appending to `Provenance::assumptions`.
    pub fn provenance_assumption(&self) -> String {
        let mut s = format!(
            "project config {} (fingerprint {:016x})",
            self.path.display(),
            self.fingerprint
        );
        if let Some((path, fp)) = &self.global_source {
            s.push_str(&format!(
                "; user-global config {} (fingerprint {:016x})",
                path.display(),
                fp
            ));
        }
        s
    }
}

/// Warnings for project-only settings found in a user-global config.
fn global_scope_warnings(g: &ProjectConfig, label: &str) -> Vec<String> {
    let mut out = Vec::new();
    if g.root_marker {
        out.push(format!(
            "{label}: 'root' applies only to project configs (ignored)"
        ));
    }
    if !g.scan_extra_excludes.is_empty() {
        out.push(format!(
            "{label}: [scan] extra_excludes applies only to project configs (ignored)"
        ));
    }
    if !g.scan_include_generated {
        out.push(format!(
            "{label}: [scan] include_generated applies only to project configs (ignored)"
        ));
    }
    if !g.scan_generated_dirs.is_empty() {
        out.push(format!(
            "{label}: [scan] generated_dirs applies only to project configs (ignored)"
        ));
    }
    if !g.concept_paths.is_empty() {
        out.push(format!(
            "{label}: [concepts] paths applies only to project configs (ignored)"
        ));
    }
    if !g.concept_disable.is_empty() {
        out.push(format!(
            "{label}: [concepts] disable applies only to project configs (ignored)"
        ));
    }
    if !g.suppress.is_empty() {
        out.push(format!(
            "{label}: [[suppress]] applies only to project configs (ignored)"
        ));
    }
    out
}

/// Whether `name` is a known `[analysis] enabled` engine entry: a family
/// name, or `dataflow.<analysis>` for a known data-flow analysis.
fn is_known_engine(name: &str) -> bool {
    if KNOWN_ENGINES.contains(&name) {
        return true;
    }
    match name.strip_prefix("dataflow.") {
        Some(analysis) => crate::dataflow::ANALYSES.contains(&analysis),
        None => false,
    }
}

/// Whether `dir` is a VCS working-copy root (`.git` may be a file for
/// worktrees/submodules), or an `.hg`/`.svn` root.
fn is_vcs_root(dir: &Path) -> bool {
    dir.join(".git").exists() || dir.join(".hg").exists() || dir.join(".svn").exists()
}

/// Parse `[analysis] default_variant` from a TOML table into a [`Variant`].
fn parse_variant(v: &toml::Value, warnings: &mut Vec<String>) -> Result<Variant, ConfigError> {
    let table = v
        .as_table()
        .ok_or_else(|| ConfigError::Parse("analysis.default_variant must be a table".into()))?;
    for key in table.keys() {
        if !matches!(
            key.as_str(),
            "platform" | "build_type" | "features" | "versions"
        ) {
            warnings.push(format!("unknown default_variant key '{key}' (ignored)"));
        }
    }

    let opt_str = |key: &str| -> Result<Option<String>, ConfigError> {
        match table.get(key) {
            None => Ok(None),
            Some(v) => v.as_str().map(|s| Some(s.to_string())).ok_or_else(|| {
                ConfigError::Parse(format!("default_variant.{key} must be a string"))
            }),
        }
    };

    let mut features = Vec::new();
    if let Some(v) = table.get("features") {
        let arr = v.as_array().ok_or_else(|| {
            ConfigError::Parse("default_variant.features must be an array".into())
        })?;
        for item in arr {
            features.push(
                item.as_str()
                    .ok_or_else(|| {
                        ConfigError::Parse(
                            "default_variant.features entries must be strings".into(),
                        )
                    })?
                    .to_string(),
            );
        }
    }

    let mut versions = Vec::new();
    if let Some(v) = table.get("versions") {
        let t = v
            .as_table()
            .ok_or_else(|| ConfigError::Parse("default_variant.versions must be a table".into()))?;
        for (name, ver) in t {
            let ver = ver.as_str().ok_or_else(|| {
                ConfigError::Parse(format!("default_variant.versions.{name} must be a string"))
            })?;
            versions.push((name.clone(), ver.to_string()));
        }
    }

    let mut variant = Variant::agnostic();
    if let Some(p) = opt_str("platform")? {
        variant.platform = Some(p);
    }
    if let Some(b) = opt_str("build_type")? {
        variant.build_type = Some(b);
    }
    for f in features {
        variant.features.insert(f);
    }
    for (name, ver) in versions {
        variant.versions.insert(name, ver);
    }
    Ok(variant)
}

/// FNV-1a 64-bit hash — a stable, dependency-free content fingerprint.
/// Shared with CLI-side input digests (roadmap 4.1 B8) so every
/// digest component uses the same construction as config
/// fingerprints.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "strata-config-test-{}-{}",
            name,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_config(dir: &Path, text: &str) -> PathBuf {
        let path = dir.join(CONFIG_FILE_NAME);
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn discovers_config_in_same_dir() {
        let root = temp_dir("same-dir");
        fs::create_dir_all(root.join("src")).unwrap();
        write_config(&root, "schema_version = 1\n");

        let cfg = ProjectConfig::discover(&root.join("src")).unwrap().unwrap();
        assert_eq!(cfg.root, root.canonicalize().unwrap());
        assert_eq!(cfg.schema_version, 1);
        assert!(cfg.scan_extra_excludes.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn discovers_config_in_parent_dir() {
        let root = temp_dir("parent");
        fs::create_dir_all(root.join("a/b/c")).unwrap();
        write_config(&root, "schema_version = 1\n");

        let cfg = ProjectConfig::discover(&root.join("a/b/c"))
            .unwrap()
            .unwrap();
        assert_eq!(cfg.root, root.canonicalize().unwrap());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn stops_at_vcs_root() {
        let root = temp_dir("vcs-stop");
        let repo = root.join("repo");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(repo.join("src")).unwrap();
        // A config above the VCS root must not be discovered.
        write_config(&root, "schema_version = 1\n");

        assert!(ProjectConfig::discover(&repo.join("src"))
            .unwrap()
            .is_none());

        // A config inside the repo is found.
        write_config(&repo, "schema_version = 1\n");
        assert!(ProjectConfig::discover(&repo.join("src"))
            .unwrap()
            .is_some());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn parses_scan_and_analysis_sections() {
        let root = temp_dir("sections");
        write_config(
            &root,
            r#"
schema_version = 1
root = true

[scan]
extra_excludes = ["vendor/", "**/generated/**"]

[analysis]
default_variant = { platform = "linux", build_type = "debug", features = ["serde"], versions = { rust = "1.85" } }
"#,
        );
        let cfg = ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).unwrap();
        assert!(cfg.root_marker);
        assert_eq!(cfg.scan_extra_excludes, vec!["vendor/", "**/generated/**"]);
        let v = cfg.analysis_default_variant.unwrap();
        assert_eq!(v.platform.as_deref(), Some("linux"));
        assert_eq!(v.build_type.as_deref(), Some("debug"));
        assert!(v.features.contains("serde"));
        assert_eq!(v.versions.get("rust").map(String::as_str), Some("1.85"));
        assert!(cfg.warnings.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn parses_generated_scan_options() {
        let root = temp_dir("generated");
        fs::create_dir_all(root.join("out")).unwrap();
        fs::write(root.join("out/gen.rs"), "// @generated\n").unwrap();
        write_config(
            &root,
            "schema_version = 1\n\n[scan]\ninclude_generated = false\ngenerated_dirs = [\"out/\"]\n",
        );
        let cfg = ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).unwrap();
        assert!(!cfg.scan_include_generated);
        assert_eq!(cfg.scan_generated_dirs, vec!["out/"]);

        let opts = cfg.scan_options();
        let repo = crate::scan::scan_repository_opts(&root, &opts).unwrap();
        let paths: Vec<&str> = repo.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, vec![CONFIG_FILE_NAME]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn include_generated_defaults_true() {
        let root = temp_dir("gen-default");
        write_config(&root, "schema_version = 1\n");
        let cfg = ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).unwrap();
        assert!(cfg.scan_include_generated);
        assert!(cfg.scan_generated_dirs.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn rejects_bad_generated_scan_types() {
        let root = temp_dir("gen-bad");
        write_config(&root, "[scan]\ninclude_generated = \"yes\"\n");
        assert!(ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).is_err());
        write_config(&root, "[scan]\ngenerated_dirs = \"out/\"\n");
        assert!(ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn parses_concepts_paths() {
        let root = temp_dir("concepts");
        write_config(
            &root,
            "schema_version = 1\n\n[concepts]\npaths = [\"concepts/\", \"/abs/defs\"]\n",
        );
        let cfg = ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).unwrap();
        assert_eq!(
            cfg.concept_paths,
            vec!["concepts/".to_string(), "/abs/defs".to_string()]
        );
        let resolved = cfg.concept_definition_paths();
        assert_eq!(resolved[0], root.join("concepts/"));
        assert_eq!(resolved[1], PathBuf::from("/abs/defs"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn rejects_bad_concepts_paths_type() {
        let root = temp_dir("concepts-bad");
        write_config(&root, "[concepts]\npaths = \"defs/\"\n");
        assert!(ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn parses_concepts_disable() {
        let root = temp_dir("concepts-disable");
        write_config(
            &root,
            "schema_version = 1\n\n[concepts]\npaths = [\"defs/\"]\ndisable = [\"data-transformer\", \"custom-x\"]\n",
        );
        let cfg = ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).unwrap();
        assert_eq!(cfg.concept_paths, vec!["defs/".to_string()]);
        assert_eq!(
            cfg.concept_disable,
            vec!["data-transformer".to_string(), "custom-x".to_string()]
        );
        // `[concepts]` is a known top-level section — no unknown-key
        // warning for it or its recognized keys.
        assert!(
            !cfg.warnings
                .iter()
                .any(|w| w.contains("concepts") || w.contains("unknown key")),
            "unexpected warnings: {:?}",
            cfg.warnings
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn rejects_bad_concepts_disable_type() {
        let root = temp_dir("concepts-disable-bad");
        write_config(&root, "[concepts]\ndisable = \"data-transformer\"\n");
        assert!(ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).is_err());
        write_config(&root, "[concepts]\ndisable = [1]\n");
        assert!(ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn warns_on_unknown_keys() {
        let root = temp_dir("unknown");
        write_config(
            &root,
            "schema_version = 1\nbogus = 1\n\n[scan]\nother = true\n\n[analysis]\nextra = 1\ndefault_variant = { wat = 1 }\n",
        );
        let cfg = ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).unwrap();
        assert_eq!(cfg.warnings.len(), 4);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn rejects_unsupported_schema_version() {
        let root = temp_dir("version");
        write_config(&root, "schema_version = 99\n");
        match ProjectConfig::load(&root.join(CONFIG_FILE_NAME)) {
            Err(ConfigError::UnsupportedVersion(99)) => {}
            other => panic!("expected UnsupportedVersion(99), got {other:?}"),
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn rejects_malformed_toml_and_bad_types() {
        let root = temp_dir("bad");
        write_config(&root, "schema_version = [");
        assert!(ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).is_err());
        write_config(&root, "schema_version = \"one\"\n");
        assert!(ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).is_err());
        write_config(&root, "[scan]\nextra_excludes = \"vendor/\"\n");
        assert!(ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn exclusion_patterns_match_gitignore_style() {
        let root = temp_dir("exclude");
        fs::create_dir_all(root.join("vendor/pkg")).unwrap();
        fs::create_dir_all(root.join("src/generated")).unwrap();
        fs::create_dir_all(root.join("src/keep")).unwrap();
        write_config(
            &root,
            "schema_version = 1\n\n[scan]\nextra_excludes = [\"vendor/\", \"**/generated/**\"]\n",
        );
        let cfg = ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).unwrap();
        assert!(cfg.is_excluded(&root.join("vendor/pkg"), true));
        assert!(cfg.is_excluded(&root.join("vendor/pkg/lib.rs"), false));
        assert!(cfg.is_excluded(&root.join("src/generated/out.rs"), false));
        assert!(!cfg.is_excluded(&root.join("src/keep/lib.rs"), false));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn parses_analysis_enabled_engines() {
        let root = temp_dir("enabled");
        write_config(
            &root,
            "schema_version = 1\n\n[analysis]\nenabled = [\"versions\", \"dataflow.liveness\", \"concepts\"]\n",
        );
        let cfg = ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).unwrap();
        let enabled = cfg.analysis_enabled.as_ref().unwrap();
        assert_eq!(enabled, &vec!["versions", "dataflow.liveness", "concepts"]);
        assert!(cfg.engine_enabled("versions"));
        assert!(cfg.engine_enabled("dataflow.liveness"));
        assert!(!cfg.engine_enabled("dataflow.reaching-definitions"));
        assert!(!cfg.engine_enabled("callgraph"));
        assert!(cfg.warnings.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn dataflow_family_enables_qualified_analyses() {
        let root = temp_dir("enabled-family");
        write_config(
            &root,
            "schema_version = 1\n\n[analysis]\nenabled = [\"dataflow\"]\n",
        );
        let cfg = ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).unwrap();
        for a in crate::dataflow::ANALYSES {
            assert!(cfg.engine_enabled(&format!("dataflow.{a}")), "{a}");
        }
        assert!(!cfg.engine_enabled("versions"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn absent_enabled_means_all_engines() {
        let root = temp_dir("enabled-absent");
        write_config(&root, "schema_version = 1\n");
        let cfg = ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).unwrap();
        assert!(cfg.analysis_enabled.is_none());
        assert!(cfg.engine_enabled("versions"));
        assert!(cfg.engine_enabled("dataflow.dead-stores"));
        assert!(cfg.engine_enabled("build-model"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn warns_on_unknown_enabled_engines() {
        let root = temp_dir("enabled-unknown");
        write_config(
            &root,
            "schema_version = 1\n\n[analysis]\nenabled = [\"bogus\", \"dataflow.nope\", \"versions\"]\n",
        );
        let cfg = ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).unwrap();
        let enabled = cfg.analysis_enabled.as_ref().unwrap();
        assert_eq!(enabled, &vec!["versions"]);
        assert_eq!(cfg.warnings.len(), 2);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn rejects_bad_enabled_type() {
        let root = temp_dir("enabled-bad");
        write_config(&root, "[analysis]\nenabled = \"versions\"\n");
        assert!(ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).is_err());
        write_config(&root, "[analysis]\nenabled = [1]\n");
        assert!(ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn fingerprint_is_stable_and_content_sensitive() {
        let root = temp_dir("fingerprint");
        let path = write_config(&root, "schema_version = 1\n");
        let a = ProjectConfig::load(&path).unwrap().fingerprint();
        let b = ProjectConfig::load(&path).unwrap().fingerprint();
        assert_eq!(a, b);
        fs::write(&path, "schema_version = 1\n# changed\n").unwrap();
        let c = ProjectConfig::load(&path).unwrap().fingerprint();
        assert_ne!(a, c);
        fs::remove_dir_all(&root).unwrap();
    }

    fn write_global(dir: &Path, text: &str) -> ProjectConfig {
        let path = dir.join("global-strata.toml");
        fs::write(&path, text).unwrap();
        ProjectConfig::load(&path).unwrap()
    }

    #[test]
    fn global_supplies_analysis_defaults() {
        let root = temp_dir("global-defaults");
        fs::create_dir_all(root.join("src")).unwrap();
        let global = write_global(
            &root,
            "[analysis]\ndefault_variant = { platform = \"linux\" }\nenabled = [\"versions\"]\n",
        );

        let cfg = ProjectConfig::discover_with_global(&root.join("src"), Some(&global))
            .unwrap()
            .unwrap();
        assert_eq!(cfg.path, global.path);
        assert!(cfg.scan_extra_excludes.is_empty());
        assert_eq!(
            cfg.analysis_enabled.as_deref(),
            Some(&["versions".to_string()][..])
        );
        assert!(
            cfg.analysis_default_variant
                .as_ref()
                .unwrap()
                .platform
                .as_deref()
                == Some("linux")
        );
        assert!(cfg.global_source.is_some());
        assert!(cfg.engine_enabled("versions"));
        assert!(!cfg.engine_enabled("dataflow"));
        assert!(cfg.provenance_assumption().contains("user-global config"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn project_config_overrides_global_defaults() {
        let root = temp_dir("global-override");
        fs::create_dir_all(root.join("src")).unwrap();
        let global = write_global(&root, "[analysis]\nenabled = [\"versions\"]\n");
        write_config(&root, "[analysis]\nenabled = [\"dataflow\"]\n");

        let cfg = ProjectConfig::discover_with_global(&root.join("src"), Some(&global))
            .unwrap()
            .unwrap();
        assert_eq!(
            cfg.path,
            root.join(CONFIG_FILE_NAME).canonicalize().unwrap()
        );
        assert_eq!(
            cfg.analysis_enabled.as_deref(),
            Some(&["dataflow".to_string()][..])
        );
        assert!(cfg.engine_enabled("dataflow"));
        assert!(!cfg.engine_enabled("versions"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn global_project_only_keys_warn() {
        let root = temp_dir("global-scope");
        fs::create_dir_all(root.join("src")).unwrap();
        let global = write_global(
            &root,
            "root = true\n[scan]\nextra_excludes = [\"vendor/\"]\ninclude_generated = false\n",
        );

        let cfg = ProjectConfig::discover_with_global(&root.join("src"), Some(&global))
            .unwrap()
            .unwrap();
        assert!(cfg.scan_extra_excludes.is_empty());
        assert!(cfg.scan_include_generated);
        assert!(!cfg.root_marker);
        assert!(cfg.warnings.iter().any(|w| w.contains("extra_excludes")));
        assert!(cfg.warnings.iter().any(|w| w.contains("include_generated")));
        assert!(cfg.warnings.iter().any(|w| w.contains("'root'")));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn no_configs_anywhere_returns_none() {
        let root = temp_dir("no-configs");
        fs::create_dir_all(root.join("src")).unwrap();
        assert!(ProjectConfig::discover_with_global(&root.join("src"), None)
            .unwrap()
            .is_none());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn parses_suppress_rules() {
        let root = temp_dir("suppress");
        write_config(
            &root,
            r#"
schema_version = 1

[[suppress]]
finding = "dead_store"
entity = "legacy.rs"
until = 2026-12-31
note = "tracked in #123"

[[suppress]]
finding = "diagnostic"
kind = "parse_error"
rule_id = "rust.parse.unexpected-token"
"#,
        );
        let cfg = ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).unwrap();
        assert_eq!(cfg.suppress.len(), 2);
        let s = &cfg.suppress[0];
        assert_eq!(s.finding, "dead_store");
        assert_eq!(s.entity.as_deref(), Some("legacy.rs"));
        assert_eq!(s.until, Some(jiff::civil::Date::new(2026, 12, 31).unwrap()));
        assert_eq!(s.note.as_deref(), Some("tracked in #123"));
        let d = &cfg.suppress[1];
        assert_eq!(d.finding, "diagnostic");
        assert_eq!(d.kind.as_deref(), Some("parse_error"));
        assert_eq!(d.rule_id.as_deref(), Some("rust.parse.unexpected-token"));
        assert!(cfg.warnings.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn suppress_rules_warn_and_reject() {
        let root = temp_dir("suppress-bad");
        // Missing required `finding` warns and skips the entry; an
        // unknown key warns; a bad `until` is a parse error.
        write_config(
            &root,
            "[[suppress]]\nentity = \"x\"\nbogus = 1\n\n[[suppress]]\nfinding = \"dead_store\"\n",
        );
        let cfg = ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).unwrap();
        assert_eq!(cfg.suppress.len(), 1);
        assert!(cfg
            .warnings
            .iter()
            .any(|w| w.contains("missing required 'finding'")));
        assert!(cfg
            .warnings
            .iter()
            .any(|w| w.contains("unknown [[suppress]] key")));

        write_config(
            &root,
            "[[suppress]]\nfinding = \"dead_store\"\nuntil = \"soon\"\n",
        );
        assert!(ProjectConfig::load(&root.join(CONFIG_FILE_NAME)).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn global_suppress_rules_warn() {
        let root = temp_dir("global-suppress");
        fs::create_dir_all(root.join("src")).unwrap();
        let global = write_global(&root, "[[suppress]]\nfinding = \"dead_store\"\n");

        let cfg = ProjectConfig::discover_with_global(&root.join("src"), Some(&global))
            .unwrap()
            .unwrap();
        assert!(cfg.suppress.is_empty());
        assert!(cfg.warnings.iter().any(|w| w.contains("[[suppress]]")));
        fs::remove_dir_all(&root).unwrap();
    }
}
