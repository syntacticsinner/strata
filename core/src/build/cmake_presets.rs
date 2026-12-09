//! CMakePresets.json parsing (roadmap item 2B/B4).
//!
//! `CMakePresets.json` (and the user-level `CMakeUserPresets.json`)
//! declare named configure/build/test/workflow presets — effectively a
//! variant source for CMake projects: each preset fixes a generator,
//! binary directory, cache variables, and build configuration.
//!
//! # Documented subset and approximations
//!
//! - Standard `serde_json` parsing; unknown keys are ignored and
//!   entries missing `name` are skipped and counted in
//!   [`CMakePresets::skipped_entries`].
//! - `version` is recorded verbatim; schema versions 2–6 are accepted
//!   without validation (fields simply absent in older versions read
//!   as `None`/empty).
//! - `configurePresets` keeps `name`, `generator`, `architecture`,
//!   `toolset`, `binaryDir`, `installDir`, `cacheVariables` (values
//!   may be scalars or `{"type","value"}` objects — the `value` is
//!   stringified), and `inherits`. `condition`, `vendor`, `displayName`,
//!   `description`, `warnings`, and `environment` are ignored.
//! - `buildPresets`/`testPresets` keep `name`, `configurePreset`,
//!   `configuration`, and `inherits`; `jobs`, `verbose`, `output`,
//!   `filter`, `parallel`, `debug`, and `resourceSpec` are ignored.
//! - `workflowPresets` keep `name` and step `name`/`type` pairs only.
//! - `inherits` chains are recorded but not expanded — resolving them
//!   requires merging semantics this slice does not model.

use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A normalized CMakePresets file.
#[derive(Debug, Clone, Serialize)]
pub struct CMakePresets {
    /// Path of the presets file this model was parsed from.
    pub file: PathBuf,
    /// Schema `version` field, when present.
    pub version: Option<u64>,
    pub configure_presets: Vec<ConfigurePreset>,
    pub build_presets: Vec<BuildPreset>,
    pub test_presets: Vec<TestPreset>,
    pub workflow_presets: Vec<WorkflowPreset>,
    /// Preset entries skipped because they lacked `name`.
    pub skipped_entries: usize,
}

/// One `configurePresets` entry.
#[derive(Debug, Clone, Serialize)]
pub struct ConfigurePreset {
    pub name: String,
    pub generator: Option<String>,
    pub architecture: Option<String>,
    pub toolset: Option<String>,
    pub binary_dir: Option<String>,
    pub install_dir: Option<String>,
    /// `-D` cache variables: name -> stringified value.
    pub cache_variables: BTreeMap<String, String>,
    /// Preset names this entry inherits from.
    pub inherits: Vec<String>,
}

/// One `buildPresets` entry.
#[derive(Debug, Clone, Serialize)]
pub struct BuildPreset {
    pub name: String,
    /// Name of the `configurePresets` entry this builds.
    pub configure_preset: Option<String>,
    /// `CMAKE_BUILD_TYPE`-style configuration (`Debug`, `Release`, ...).
    pub configuration: Option<String>,
    pub inherits: Vec<String>,
}

/// One `testPresets` entry.
#[derive(Debug, Clone, Serialize)]
pub struct TestPreset {
    pub name: String,
    pub configure_preset: Option<String>,
    pub configuration: Option<String>,
    pub inherits: Vec<String>,
}

/// One `workflowPresets` entry with its ordered steps.
#[derive(Debug, Clone, Serialize)]
pub struct WorkflowPreset {
    pub name: String,
    pub steps: Vec<WorkflowStep>,
}

/// One workflow step (`name` + `type`, e.g. `configure`/`build`/`test`).
#[derive(Debug, Clone, Serialize)]
pub struct WorkflowStep {
    pub name: String,
    /// Step kind as written (`configure`, `build`, `test`, ...).
    pub kind: String,
}

/// Parse a `CMakePresets.json` file into a [`CMakePresets`] model.
pub fn parse_cmake_presets(path: &Path) -> io::Result<CMakePresets> {
    let text = fs::read_to_string(path)?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(cmake_presets_from_value(path.to_path_buf(), &value))
}

/// Locate a presets file for `path`: `path` itself when it is a file,
/// else `<dir>/CMakePresets.json` then `<dir>/CMakeUserPresets.json`.
pub fn find_cmake_presets(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    for name in ["CMakePresets.json", "CMakeUserPresets.json"] {
        let candidate = path.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn cmake_presets_from_value(file: PathBuf, value: &serde_json::Value) -> CMakePresets {
    let mut skipped = 0usize;
    CMakePresets {
        file,
        version: value.get("version").and_then(|v| v.as_u64()),
        configure_presets: preset_array(value, "configurePresets", &mut skipped, |v| {
            Some(ConfigurePreset {
                name: string_field(v, "name")?,
                generator: opt_string(v, "generator"),
                architecture: opt_string(v, "architecture"),
                toolset: opt_string(v, "toolset"),
                binary_dir: opt_string(v, "binaryDir"),
                install_dir: opt_string(v, "installDir"),
                cache_variables: cache_variables(v),
                inherits: string_list(v, "inherits"),
            })
        }),
        build_presets: preset_array(value, "buildPresets", &mut skipped, |v| {
            Some(BuildPreset {
                name: string_field(v, "name")?,
                configure_preset: opt_string(v, "configurePreset"),
                configuration: opt_string(v, "configuration"),
                inherits: string_list(v, "inherits"),
            })
        }),
        test_presets: preset_array(value, "testPresets", &mut skipped, |v| {
            Some(TestPreset {
                name: string_field(v, "name")?,
                configure_preset: opt_string(v, "configurePreset"),
                configuration: opt_string(v, "configuration"),
                inherits: string_list(v, "inherits"),
            })
        }),
        workflow_presets: preset_array(value, "workflowPresets", &mut skipped, |v| {
            let name = string_field(v, "name")?;
            let steps = v
                .get("steps")
                .and_then(|s| s.as_array())
                .map(|steps| {
                    steps
                        .iter()
                        .filter_map(|s| {
                            Some(WorkflowStep {
                                name: string_field(s, "name")?,
                                kind: opt_string(s, "type").unwrap_or_default(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(WorkflowPreset { name, steps })
        }),
        skipped_entries: skipped,
    }
}

/// Map a preset array through `f`, skipping non-objects and entries
/// `f` rejects (missing `name`), counting skips.
fn preset_array<T>(
    value: &serde_json::Value,
    key: &str,
    skipped: &mut usize,
    f: impl Fn(&serde_json::Value) -> Option<T>,
) -> Vec<T> {
    value
        .get(key)
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| match f(item) {
                    Some(t) => Some(t),
                    None => {
                        *skipped += 1;
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

fn string_field(v: &serde_json::Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().map(str::to_string)
}

fn opt_string(v: &serde_json::Value, key: &str) -> Option<String> {
    string_field(v, key)
}

fn string_list(v: &serde_json::Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(|l| l.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|i| i.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// `cacheVariables` values may be scalars or `{"type","value"}`
/// objects; both reduce to a display string.
fn cache_variables(v: &serde_json::Value) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(vars) = v.get("cacheVariables").and_then(|c| c.as_object()) {
        for (name, val) in vars {
            let rendered = match val {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Object(_) => val
                    .get("value")
                    .map(cache_scalar_string)
                    .unwrap_or_default(),
                other => cache_scalar_string(other),
            };
            out.insert(name.clone(), rendered);
        }
    }
    out
}

fn cache_scalar_string(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/cmake-presets-sample")
            .join(name)
    }

    #[test]
    fn parses_configure_build_test_workflow_presets() {
        let p = parse_cmake_presets(&fixture("CMakePresets.json")).unwrap();
        assert_eq!(p.version, Some(6));
        assert_eq!(p.configure_presets.len(), 2);
        let base = &p.configure_presets[0];
        assert_eq!(base.name, "base");
        assert_eq!(base.generator.as_deref(), Some("Ninja"));
        // `inherits` is recorded, not expanded: debug has no generator.
        let dbg = &p.configure_presets[1];
        assert_eq!(dbg.name, "debug");
        assert_eq!(dbg.generator, None);
        assert_eq!(dbg.cache_variables["CMAKE_BUILD_TYPE"], "Debug");
        assert_eq!(dbg.cache_variables["STRATA_FLAG"], "on");
        assert_eq!(dbg.inherits, vec!["base".to_string()]);
        assert_eq!(
            p.build_presets[0].configure_preset.as_deref(),
            Some("debug")
        );
        assert_eq!(p.build_presets[0].configuration.as_deref(), Some("Debug"));
        assert_eq!(p.test_presets[0].name, "debug-tests");
        assert_eq!(p.workflow_presets[0].steps.len(), 3);
        assert_eq!(p.workflow_presets[0].steps[1].kind, "build");
        assert_eq!(p.skipped_entries, 1);
    }

    #[test]
    fn missing_sections_yield_empty_model() {
        let dir = std::env::temp_dir().join(format!("strata-presets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("CMakePresets.json");
        std::fs::write(&file, "{\"version\": 2}\n").unwrap();
        let p = parse_cmake_presets(&file).unwrap();
        assert_eq!(p.version, Some(2));
        assert!(p.configure_presets.is_empty());
        assert!(p.build_presets.is_empty());
        assert!(p.test_presets.is_empty());
        assert!(p.workflow_presets.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn find_prefers_project_presets_over_user() {
        let dir = fixture("");
        let found = find_cmake_presets(&dir).unwrap();
        assert_eq!(found.file_name().unwrap(), "CMakePresets.json");
        assert!(find_cmake_presets(Path::new("/nonexistent-dir-xyz")).is_none());
    }
}
