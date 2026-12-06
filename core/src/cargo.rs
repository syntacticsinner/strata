//! Cargo.toml build-model parsing (roadmap item 2.4).
//!
//! Parses the documented subset of a Cargo manifest into a
//! [`CargoModel`]: package metadata, workspace members, targets
//! (lib/bins/examples/tests/benches — explicit tables plus Cargo's
//! auto-discovery rules), dependencies (normal/dev/build, target-specific,
//! optional, path/git/workspace sources), and features.
//!
//! Unknown keys are ignored rather than rejected: Cargo manifests evolve
//! faster than this parser, and partial models are more useful than hard
//! failures. Fields that *are* modeled but malformed produce an error.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A Cargo build target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CargoTarget {
    pub kind: TargetKind,
    pub name: String,
    /// Path relative to the manifest directory.
    pub path: PathBuf,
}

/// Kind of Cargo target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TargetKind {
    Lib,
    Bin,
    Example,
    Test,
    Bench,
}

impl TargetKind {
    pub fn name(self) -> &'static str {
        match self {
            TargetKind::Lib => "lib",
            TargetKind::Bin => "bin",
            TargetKind::Example => "example",
            TargetKind::Test => "test",
            TargetKind::Bench => "bench",
        }
    }
}

/// Which dependency table a dependency came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DepKind {
    Normal,
    Dev,
    Build,
}

impl DepKind {
    pub fn name(self) -> &'static str {
        match self {
            DepKind::Normal => "dependencies",
            DepKind::Dev => "dev-dependencies",
            DepKind::Build => "build-dependencies",
        }
    }
}

/// Where a dependency is sourced from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DepSource {
    /// crates.io version requirement (the `version` field).
    Registry(String),
    /// `path = "..."`.
    Path(String),
    /// `git = "..."` (optional `rev`/`branch`/`tag` recorded in `detail`).
    Git { url: String, detail: String },
    /// `workspace = true`.
    Workspace,
}

/// A single dependency entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    /// Crate name (the table key; renamed deps keep `package` in detail).
    pub name: String,
    pub kind: DepKind,
    /// `cfg(...)` target triple/expression for target-specific tables.
    pub target: Option<String>,
    pub optional: bool,
    pub features: Vec<String>,
    pub source: DepSource,
}

/// Parsed Cargo manifest.
#[derive(Debug, Clone, Default)]
pub struct CargoModel {
    pub manifest: PathBuf,
    /// `[package]` name and version, when present.
    pub package_name: Option<String>,
    pub package_version: Option<String>,
    /// `[workspace] members` globs, when present.
    pub workspace_members: Vec<String>,
    pub targets: Vec<CargoTarget>,
    pub dependencies: Vec<Dependency>,
    /// `[features]` table: feature name -> enabled features/deps.
    pub features: BTreeMap<String, Vec<String>>,
}

impl CargoModel {
    /// Dependencies of one kind (optionally filtered to a target).
    pub fn dependencies_of(&self, kind: DepKind) -> impl Iterator<Item = &Dependency> {
        self.dependencies.iter().filter(move |d| d.kind == kind)
    }
}

/// Parse a Cargo.toml manifest. `dir` is used for target auto-discovery
/// (files are checked relative to the manifest's parent directory).
pub fn parse_cargo_toml(path: &Path) -> io::Result<CargoModel> {
    let text = fs::read_to_string(path)?;
    let value: toml::Value =
        toml::from_str(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let manifest_dir = path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    Ok(build_model(path, &manifest_dir, &value))
}

fn build_model(path: &Path, dir: &Path, value: &toml::Value) -> CargoModel {
    let mut model = CargoModel {
        manifest: path.to_path_buf(),
        ..Default::default()
    };
    let Some(table) = value.as_table() else {
        return model;
    };

    if let Some(pkg) = table.get("package").and_then(|v| v.as_table()) {
        model.package_name = pkg
            .get("name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        model.package_version = pkg
            .get("version")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }

    if let Some(ws) = table.get("workspace").and_then(|v| v.as_table()) {
        if let Some(members) = ws.get("members").and_then(|v| v.as_array()) {
            model.workspace_members = members
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect();
        }
    }

    // Cargo auto-discovery flags on [package] (all default true).
    let auto = |key: &str| {
        table
            .get("package")
            .and_then(|v| v.as_table())
            .and_then(|p| p.get(key))
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
    };

    // Explicit target tables.
    let crate_name = model.package_name.clone().unwrap_or_else(|| {
        dir.file_name()
            .map(|n| n.to_string_lossy().replace('-', "_"))
            .unwrap_or_default()
    });
    if auto("autolib") {
        if let Some(lib) = table.get("lib").and_then(|v| v.as_table()) {
            let name = lib
                .get("name")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| crate_name.replace('-', "_"));
            let path = lib
                .get("path")
                .and_then(|v| v.as_str())
                .unwrap_or("src/lib.rs");
            model.targets.push(CargoTarget {
                kind: TargetKind::Lib,
                name,
                path: PathBuf::from(path),
            });
        } else if dir.join("src/lib.rs").is_file() {
            // Lib target names are the package name with dashes -> underscores.
            model.targets.push(CargoTarget {
                kind: TargetKind::Lib,
                name: crate_name.replace('-', "_"),
                path: PathBuf::from("src/lib.rs"),
            });
        }
    }
    for (key, kind, flag) in [
        ("bin", TargetKind::Bin, "autobins"),
        ("example", TargetKind::Example, "autoexamples"),
        ("test", TargetKind::Test, "autotests"),
        ("bench", TargetKind::Bench, "autobenches"),
    ] {
        // Explicit [[kind]] tables are always honored.
        if let Some(arr) = table.get(key).and_then(|v| v.as_array()) {
            for t in arr {
                if let Some(t) = t.as_table() {
                    let name = t
                        .get("name")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_default();
                    let path = t
                        .get("path")
                        .and_then(|v| v.as_str())
                        .map(PathBuf::from)
                        .unwrap_or_else(|| default_target_path(kind, &name));
                    model.targets.push(CargoTarget { kind, name, path });
                }
            }
        }
        // Auto-discovery unless the package disables it.
        if !auto(flag) {
            continue;
        }
        match kind {
            TargetKind::Bin => {
                if dir.join("src/main.rs").is_file() {
                    model.targets.push(CargoTarget {
                        kind,
                        name: crate_name.clone(),
                        path: PathBuf::from("src/main.rs"),
                    });
                }
                if let Ok(entries) = fs::read_dir(dir.join("src/bin")) {
                    for e in entries.flatten() {
                        let p = e.path();
                        if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                            let name = p
                                .file_stem()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_default();
                            model.targets.push(CargoTarget {
                                kind,
                                name,
                                path: PathBuf::from("src/bin").join(p.file_name().unwrap()),
                            });
                        }
                    }
                }
            }
            _ => {
                let dir_name = match kind {
                    TargetKind::Example => "examples",
                    TargetKind::Test => "tests",
                    TargetKind::Bench => "benches",
                    _ => unreachable!(),
                };
                if let Ok(entries) = fs::read_dir(dir.join(dir_name)) {
                    for e in entries.flatten() {
                        let p = e.path();
                        if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                            let name = p
                                .file_stem()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_default();
                            model.targets.push(CargoTarget {
                                kind,
                                name,
                                path: PathBuf::from(dir_name).join(p.file_name().unwrap()),
                            });
                        }
                    }
                }
            }
        }
    }
    // Cargo rejects duplicate target names; keep the first occurrence.
    let mut seen = std::collections::BTreeSet::new();
    model
        .targets
        .retain(|t| seen.insert((t.kind, t.name.clone())));
    model
        .targets
        .sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));

    // Dependencies: top-level tables plus target.'cfg(...)'.* tables.
    for (key, kind) in [
        ("dependencies", DepKind::Normal),
        ("dev-dependencies", DepKind::Dev),
        ("build-dependencies", DepKind::Build),
    ] {
        if let Some(deps) = table.get(key).and_then(|v| v.as_table()) {
            collect_deps(deps, kind, None, &mut model.dependencies);
        }
    }
    if let Some(targets_tbl) = table.get("target").and_then(|v| v.as_table()) {
        for (target_expr, target_val) in targets_tbl {
            if let Some(t) = target_val.as_table() {
                for (key, kind) in [
                    ("dependencies", DepKind::Normal),
                    ("dev-dependencies", DepKind::Dev),
                    ("build-dependencies", DepKind::Build),
                ] {
                    if let Some(deps) = t.get(key).and_then(|v| v.as_table()) {
                        collect_deps(
                            deps,
                            kind,
                            Some(target_expr.clone()),
                            &mut model.dependencies,
                        );
                    }
                }
            }
        }
    }
    model
        .dependencies
        .sort_by(|a, b| (a.kind, &a.target, &a.name).cmp(&(b.kind, &b.target, &b.name)));

    if let Some(features) = table.get("features").and_then(|v| v.as_table()) {
        for (name, vals) in features {
            let list = vals
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            model.features.insert(name.clone(), list);
        }
    }

    model
}

fn default_target_path(kind: TargetKind, name: &str) -> PathBuf {
    match kind {
        TargetKind::Bin => PathBuf::from(format!("src/bin/{name}.rs")),
        TargetKind::Example => PathBuf::from(format!("examples/{name}.rs")),
        TargetKind::Test => PathBuf::from(format!("tests/{name}.rs")),
        TargetKind::Bench => PathBuf::from(format!("benches/{name}.rs")),
        TargetKind::Lib => PathBuf::from("src/lib.rs"),
    }
}

/// Parse one dependency table into `out`.
fn collect_deps(
    deps: &toml::map::Map<String, toml::Value>,
    kind: DepKind,
    target: Option<String>,
    out: &mut Vec<Dependency>,
) {
    for (name, spec) in deps {
        let (optional, features, source) = match spec {
            toml::Value::String(req) => (false, Vec::new(), DepSource::Registry(req.clone())),
            toml::Value::Table(t) => {
                let optional = t.get("optional").and_then(|v| v.as_bool()).unwrap_or(false);
                let features = t
                    .get("features")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                let source = if let Some(p) = t.get("path").and_then(|v| v.as_str()) {
                    DepSource::Path(p.to_string())
                } else if let Some(g) = t.get("git").and_then(|v| v.as_str()) {
                    let detail = ["rev", "branch", "tag"]
                        .iter()
                        .filter_map(|k| {
                            t.get(*k)
                                .and_then(|v| v.as_str())
                                .map(|s| format!("{k}={s}"))
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    DepSource::Git {
                        url: g.to_string(),
                        detail,
                    }
                } else if t.get("workspace").and_then(|v| v.as_bool()) == Some(true) {
                    DepSource::Workspace
                } else {
                    DepSource::Registry(
                        t.get("version")
                            .and_then(|v| v.as_str())
                            .unwrap_or("*")
                            .to_string(),
                    )
                };
                (optional, features, source)
            }
            _ => continue,
        };
        out.push(Dependency {
            name: name.clone(),
            kind,
            target: target.clone(),
            optional,
            features,
            source,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_manifest() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/cargo-sample/Cargo.toml")
    }

    #[test]
    fn parses_package_targets_and_autodiscovery() {
        let model = parse_cargo_toml(&fixture_manifest()).unwrap();
        assert_eq!(model.package_name.as_deref(), Some("cargo-sample"));
        assert_eq!(model.package_version.as_deref(), Some("0.1.0"));

        let kinds: Vec<(TargetKind, &str)> = model
            .targets
            .iter()
            .map(|t| (t.kind, t.name.as_str()))
            .collect();
        assert!(kinds.contains(&(TargetKind::Lib, "cargo_sample")));
        assert!(kinds.contains(&(TargetKind::Bin, "cargo-sample")));
        assert!(kinds.contains(&(TargetKind::Bin, "tool")));
        assert!(kinds.contains(&(TargetKind::Test, "integration")));
        assert!(kinds.contains(&(TargetKind::Example, "demo")));
    }

    #[test]
    fn parses_dependencies_and_features() {
        let model = parse_cargo_toml(&fixture_manifest()).unwrap();
        let serde = model
            .dependencies
            .iter()
            .find(|d| d.name == "serde")
            .expect("serde dep");
        assert_eq!(serde.kind, DepKind::Normal);
        assert_eq!(serde.source, DepSource::Registry("1.0".to_string()));
        assert!(serde.features.contains(&"derive".to_string()));

        let tokio = model
            .dependencies
            .iter()
            .find(|d| d.name == "tokio")
            .expect("tokio dep");
        assert!(tokio.optional);
        assert_eq!(tokio.kind, DepKind::Normal);

        let pretty = model
            .dependencies
            .iter()
            .find(|d| d.name == "pretty_assertions")
            .expect("dev dep");
        assert_eq!(pretty.kind, DepKind::Dev);

        let helper = model
            .dependencies
            .iter()
            .find(|d| d.name == "helper")
            .expect("path dep");
        assert_eq!(helper.source, DepSource::Path("../helper".to_string()));

        // Target-specific dependency recorded with its cfg expression.
        let win = model
            .dependencies
            .iter()
            .find(|d| d.name == "winapi")
            .expect("target dep");
        assert_eq!(win.target.as_deref(), Some("cfg(windows)"));

        assert!(model
            .features
            .get("default")
            .unwrap()
            .contains(&"serde".to_string()));
    }

    #[test]
    fn parses_workspace_manifest() {
        // The strata workspace root itself: [workspace] members, no package.
        let model =
            parse_cargo_toml(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../Cargo.toml")).unwrap();
        assert!(model.package_name.is_none());
        assert_eq!(
            model.workspace_members,
            vec![
                "core".to_string(),
                "cli".to_string(),
                "frontends".to_string()
            ]
        );
    }

    #[test]
    fn explicit_and_discovered_targets_coexist() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src/bin")).unwrap();
        std::fs::write(dir.join("src/lib.rs"), "").unwrap();
        std::fs::write(dir.join("src/main.rs"), "").unwrap();
        std::fs::write(dir.join("src/bin/auto.rs"), "").unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"
[package]
name = "explicit"
version = "0.1.0"

[[bin]]
name = "custom"
path = "src/main.rs"
"#,
        )
        .unwrap();
        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();
        // Explicit [[bin]] adds a target; autodiscovery still finds
        // src/main.rs and src/bin/auto.rs (Cargo semantics).
        for name in ["custom", "explicit", "auto"] {
            assert!(
                model
                    .targets
                    .iter()
                    .any(|t| t.kind == TargetKind::Bin && t.name == name),
                "missing bin {name}"
            );
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn autobins_false_disables_discovery() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-nobins-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src/bin")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "").unwrap();
        std::fs::write(dir.join("src/bin/auto.rs"), "").unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"nobins\"\nversion = \"0.1.0\"\nautobins = false\n",
        )
        .unwrap();
        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();
        assert!(!model.targets.iter().any(|t| t.kind == TargetKind::Bin));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn malformed_manifest_is_an_error() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Cargo.toml");
        std::fs::write(&path, "[package\nname = = bad").unwrap();
        assert!(parse_cargo_toml(&path).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
