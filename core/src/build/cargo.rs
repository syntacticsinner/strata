//! Cargo.toml build-model parsing (roadmap item 2.4).
//!
//! Parses the documented subset of a Cargo manifest into a
//! [`CargoModel`]: package metadata, workspace members, targets
//! (lib/bins/examples/tests/benches — explicit tables plus Cargo's
//! auto-discovery rules), dependencies (normal/dev/build, target-specific,
//! optional, path/git/workspace sources), features, target
//! `required-features` gating, `[patch.<registry>]` overrides (applied
//! to matching registry dependencies by package name and registry —
//! deps' `registry = "..."` keys select the patched registry, with
//! version-requirement compatibility approximated via the patch
//! requirement's minimum version and unused patches reported in
//! [`CargoModel::unused_patches`]), and `[profile.<name>]` scalar
//! settings. Alternate-registry *names* (from `.cargo/config`) are kept
//! verbatim and never resolved to URLs.
//!
//! Workspace inheritance is resolved one level deep: `dep.workspace =
//! true` specs inherit source/features/optional from the nearest
//! ancestor manifest's `[workspace.dependencies]` (or the manifest's own
//! `[workspace]` tables for a root package), and `package.<field> =
//! { workspace = true }` inherits `[workspace.package].<field>` —
//! `version`, `edition`, and `rust-version` get dedicated fields, and
//! any other field lands in [`CargoModel::package_inherited`] (strings
//! verbatim; arrays/tables/scalars rendered).
//! Membership in `members`/`exclude` is not verified, `package.workspace`
//! path pointers are honored, member-side `features` union with the
//! workspace entry's, and workspace `path` dependencies are re-rooted at
//! the workspace directory. Dependency renames (`alias = { package =
//! "real", ... }`) are modeled via [`Dependency::package`]; for
//! `workspace = true` deps the rename comes from the workspace entry
//! (Cargo ignores a member-side `package` key there). Deps that cannot
//! be resolved keep [`DepSource::Workspace`].
//!
//! Version requirements (`DepSource::Registry` strings) are parsed by
//! the private `version_req` module for patch compatibility checks:
//! caret (bare), tilde, exact, wildcard, and comparator-set forms;
//! pre-release metadata is ignored.
//!
//! Unknown keys are ignored rather than rejected: Cargo manifests evolve
//! faster than this parser, and partial models are more useful than hard
//! failures. Fields that *are* modeled but malformed produce an error.

use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Maximum byte length of a `[workspace] members`/`exclude` glob
/// pattern. Longer patterns are ignored: real globs are short, and the
/// bound keeps hostile manifests from forcing superlinear matcher work
/// (roadmap 4.4).
const MAX_GLOB_PATTERN_LEN: usize = 1024;

/// Maximum directory expansions `descend_members` performs across
/// *all* member patterns of one manifest. `**` components enumerate
/// the directory tree, so nested `**` patterns are exponential in
/// tree size without a budget; the budget is shared so a manifest
/// cannot multiply it with pattern count. Legit workspaces stay far
/// below this.
const MAX_MEMBER_EXPANSIONS: usize = 50_000;

/// Maximum `members`/`exclude` glob patterns evaluated per manifest.
/// Both lists are attacker-controlled arrays; without a count bound
/// the per-pattern budgets above still multiply by list length.
const MAX_GLOB_PATTERNS: usize = 256;

/// Maximum `exclude`-pattern match evaluations per manifest
/// (AUDIT-BUILD-013). `is_excluded_rel` runs once per descended node
/// and scans up to `MAX_GLOB_PATTERNS` entries, so node-count and
/// pattern-count caps alone still allow ~12.8M matcher calls on a
/// crafted manifest. This separate counter bounds total exclude work
/// without charging it against the member-expansion budget (legit
/// workspaces with modest exclude lists must not starve member
/// resolution). On exhaustion remaining patterns are treated as
/// non-matching — fail-open inclusion, since the `Cargo.toml` probe
/// still filters non-packages.
const MAX_EXCLUDE_EVALUATIONS: usize = 250_000;

/// A Cargo build target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CargoTarget {
    pub kind: TargetKind,
    pub name: String,
    /// Path relative to the manifest directory.
    pub path: PathBuf,
    /// `required-features` gating: the target builds only when all listed
    /// features are enabled. Empty for auto-discovered targets.
    pub required_features: Vec<String>,
}

/// Kind of Cargo target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum DepSource {
    /// crates.io version requirement (the `version` field).
    Registry(String),
    /// `path = "..."`.
    Path(String),
    /// `git = "..."` (optional `rev`/`branch`/`tag` recorded in `detail`).
    Git { url: String, detail: String },
    /// `workspace = true` that could not be resolved against a workspace
    /// root's `[workspace.dependencies]`.
    Workspace,
}

/// A single dependency entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Dependency {
    /// Dependency key — the local name the crate is imported under.
    pub name: String,
    /// Actual package name when the entry renames the dependency
    /// (`alias = { package = "real", ... }`); `None` when `name` is the
    /// package name. For `workspace = true` deps this comes from the
    /// `[workspace.dependencies]` entry — Cargo ignores a member-side
    /// `package` key there (rust-lang/cargo#14673).
    pub package: Option<String>,
    pub kind: DepKind,
    /// `cfg(...)` target triple/expression for target-specific tables.
    pub target: Option<String>,
    pub optional: bool,
    pub features: Vec<String>,
    pub source: DepSource,
    /// `registry = "..."` alternate registry (name or index URL) for
    /// registry-sourced deps; `None` means crates.io. Registry *names*
    /// require `.cargo/config` resolution and are kept verbatim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry: Option<String>,
    /// `workspace = true` resolved against `[workspace.dependencies]`.
    pub workspace_inherited: bool,
    /// `[patch.<registry>]` entry overriding this dependency's source,
    /// when one matches (registry deps only; matched by package name).
    pub patch: Option<Patch>,
    /// Whether the applied patch's version requirement is compatible
    /// with this dependency's version requirement, evaluated as
    /// "the patch requirement's minimum version satisfies the dep
    /// requirement" (see [`version_req`]). `None` when not evaluable:
    /// no patch applied, the patch source carries no version
    /// requirement (path/git patches), or either requirement fails to
    /// parse.
    pub patch_version_compatible: Option<bool>,
}

/// A `[patch.<registry>]` entry overriding where a dependency resolves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Patch {
    /// Registry being patched (`crates-io` or a registry URL).
    pub registry: String,
    /// Crate name being patched (the table key).
    pub name: String,
    /// Replacement source.
    pub source: DepSource,
}

/// Parsed Cargo manifest.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CargoModel {
    pub manifest: PathBuf,
    /// `[package]` name and version, when present.
    pub package_name: Option<String>,
    pub package_version: Option<String>,
    /// `[package] edition` and `rust-version`, when present (literal or
    /// inherited from `[workspace.package]`).
    pub package_edition: Option<String>,
    pub package_rust_version: Option<String>,
    /// Other `package.<field> = { workspace = true }` fields resolved
    /// from `[workspace.package]` (e.g. `license`, `repository`,
    /// `description`); non-string values are rendered (arrays/inline
    /// tables/scalars) via [`render_value`].
    pub package_inherited: BTreeMap<String, String>,
    /// `[workspace] members` globs, when present.
    pub workspace_members: Vec<String>,
    /// `[workspace] exclude` entries, verbatim.
    pub workspace_exclude: Vec<String>,
    /// Member patterns resolved to package directories (contain a
    /// `Cargo.toml`), as manifest-dir-relative paths, sorted/deduped.
    pub workspace_member_dirs: Vec<PathBuf>,
    /// `members` entries that resolved to no package directory.
    pub workspace_unmatched_members: Vec<String>,
    pub targets: Vec<CargoTarget>,
    pub dependencies: Vec<Dependency>,
    /// `[features]` table: feature name -> enabled features/deps.
    pub features: BTreeMap<String, Vec<String>>,
    /// `[patch.<registry>]` entries, sorted by (registry, name).
    pub patches: Vec<Patch>,
    /// `[patch.<registry>]` entries that matched no dependency —
    /// Cargo warns about these as unused patches. Matching is by
    /// package name against this manifest's dependencies only
    /// (workspace-wide patch use across member manifests is not
    /// modeled).
    pub unused_patches: Vec<Patch>,
    /// `[profile.<name>]` build profiles: setting name -> scalar value
    /// rendered as a string.
    pub profiles: BTreeMap<String, BTreeMap<String, String>>,
    /// `[profile.<name>.package.<spec>]` and
    /// `[profile.<name>.build-override]` overrides: profile name ->
    /// override key (`package:<spec>` or `build-override`) -> scalar
    /// settings.
    pub profile_overrides: BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>>,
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
    let mut model = build_model(path, &manifest_dir, &value);
    resolve_workspace_inheritance(&mut model, &value);
    apply_patches(&mut model);
    Ok(model)
}

/// The registry a dependency resolves from, normalized for patch
/// matching: deps without `registry` (and deps naming the crates.io
/// index URL directly) resolve from `crates-io`; other values are kept
/// verbatim (registry names are not resolved to URLs — `.cargo/config`
/// registries are unmodeled).
fn dep_registry_key(dep: &Dependency) -> &str {
    match dep.registry.as_deref() {
        None => "crates-io",
        Some(
            "https://github.com/rust-lang/crates.io-index" | "sparse+https://index.crates.io/",
        ) => "crates-io",
        Some(other) => other,
    }
}

/// Apply `[patch.<registry>]` entries to registry-sourced dependencies.
///
/// Cargo matches patches by package name against deps resolved from the
/// patched registry; only `DepSource::Registry` deps are eligible, and a
/// patch applies when its registry key equals the dep's
/// [`dep_registry_key`] (`crates-io` for unqualified deps, otherwise the
/// dep's verbatim `registry` value). For each applied patch,
/// [`Dependency::patch_version_compatible`] records whether the patch's
/// version requirement can satisfy the dependency's requirement
/// (approximated by the patch requirement's minimum version — see
/// [`version_req`]). Patches matching no dependency are collected into
/// [`CargoModel::unused_patches`].
fn apply_patches(model: &mut CargoModel) {
    for dep in &mut model.dependencies {
        if !matches!(dep.source, DepSource::Registry(_)) {
            continue;
        }
        let package = dep.package.as_deref().unwrap_or(&dep.name);
        let registry = dep_registry_key(dep);
        if let Some(patch) = model
            .patches
            .iter()
            .find(|p| p.registry == registry && p.name == package)
            .cloned()
        {
            dep.patch_version_compatible = patch_version_compatible(dep, &patch);
            dep.patch = Some(patch);
        }
    }
    model.unused_patches = model
        .patches
        .iter()
        .filter(|p| {
            !model.dependencies.iter().any(|d| {
                d.patch
                    .as_ref()
                    .is_some_and(|dp| dp.registry == p.registry && dp.name == p.name)
            })
        })
        .cloned()
        .collect();
}

/// Evaluate whether `patch` can satisfy `dep`'s version requirement.
/// Only registry patches carry a version requirement; path/git patches
/// resolve to whatever version their manifest declares, which is not
/// modeled → `None`.
fn patch_version_compatible(dep: &Dependency, patch: &Patch) -> Option<bool> {
    let (DepSource::Registry(dep_req), DepSource::Registry(patch_req)) =
        (&dep.source, &patch.source)
    else {
        return None;
    };
    let dep_req = version_req::parse(dep_req)?;
    let patch_min = version_req::min_version(&version_req::parse(patch_req)?)?;
    Some(dep_req.accepts(patch_min))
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
        model.package_edition = pkg
            .get("edition")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        model.package_rust_version = pkg
            .get("rust-version")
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
        if let Some(exclude) = ws.get("exclude").and_then(|v| v.as_array()) {
            model.workspace_exclude = exclude
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect();
        }
    }
    if !model.workspace_members.is_empty() {
        let (dirs, unmatched) =
            resolve_workspace_members(dir, &model.workspace_members, &model.workspace_exclude);
        model.workspace_member_dirs = dirs;
        model.workspace_unmatched_members = unmatched;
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
                required_features: str_list(lib.get("required-features")),
            });
        } else if dir.join("src/lib.rs").is_file() {
            // Lib target names are the package name with dashes -> underscores.
            model.targets.push(CargoTarget {
                kind: TargetKind::Lib,
                name: crate_name.replace('-', "_"),
                path: PathBuf::from("src/lib.rs"),
                required_features: Vec::new(),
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
                    model.targets.push(CargoTarget {
                        kind,
                        name,
                        path,
                        required_features: str_list(t.get("required-features")),
                    });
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
                        required_features: Vec::new(),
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
                                required_features: Vec::new(),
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
                                required_features: Vec::new(),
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

    // `[patch.<registry>]` tables: dep specs parsed with the same rules
    // as `[dependencies]` (kind is meaningless for patches).
    if let Some(patch) = table.get("patch").and_then(|v| v.as_table()) {
        for (registry, deps) in patch {
            if let Some(deps) = deps.as_table() {
                let mut parsed = Vec::new();
                collect_deps(deps, DepKind::Normal, None, &mut parsed);
                for d in parsed {
                    model.patches.push(Patch {
                        registry: registry.clone(),
                        name: d.name,
                        source: d.source,
                    });
                }
            }
        }
    }
    model
        .patches
        .sort_by(|a, b| (&a.registry, &a.name).cmp(&(&b.registry, &b.name)));

    // `[profile.<name>]` tables: scalar settings plus `package.<spec>`
    // and `build-override` override subtables (opt-level, debug, lto,
    // codegen-units, panic, ...).
    if let Some(profiles) = table.get("profile").and_then(|v| v.as_table()) {
        for (name, settings) in profiles {
            if let Some(t) = settings.as_table() {
                let mut map = BTreeMap::new();
                let mut overrides: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
                for (k, v) in t {
                    if k == "package" {
                        if let Some(pkgs) = v.as_table() {
                            for (spec, psettings) in pkgs {
                                if let Some(m) = scalar_settings(psettings) {
                                    overrides.insert(format!("package:{spec}"), m);
                                }
                            }
                        }
                    } else if k == "build-override" {
                        if let Some(m) = scalar_settings(v) {
                            overrides.insert("build-override".to_string(), m);
                        }
                    } else if let Some(s) = scalar_string(v) {
                        map.insert(k.clone(), s);
                    }
                }
                model.profiles.insert(name.clone(), map);
                if !overrides.is_empty() {
                    model.profile_overrides.insert(name.clone(), overrides);
                }
            }
        }
    }

    model
}

/// Collect scalar settings from a TOML table; `None` when `v` is not a
/// table or contains no scalar entries.
fn scalar_settings(v: &toml::Value) -> Option<BTreeMap<String, String>> {
    let t = v.as_table()?;
    let map: BTreeMap<String, String> = t
        .iter()
        .filter_map(|(k, v)| scalar_string(v).map(|s| (k.clone(), s)))
        .collect();
    (!map.is_empty()).then_some(map)
}

/// Render a scalar TOML value as a string; tables and arrays return
/// `None` (not modeled for profile settings).
fn scalar_string(v: &toml::Value) -> Option<String> {
    match v {
        toml::Value::String(s) => Some(s.clone()),
        toml::Value::Integer(i) => Some(i.to_string()),
        toml::Value::Float(f) => Some(f.to_string()),
        toml::Value::Boolean(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Resolve `workspace = true` specs in `model` against the workspace
/// root's `[workspace.dependencies]` and `[workspace.package]` tables.
/// `member` is the manifest's parsed TOML (for `package.workspace`
/// pointers and `package.version = { workspace = true }`).
fn resolve_workspace_inheritance(model: &mut CargoModel, member: &toml::Value) {
    let Some(ws_path) = workspace_manifest_path(model, member) else {
        return;
    };
    let ws_value = if ws_path == model.manifest {
        member.clone()
    } else {
        let Ok(text) = fs::read_to_string(&ws_path) else {
            return;
        };
        let Ok(value) = toml::from_str::<toml::Value>(&text) else {
            return;
        };
        value
    };
    let Some(ws_table) = ws_value.get("workspace").and_then(|v| v.as_table()) else {
        return;
    };
    let ws_dir = ws_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));

    // `[workspace.dependencies]` parsed with the same rules as member
    // dep tables; looked up by table key.
    let mut ws_deps: BTreeMap<String, Dependency> = BTreeMap::new();
    if let Some(deps) = ws_table.get("dependencies").and_then(|v| v.as_table()) {
        let mut parsed = Vec::new();
        collect_deps(deps, DepKind::Normal, None, &mut parsed);
        for d in parsed {
            ws_deps.insert(d.name.clone(), d);
        }
    }

    for dep in &mut model.dependencies {
        if dep.source != DepSource::Workspace {
            continue;
        }
        let Some(ws_dep) = ws_deps.get(&dep.name) else {
            continue;
        };
        // Member-side features union with the workspace entry's;
        // `optional` is inherited or set by either side.
        let mut features = ws_dep.features.clone();
        for f in &dep.features {
            if !features.contains(f) {
                features.push(f.clone());
            }
        }
        features.sort();
        features.dedup();
        let mut source = ws_dep.source.clone();
        // Workspace `path` deps are relative to the workspace root.
        if let DepSource::Path(p) = &source {
            if ws_dir != model.manifest.parent().unwrap_or(Path::new("")) {
                source = DepSource::Path(ws_dir.join(p).to_string_lossy().into_owned());
            }
        }
        dep.source = source;
        dep.optional = dep.optional || ws_dep.optional;
        dep.features = features;
        dep.workspace_inherited = true;
        // Cargo ignores a member-side `package` key on `workspace =
        // true` deps and looks the entry up by table key only; the
        // effective rename comes from the workspace entry.
        dep.package = ws_dep.package.clone();
        dep.registry = ws_dep.registry.clone();
    }

    // `package.<field> = { workspace = true }` inherits
    // `[workspace.package].<field>` for the modeled string fields.
    if model.package_version.is_none() {
        model.package_version = workspace_package_field(member, ws_table, "version");
    }
    if model.package_edition.is_none() {
        model.package_edition = workspace_package_field(member, ws_table, "edition");
    }
    if model.package_rust_version.is_none() {
        model.package_rust_version = workspace_package_field(member, ws_table, "rust-version");
    }

    // Any other `package.<field> = { workspace = true }` whose
    // `[workspace.package]` value is a string is recorded verbatim.
    if let (Some(pkg), Some(ws_pkg)) = (
        member.get("package").and_then(|p| p.as_table()),
        ws_table.get("package").and_then(|p| p.as_table()),
    ) {
        for (key, val) in pkg {
            if matches!(key.as_str(), "version" | "edition" | "rust-version") {
                continue;
            }
            let is_inherited = val
                .as_table()
                .and_then(|t| t.get("workspace"))
                .and_then(|v| v.as_bool())
                == Some(true);
            if !is_inherited {
                continue;
            }
            if let Some(v) = ws_pkg.get(key) {
                model.package_inherited.insert(key.clone(), render_value(v));
            }
        }
    }
}

/// Resolve `package.<key> = { workspace = true }` in the member manifest
/// against `[workspace.package].<key>`; returns the inherited string.
fn workspace_package_field(
    member: &toml::Value,
    ws_table: &toml::map::Map<String, toml::Value>,
    key: &str,
) -> Option<String> {
    let inherited = member
        .get("package")
        .and_then(|p| p.get(key))
        .and_then(|v| v.as_table())
        .and_then(|t| t.get("workspace"))
        .and_then(|v| v.as_bool())
        == Some(true);
    if !inherited {
        return None;
    }
    ws_table
        .get("package")
        .and_then(|p| p.as_table())
        .and_then(|p| p.get(key))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

/// Locate the manifest whose `[workspace]` tables govern `model`:
/// the manifest itself when it has `[workspace]` or `package.workspace`
/// points at a root, otherwise the nearest ancestor `Cargo.toml`
/// containing `[workspace]`.
fn workspace_manifest_path(model: &CargoModel, member: &toml::Value) -> Option<PathBuf> {
    let own_dir = model
        .manifest
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    if member.get("workspace").is_some() {
        return Some(model.manifest.clone());
    }
    if let Some(rel) = member
        .get("package")
        .and_then(|p| p.get("workspace"))
        .and_then(|v| v.as_str())
    {
        return Some(own_dir.join(rel).join("Cargo.toml"));
    }
    let mut dir = own_dir.clone();
    loop {
        let candidate = dir.join("Cargo.toml");
        if candidate != model.manifest && candidate.is_file() {
            if let Ok(text) = fs::read_to_string(&candidate) {
                if let Ok(value) = toml::from_str::<toml::Value>(&text) {
                    if value.get("workspace").is_some() {
                        return Some(candidate);
                    }
                }
            }
        }
        if !dir.pop() {
            return None;
        }
    }
}

/// Render a `[workspace.package]` value for
/// [`CargoModel::package_inherited`]: strings verbatim, arrays and
/// tables in TOML-ish inline form, scalars via `Display`.
fn render_value(v: &toml::Value) -> String {
    match v {
        toml::Value::String(s) => s.clone(),
        toml::Value::Array(items) => {
            let rendered: Vec<String> = items.iter().map(|i| i.to_string()).collect();
            format!("[{}]", rendered.join(", "))
        }
        toml::Value::Table(table) => {
            let rendered: Vec<String> = table.iter().map(|(k, v)| format!("{k} = {v}")).collect();
            format!("{{ {} }}", rendered.join(", "))
        }
        other => other.to_string(),
    }
}

/// String array from a TOML value (`required-features`, feature lists).
fn str_list(v: Option<&toml::Value>) -> Vec<String> {
    v.and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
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
        let (optional, package, features, registry, source) = match spec {
            toml::Value::String(req) => (
                false,
                None,
                Vec::new(),
                None,
                DepSource::Registry(req.clone()),
            ),
            toml::Value::Table(t) => {
                let optional = t.get("optional").and_then(|v| v.as_bool()).unwrap_or(false);
                let package = t
                    .get("package")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                let features = t
                    .get("features")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                let registry = t
                    .get("registry")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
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
                (optional, package, features, registry, source)
            }
            _ => continue,
        };
        out.push(Dependency {
            name: name.clone(),
            package,
            kind,
            target: target.clone(),
            optional,
            features,
            source,
            registry,
            workspace_inherited: false,
            patch: None,
            patch_version_compatible: None,
        });
    }
}

/// Resolve `[workspace] members` globs against the filesystem.
///
/// Patterns expand component-wise relative to `base` (`*`/`?`/`[...]`
/// within a component, `**` spanning directories, `.`/empty components
/// ignored, `..` rejected). Hidden directories (dot-prefixed) are not
/// descended into. Matches excluded by `exclude` patterns or lacking a
/// `Cargo.toml` are not members. Returns (member dirs as base-relative
/// paths, member patterns matching no package).
fn resolve_workspace_members(
    base: &Path,
    members: &[String],
    exclude: &[String],
) -> (Vec<PathBuf>, Vec<String>) {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut unmatched = Vec::new();
    // One expansion budget shared across all member patterns — a
    // manifest cannot multiply the bound with pattern count. The
    // exclude-evaluation budget is likewise shared across patterns.
    let mut budget = MAX_MEMBER_EXPANSIONS;
    let mut exclude_budget = MAX_EXCLUDE_EVALUATIONS;
    for (i, pat) in members.iter().enumerate() {
        if i >= MAX_GLOB_PATTERNS || pat.len() > MAX_GLOB_PATTERN_LEN || budget == 0 {
            unmatched.push(pat.clone());
            continue;
        }
        let found = expand_member_pattern(base, pat, exclude, &mut budget, &mut exclude_budget);
        let packages: Vec<PathBuf> = found
            .into_iter()
            .filter(|rel| base.join(rel).join("Cargo.toml").is_file())
            .collect();
        if packages.is_empty() {
            unmatched.push(pat.clone());
        } else {
            dirs.extend(packages);
        }
    }
    dirs.sort();
    dirs.dedup();
    (dirs, unmatched)
}

/// Expand one member pattern to base-relative directory paths.
fn expand_member_pattern(
    base: &Path,
    pattern: &str,
    exclude: &[String],
    budget: &mut usize,
    exclude_budget: &mut usize,
) -> Vec<PathBuf> {
    let comps: Vec<&str> = pattern
        .split('/')
        .filter(|c| !c.is_empty() && *c != ".")
        .collect();
    let mut out = Vec::new();
    if comps.is_empty() {
        // "." or "" refers to the workspace root itself.
        if !is_excluded_rel(Path::new(""), exclude, exclude_budget) {
            out.push(PathBuf::new());
        }
        return out;
    }
    descend_members(
        base,
        Path::new(""),
        &comps,
        0,
        exclude,
        &mut out,
        budget,
        exclude_budget,
    );
    out
}

#[allow(clippy::too_many_arguments)]
fn descend_members(
    dir: &Path,
    rel: &Path,
    comps: &[&str],
    idx: usize,
    exclude: &[String],
    out: &mut Vec<PathBuf>,
    budget: &mut usize,
    exclude_budget: &mut usize,
) {
    if *budget == 0 {
        return;
    }
    *budget -= 1;
    if !rel.as_os_str().is_empty() && is_excluded_rel(rel, exclude, exclude_budget) {
        return;
    }
    if idx == comps.len() {
        out.push(rel.to_path_buf());
        return;
    }
    let comp = comps[idx];
    if comp == "**" {
        // `**` matches zero or more directories.
        descend_members(
            dir,
            rel,
            comps,
            idx + 1,
            exclude,
            out,
            budget,
            exclude_budget,
        );
        if let Ok(entries) = fs::read_dir(dir) {
            for e in entries.flatten() {
                let name = e.file_name();
                let name = name.to_string_lossy();
                if e.path().is_dir() && !name.starts_with('.') {
                    descend_members(
                        &e.path(),
                        &rel.join(name.as_ref()),
                        comps,
                        idx,
                        exclude,
                        out,
                        budget,
                        exclude_budget,
                    );
                }
            }
        }
        return;
    }
    if comp == ".." {
        return; // member patterns must not escape the workspace root
    }
    if is_glob(comp) {
        if let Ok(entries) = fs::read_dir(dir) {
            for e in entries.flatten() {
                let name = e.file_name();
                let name = name.to_string_lossy();
                if e.path().is_dir() && !name.starts_with('.') && glob_component_match(comp, &name)
                {
                    descend_members(
                        &e.path(),
                        &rel.join(name.as_ref()),
                        comps,
                        idx + 1,
                        exclude,
                        out,
                        budget,
                        exclude_budget,
                    );
                }
            }
        }
    } else {
        let child = dir.join(comp);
        if child.is_dir() {
            descend_members(
                &child,
                &rel.join(comp),
                comps,
                idx + 1,
                exclude,
                out,
                budget,
                exclude_budget,
            );
        }
    }
}

/// Whether a base-relative member path matches any `exclude` pattern.
/// `budget` meters total pattern evaluations across the whole member
/// resolution (AUDIT-BUILD-013); on exhaustion remaining patterns are
/// treated as non-matching (fail-open — the `Cargo.toml` probe still
/// filters non-packages).
fn is_excluded_rel(rel: &Path, exclude: &[String], budget: &mut usize) -> bool {
    let rel_str = rel.to_string_lossy().replace('\\', "/");
    for pat in exclude.iter().take(MAX_GLOB_PATTERNS) {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let pat = pat.trim_end_matches('/');
        if pat.len() <= MAX_GLOB_PATTERN_LEN && glob_path_match(pat, &rel_str) {
            return true;
        }
    }
    false
}

/// Match a `/`-separated glob pattern against a `/`-separated path.
/// `**` matches zero or more whole components.
pub(crate) fn glob_path_match(pat: &str, path: &str) -> bool {
    let p: Vec<&str> = pat.split('/').collect();
    let s: Vec<&str> = path.split('/').collect();
    path_components_match(&p, &s)
}

fn path_components_match(p: &[&str], s: &[&str]) -> bool {
    // Memoized recursion: `**` tries every split of the remaining path
    // components, which is exponential without the (pi, si) cache —
    // hostile `exclude`/`members` patterns could otherwise hang
    // analysis (roadmap 4.4). `pi` strictly increases on every
    // recursion, so the depth is bounded by the pattern's component
    // count (itself capped by MAX_GLOB_PATTERN_LEN upstream).
    fn go(
        p: &[&str],
        s: &[&str],
        pi: usize,
        si: usize,
        memo: &mut HashMap<(usize, usize), bool>,
    ) -> bool {
        if let Some(&r) = memo.get(&(pi, si)) {
            return r;
        }
        let r = if pi == p.len() {
            si == s.len()
        } else if p[pi] == "**" {
            (si..=s.len()).any(|i| go(p, s, pi + 1, i, memo))
        } else {
            si < s.len() && glob_component_match(p[pi], s[si]) && go(p, s, pi + 1, si + 1, memo)
        };
        memo.insert((pi, si), r);
        r
    }
    go(p, s, 0, 0, &mut HashMap::new())
}

/// Whether `comp` contains glob metacharacters.
fn is_glob(comp: &str) -> bool {
    comp.contains('*') || comp.contains('?') || comp.contains('[')
}

/// Match one path component against a glob pattern supporting `*`
/// (any sequence), `?` (one char), and `[...]` (char class with `!` or
/// `^` negation and `a-z` ranges).
fn glob_component_match(pat: &str, name: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let n: Vec<char> = name.chars().collect();
    comp_match(&p, &n)
}

fn comp_match(p: &[char], n: &[char]) -> bool {
    // Iterative wildcard match with backtracking on the last `*`:
    // `*` (any sequence), `?` (one char), `[...]` classes, literals.
    // The recursive formulation was exponential on patterns like
    // `*a*a*a*…` — hostile `members`/`exclude` globs could hang
    // analysis (roadmap 4.4). This runs in O(p·n) with no recursion.
    let mut pi = 0usize;
    let mut ni = 0usize;
    // Position after the most recent `*` run, and how many name chars
    // it has consumed so far (`usize::MAX` = no star seen).
    let mut star_p = usize::MAX;
    let mut star_n = 0usize;
    while ni < n.len() {
        if pi < p.len() {
            match p[pi] {
                '*' => {
                    while pi < p.len() && p[pi] == '*' {
                        pi += 1;
                    }
                    star_p = pi;
                    star_n = ni;
                    continue;
                }
                '?' => {
                    pi += 1;
                    ni += 1;
                    continue;
                }
                '[' => {
                    let sub = &p[pi + 1..];
                    match parse_char_class(sub) {
                        Some((class, rest)) if class_contains(&class, n[ni]) => {
                            pi = pi + 1 + (sub.len() - rest.len());
                            ni += 1;
                            continue;
                        }
                        Some(_) => {}
                        // Unterminated `[`: literal match, as before.
                        None if n[ni] == '[' => {
                            pi += 1;
                            ni += 1;
                            continue;
                        }
                        None => {}
                    }
                }
                c if n[ni] == c => {
                    pi += 1;
                    ni += 1;
                    continue;
                }
                _ => {}
            }
        }
        // Mismatch or pattern exhausted: retry with the last `*`
        // consuming one more character.
        if star_p != usize::MAX {
            star_n += 1;
            ni = star_n;
            pi = star_p;
        } else {
            return false;
        }
    }
    // Whatever remains of the pattern must be all stars.
    p[pi.min(p.len())..].iter().all(|&c| c == '*')
}

/// Parse a `[...]` char class starting after the `[`. Returns the class
/// description and the pattern remainder after `]`, or `None` if
/// unterminated.
fn parse_char_class(p: &[char]) -> Option<(CharClass, &[char])> {
    let mut i = 0;
    let negated = matches!(p.first(), Some('!') | Some('^'));
    if negated {
        i += 1;
    }
    // A ']' immediately after '[' or '[!' is a literal member.
    let mut items = Vec::new();
    let mut first = true;
    while i < p.len() {
        let c = p[i];
        if c == ']' && !first {
            return Some((CharClass { negated, items }, &p[i + 1..]));
        }
        first = false;
        if c == '\\' && i + 1 < p.len() {
            items.push((p[i + 1], p[i + 1]));
            i += 2;
            continue;
        }
        if i + 2 < p.len() && p[i + 1] == '-' && p[i + 2] != ']' {
            items.push((p[i], p[i + 2]));
            i += 3;
        } else {
            items.push((c, c));
            i += 1;
        }
    }
    None
}

struct CharClass {
    negated: bool,
    /// Inclusive (lo, hi) ranges.
    items: Vec<(char, char)>,
}

fn class_contains(class: &CharClass, c: char) -> bool {
    let hit = class.items.iter().any(|(lo, hi)| *lo <= c && c <= *hi);
    hit != class.negated
}

/// Semantic-version requirement parsing for Cargo dependency specs
/// (`DepSource::Registry` strings). Supports the common requirement
/// forms: caret (bare versions — Cargo's default), tilde `~`,
/// exact `=`, wildcards `*`/`1.*`/`1.2.*`, explicit comparators
/// `>=`/`<=`/`>`/`<`/`=` (comma-separated sets), and `*`.
/// Pre-release and build metadata are ignored.
mod version_req {
    /// `major.minor.patch`; missing components default to 0.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    pub struct SemVer {
        pub major: u64,
        pub minor: u64,
        pub patch: u64,
    }

    /// Number of components written in the requirement (`1` → major
    /// only, `1.2` → major.minor, `1.2.3` → full). Used for caret/tilde
    /// upper bounds on all-zero bases.
    #[derive(Debug, Clone, Copy)]
    struct Precision(u8);

    #[derive(Debug, Clone, Copy)]
    enum Comparator {
        Any,
        Exact(SemVer),
        Caret { base: SemVer, prec: Precision },
        Tilde { base: SemVer, prec: Precision },
        Wildcard { base: SemVer, prec: Precision },
        Gt(SemVer),
        Lt(SemVer),
        Gte(SemVer),
        Lte(SemVer),
    }

    /// A parsed version requirement: all comparators must hold.
    #[derive(Debug, Clone)]
    pub struct VersionReq {
        comparators: Vec<Comparator>,
    }

    impl VersionReq {
        /// Whether `v` satisfies every comparator.
        pub fn accepts(&self, v: SemVer) -> bool {
            self.comparators.iter().all(|c| c.accepts(v))
        }
    }

    impl Comparator {
        fn accepts(&self, v: SemVer) -> bool {
            match *self {
                Comparator::Any => true,
                Comparator::Exact(b) => v == b,
                Comparator::Caret { base, prec } => v >= base && v < caret_upper(base, prec),
                Comparator::Tilde { base, prec } => v >= base && v < tilde_upper(base, prec),
                Comparator::Wildcard { base, prec } => v >= base && v < wildcard_upper(base, prec),
                Comparator::Gt(b) => v > b,
                Comparator::Lt(b) => v < b,
                Comparator::Gte(b) => v >= b,
                Comparator::Lte(b) => v <= b,
            }
        }
    }

    /// Parse `major[.minor[.patch]]` ignoring pre-release/build
    /// suffixes. Returns the version and component count.
    fn parse_partial(s: &str) -> Option<(SemVer, Precision)> {
        let core = s.split(['-', '+']).next().unwrap_or(s);
        let parts: Vec<&str> = core.split('.').collect();
        if parts.is_empty() || parts.len() > 3 || parts.iter().any(|p| p.is_empty()) {
            return None;
        }
        let nums: Vec<u64> = parts
            .iter()
            .map(|p| p.parse().ok())
            .collect::<Option<_>>()?;
        Some((
            SemVer {
                major: nums[0],
                minor: nums.get(1).copied().unwrap_or(0),
                patch: nums.get(2).copied().unwrap_or(0),
            },
            Precision(nums.len() as u8),
        ))
    }

    /// Parse a full version requirement string.
    pub fn parse(req: &str) -> Option<VersionReq> {
        let mut comparators = Vec::new();
        for part in req.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            comparators.push(parse_comparator(part)?);
        }
        if comparators.is_empty() {
            comparators.push(Comparator::Any);
        }
        Some(VersionReq { comparators })
    }

    /// Minimum version the requirement can select: the maximum of the
    /// comparators' lower bounds. `>` is approximated by its bound
    /// (the true minimum is strictly greater). `None` when no
    /// comparator provides a lower bound (e.g. `<2.0` or unparseable).
    pub fn min_version(req: &VersionReq) -> Option<SemVer> {
        let mut best: Option<SemVer> = None;
        for c in &req.comparators {
            let base = match c {
                Comparator::Exact(b)
                | Comparator::Caret { base: b, .. }
                | Comparator::Tilde { base: b, .. }
                | Comparator::Wildcard { base: b, .. }
                | Comparator::Gte(b)
                | Comparator::Gt(b) => Some(*b),
                _ => None,
            };
            if let Some(b) = base {
                best = Some(best.map_or(b, |cur| cur.max(b)));
            }
        }
        best
    }

    fn parse_comparator(part: &str) -> Option<Comparator> {
        if part == "*" || part.eq_ignore_ascii_case("x") {
            return Some(Comparator::Any);
        }
        // Explicit operator prefix.
        for op in [">=", "<=", ">", "<", "=", "^", "~"] {
            if let Some(rest) = part.strip_prefix(op) {
                let rest = rest.trim();
                return Some(match op {
                    ">=" => Comparator::Gte(parse_partial(rest)?.0),
                    "<=" => Comparator::Lte(parse_partial(rest)?.0),
                    ">" => Comparator::Gt(parse_partial(rest)?.0),
                    "<" => Comparator::Lt(parse_partial(rest)?.0),
                    "=" => Comparator::Exact(parse_partial(rest)?.0),
                    "^" => {
                        let (b, p) = parse_partial(rest)?;
                        Comparator::Caret { base: b, prec: p }
                    }
                    "~" => {
                        let (b, p) = parse_partial(rest)?;
                        Comparator::Tilde { base: b, prec: p }
                    }
                    _ => unreachable!(),
                });
            }
        }
        // Wildcard forms: `*`, `1.*`, `1.2.*` (trailing `.*` or `.*`-less
        // `x` components are approximated by dropping them).
        if let Some(base) = part.strip_suffix(".*") {
            let (b, p) = parse_partial(base)?;
            return Some(Comparator::Wildcard { base: b, prec: p });
        }
        // Bare version → caret requirement (Cargo's default).
        let (b, p) = parse_partial(part)?;
        Some(Comparator::Caret { base: b, prec: p })
    }

    /// Upper bound for a caret requirement: increment the leftmost
    /// nonzero component; for an all-zero base, increment the component
    /// at the written precision (`^0.0` → `<0.1.0`, `^0` → `<1.0.0`,
    /// `^0.0.0` → `<0.0.1`).
    fn caret_upper(base: SemVer, prec: Precision) -> SemVer {
        if base.major > 0 {
            SemVer {
                major: base.major + 1,
                minor: 0,
                patch: 0,
            }
        } else if base.minor > 0 {
            SemVer {
                major: 0,
                minor: base.minor + 1,
                patch: 0,
            }
        } else if base.patch > 0 {
            SemVer {
                major: 0,
                minor: 0,
                patch: base.patch + 1,
            }
        } else {
            match prec.0 {
                1 => SemVer {
                    major: 1,
                    minor: 0,
                    patch: 0,
                },
                2 => SemVer {
                    major: 0,
                    minor: 1,
                    patch: 0,
                },
                _ => SemVer {
                    major: 0,
                    minor: 0,
                    patch: 1,
                },
            }
        }
    }

    /// Upper bound for a tilde requirement: `~1.2[.3]` → `<1.3.0`,
    /// `~1` → `<2.0.0`.
    fn tilde_upper(base: SemVer, prec: Precision) -> SemVer {
        if prec.0 >= 2 {
            SemVer {
                major: base.major,
                minor: base.minor + 1,
                patch: 0,
            }
        } else {
            SemVer {
                major: base.major + 1,
                minor: 0,
                patch: 0,
            }
        }
    }

    /// Upper bound for a wildcard requirement: same shape as tilde
    /// (`1.2.*` → `<1.3.0`, `1.*` → `<2.0.0`).
    fn wildcard_upper(base: SemVer, prec: Precision) -> SemVer {
        tilde_upper(base, prec)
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
    fn parses_target_required_features() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-reqfeat-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src/bin")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(dir.join("src/bin/gated.rs"), "fn main() {}\n").unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"
[package]
name = "reqfeat"
version = "0.1.0"

[features]
extra = []

[[bin]]
name = "gated"
path = "src/bin/gated.rs"
required-features = ["extra"]
"#,
        )
        .unwrap();
        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();
        let gated = model
            .targets
            .iter()
            .find(|t| t.name == "gated")
            .expect("gated bin");
        assert_eq!(gated.required_features, vec!["extra".to_string()]);
        // Auto-discovered targets carry no gate.
        let main = model
            .targets
            .iter()
            .find(|t| t.name == "reqfeat")
            .expect("main bin");
        assert!(main.required_features.is_empty());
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
    fn resolves_workspace_inherited_deps_and_version() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-ws-{}", std::process::id()));
        let app = dir.join("crates/app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"
[workspace]
members = ["crates/*"]

[workspace.package]
version = "9.9.9"
edition = "2021"
rust-version = "1.80"
license = "Apache-2.0"
description = "workspace crate"
keywords = ["a", "b"]
publish = false

[workspace.dependencies]
serde = "1.0"
helper = { path = "helper", version = "0.1" }
feat = { version = "1", features = ["a"], optional = true }
"#,
        )
        .unwrap();
        std::fs::write(
            app.join("Cargo.toml"),
            r#"
[package]
name = "app"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
description.workspace = true
keywords.workspace = true
publish.workspace = true

[dependencies]
serde.workspace = true
helper = { workspace = true, features = ["b"] }
feat.workspace = true
missing.workspace = true
"#,
        )
        .unwrap();

        let model = parse_cargo_toml(&app.join("Cargo.toml")).unwrap();
        assert_eq!(model.package_version.as_deref(), Some("9.9.9"));
        assert_eq!(model.package_edition.as_deref(), Some("2021"));
        assert_eq!(model.package_rust_version.as_deref(), Some("1.80"));
        // Workspace.package fields are inherited; strings verbatim,
        // non-string values rendered (keywords array, publish bool).
        assert_eq!(
            model.package_inherited.get("license").map(String::as_str),
            Some("Apache-2.0")
        );
        assert_eq!(
            model
                .package_inherited
                .get("description")
                .map(String::as_str),
            Some("workspace crate")
        );
        assert_eq!(
            model.package_inherited.get("keywords").map(String::as_str),
            Some(r#"["a", "b"]"#)
        );
        assert_eq!(
            model.package_inherited.get("publish").map(String::as_str),
            Some("false")
        );

        let dep = |name: &str| {
            model
                .dependencies
                .iter()
                .find(|d| d.name == name)
                .unwrap_or_else(|| panic!("missing dep {name}"))
        };

        let serde = dep("serde");
        assert_eq!(serde.source, DepSource::Registry("1.0".to_string()));
        assert!(serde.workspace_inherited);

        // Workspace path deps are re-rooted at the workspace directory.
        let helper = dep("helper");
        assert_eq!(
            helper.source,
            DepSource::Path(dir.join("helper").to_string_lossy().into_owned())
        );
        assert_eq!(helper.features, vec!["b".to_string()]);
        assert!(helper.workspace_inherited);

        // Workspace features/optional merge with member-side values.
        let feat = dep("feat");
        assert_eq!(feat.source, DepSource::Registry("1".to_string()));
        assert_eq!(feat.features, vec!["a".to_string()]);
        assert!(feat.optional);
        assert!(feat.workspace_inherited);

        // Not present in [workspace.dependencies]: left unresolved.
        let missing = dep("missing");
        assert_eq!(missing.source, DepSource::Workspace);
        assert!(!missing.workspace_inherited);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn models_package_rename_key() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-ren-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"
[package]
name = "ren"
version = "0.1.0"

[dependencies]
alias = { package = "real", version = "1.0" }
plain = "2.0"
"#,
        )
        .unwrap();

        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();
        let alias = model
            .dependencies
            .iter()
            .find(|d| d.name == "alias")
            .expect("alias dep");
        assert_eq!(alias.package.as_deref(), Some("real"));
        assert_eq!(alias.source, DepSource::Registry("1.0".to_string()));
        let plain = model
            .dependencies
            .iter()
            .find(|d| d.name == "plain")
            .expect("plain dep");
        assert_eq!(plain.package, None);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn workspace_rename_comes_from_workspace_entry() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-wsren-{}", std::process::id()));
        let app = dir.join("crates/app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"
[workspace]
members = ["crates/*"]

[workspace.dependencies]
myfoo = { package = "foo", path = "foo" }
serde = "1.0"
"#,
        )
        .unwrap();
        std::fs::write(
            app.join("Cargo.toml"),
            r#"
[package]
name = "app"
version = "0.1.0"

[dependencies]
myfoo.workspace = true
# Cargo ignores a member-side `package` on workspace deps; the
# workspace entry's rename wins.
serde = { workspace = true, package = "ignored" }
"#,
        )
        .unwrap();

        let model = parse_cargo_toml(&app.join("Cargo.toml")).unwrap();

        // Workspace-side rename propagates to the inherited dep.
        let myfoo = model
            .dependencies
            .iter()
            .find(|d| d.name == "myfoo")
            .expect("myfoo dep");
        assert_eq!(myfoo.package.as_deref(), Some("foo"));
        assert_eq!(
            myfoo.source,
            DepSource::Path(dir.join("foo").to_string_lossy().into_owned())
        );
        assert!(myfoo.workspace_inherited);

        // Member-side `package` is ignored: serde's ws entry has no
        // rename, so the dep records none.
        let serde = model
            .dependencies
            .iter()
            .find(|d| d.name == "serde")
            .expect("serde dep");
        assert_eq!(serde.package, None);
        assert!(serde.workspace_inherited);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn root_package_inherits_from_own_workspace() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-wsroot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"
[workspace]
members = ["."]

[workspace.package]
version = "2.0.0"

[workspace.dependencies]
serde = "1.0"

[package]
name = "root-pkg"
version.workspace = true

[dependencies]
serde.workspace = true
"#,
        )
        .unwrap();

        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();
        assert_eq!(model.package_version.as_deref(), Some("2.0.0"));
        let serde = model
            .dependencies
            .iter()
            .find(|d| d.name == "serde")
            .expect("serde dep");
        assert_eq!(serde.source, DepSource::Registry("1.0".to_string()));
        assert!(serde.workspace_inherited);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn parses_literal_and_unresolved_package_fields() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-pkg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"
[package]
name = "lit"
version = "0.1.0"
edition = "2024"
rust-version = "1.85"
"#,
        )
        .unwrap();
        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();
        assert_eq!(model.package_edition.as_deref(), Some("2024"));
        assert_eq!(model.package_rust_version.as_deref(), Some("1.85"));

        // `workspace = true` with no [workspace.package] entry stays None.
        let sub = dir.join("member");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(
            sub.join("Cargo.toml"),
            r#"
[package]
name = "member"
version = "0.1.0"
edition.workspace = true
rust-version.workspace = true
"#,
        )
        .unwrap();
        let model = parse_cargo_toml(&sub.join("Cargo.toml")).unwrap();
        assert!(model.package_edition.is_none());
        assert!(model.package_rust_version.is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn parses_patch_tables() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-patch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"
[package]
name = "patched"
version = "0.1.0"

[patch.crates-io]
serde = { path = "../serde" }
uuid = "1.4"

[patch."https://github.com/rust-lang/crates.io-index"]
anyhow = { git = "https://example.com/anyhow", rev = "abc123" }
"#,
        )
        .unwrap();
        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();
        assert_eq!(model.patches.len(), 3);
        let serde = model
            .patches
            .iter()
            .find(|p| p.name == "serde")
            .expect("serde patch");
        assert_eq!(serde.registry, "crates-io");
        assert_eq!(serde.source, DepSource::Path("../serde".to_string()));
        let uuid = model
            .patches
            .iter()
            .find(|p| p.name == "uuid")
            .expect("uuid patch");
        assert_eq!(uuid.source, DepSource::Registry("1.4".to_string()));
        let anyhow = model
            .patches
            .iter()
            .find(|p| p.name == "anyhow")
            .expect("anyhow patch");
        assert_eq!(
            anyhow.registry,
            "https://github.com/rust-lang/crates.io-index"
        );
        assert_eq!(
            anyhow.source,
            DepSource::Git {
                url: "https://example.com/anyhow".to_string(),
                detail: "rev=abc123".to_string(),
            }
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn applies_patches_to_matching_registry_deps() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-apply-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"
[package]
name = "app"
version = "0.1.0"

[dependencies]
serde = "1.0"
renamed = { package = "uuid", version = "1" }
local = { path = "../local" }

[patch.crates-io]
serde = { path = "../serde" }
uuid = { path = "../uuid" }
"#,
        )
        .unwrap();
        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();
        let serde = model
            .dependencies
            .iter()
            .find(|d| d.name == "serde")
            .unwrap();
        assert_eq!(
            serde.patch.as_ref().map(|p| &p.source),
            Some(&DepSource::Path("../serde".to_string()))
        );
        // Patches match by package name, so the renamed `uuid` dep is
        // patched even though its local name differs.
        let renamed = model
            .dependencies
            .iter()
            .find(|d| d.name == "renamed")
            .unwrap();
        assert!(renamed.patch.is_some());
        // Path deps are never patched.
        let local = model
            .dependencies
            .iter()
            .find(|d| d.name == "local")
            .unwrap();
        assert!(local.patch.is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn registry_key_selects_matching_patch_registry() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-reg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"
[package]
name = "app"
version = "0.1.0"

[dependencies]
serde = "1.0"
foo = { version = "2", registry = "https://example.com/my-registry-index" }
bar = { version = "1", registry = "my-registry" }
baz = { version = "3", registry = "https://github.com/rust-lang/crates.io-index" }

[patch.crates-io]
serde = { path = "../serde" }
foo = { path = "../foo-should-not-apply" }
baz = { path = "../baz" }

[patch."https://example.com/my-registry-index"]
foo = { path = "../foo" }
"#,
        )
        .unwrap();
        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();

        let dep = |name: &str| {
            model
                .dependencies
                .iter()
                .find(|d| d.name == name)
                .unwrap_or_else(|| panic!("{name} dep"))
        };
        assert_eq!(dep("serde").registry, None);
        assert_eq!(
            dep("foo").registry.as_deref(),
            Some("https://example.com/my-registry-index")
        );
        // crates-io patch applies to plain deps and to deps naming the
        // crates.io index URL; the alternate-registry patch wins for
        // `foo` (its registry key matches), so the crates-io `foo`
        // patch is unused.
        assert_eq!(
            dep("serde").patch.as_ref().map(|p| p.registry.as_str()),
            Some("crates-io")
        );
        assert_eq!(
            dep("foo").patch.as_ref().map(|p| p.registry.as_str()),
            Some("https://example.com/my-registry-index")
        );
        assert_eq!(
            dep("baz").patch.as_ref().map(|p| p.registry.as_str()),
            Some("crates-io")
        );
        // `bar`'s registry name matches no patch table.
        assert!(dep("bar").patch.is_none());
        // crates-io `foo` patch matched nothing.
        assert!(model
            .unused_patches
            .iter()
            .any(|p| p.registry == "crates-io" && p.name == "foo"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn workspace_inherited_registry_propagates() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-wsreg-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("member")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"
[workspace]
members = ["member"]

[workspace.dependencies]
foo = { version = "2", registry = "https://example.com/reg" }
"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("member").join("Cargo.toml"),
            r#"
[package]
name = "member"
version = "0.1.0"

[dependencies]
foo.workspace = true
"#,
        )
        .unwrap();
        let model = parse_cargo_toml(&dir.join("member").join("Cargo.toml")).unwrap();
        let foo = model
            .dependencies
            .iter()
            .find(|d| d.name == "foo")
            .expect("foo dep");
        assert!(foo.workspace_inherited);
        assert_eq!(foo.registry.as_deref(), Some("https://example.com/reg"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn parses_profiles() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-prof-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"
[package]
name = "profs"
version = "0.1.0"

[profile.dev]
opt-level = 0
debug = true

[profile.release]
lto = "fat"
codegen-units = 1
panic = "abort"

[profile.dev.package."*"]
opt-level = 2

[profile.dev.package.serde]
debug = false

[profile.release.build-override]
opt-level = 3
"#,
        )
        .unwrap();
        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();
        assert_eq!(model.profiles.len(), 2);
        let dev = &model.profiles["dev"];
        assert_eq!(dev.get("opt-level").map(String::as_str), Some("0"));
        assert_eq!(dev.get("debug").map(String::as_str), Some("true"));
        // Override tables are modeled separately, not as profile scalars.
        assert!(!dev.contains_key("package"));
        let release = &model.profiles["release"];
        assert_eq!(release.get("lto").map(String::as_str), Some("fat"));
        assert_eq!(release.get("codegen-units").map(String::as_str), Some("1"));

        let dev_over = &model.profile_overrides["dev"];
        assert_eq!(
            dev_over["package:*"].get("opt-level").map(String::as_str),
            Some("2")
        );
        assert_eq!(
            dev_over["package:serde"].get("debug").map(String::as_str),
            Some("false")
        );
        let rel_over = &model.profile_overrides["release"];
        assert_eq!(
            rel_over["build-override"]
                .get("opt-level")
                .map(String::as_str),
            Some("3")
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn verifies_workspace_members_and_exclude() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-members-{}", std::process::id()));
        for sub in ["crates/app", "crates/lib", "crates/skip", "tools"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        // crates/skip has no Cargo.toml -> not a member.
        for sub in ["crates/app", "crates/lib", "tools"] {
            std::fs::write(
                dir.join(sub).join("Cargo.toml"),
                "[package]\nname = \"x\"\nversion = \"0.1.0\"\n",
            )
            .unwrap();
        }
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"
[workspace]
members = ["crates/*", "tools", "missing"]
exclude = ["crates/lib"]
"#,
        )
        .unwrap();

        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();
        assert_eq!(model.workspace_exclude, vec!["crates/lib"]);
        assert_eq!(
            model.workspace_member_dirs,
            vec![PathBuf::from("crates/app"), PathBuf::from("tools")]
        );
        assert_eq!(model.workspace_unmatched_members, vec!["missing"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn member_dot_refers_to_workspace_root() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-dot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\".\"]\n\n[package]\nname = \"root\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();
        assert_eq!(model.workspace_member_dirs, vec![PathBuf::new()]);
        assert!(model.workspace_unmatched_members.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn glob_component_matching() {
        assert!(glob_component_match("*", "anything"));
        assert!(glob_component_match("crates", "crates"));
        assert!(!glob_component_match("crates", "crate"));
        assert!(glob_component_match("a?c", "abc"));
        assert!(!glob_component_match("a?c", "ac"));
        assert!(glob_component_match("[a-c]pp", "app"));
        assert!(!glob_component_match("[!a-c]pp", "app"));
        assert!(glob_path_match("crates/*", "crates/app"));
        assert!(!glob_path_match("crates/*", "crates/nested/app"));
        assert!(glob_path_match("crates/**", "crates/nested/app"));
        assert!(glob_path_match("**/Cargo.toml", "a/b/Cargo.toml"));
    }

    #[test]
    fn hostile_glob_patterns_terminate() {
        // `*a` repeated is exponential for a naive recursive matcher;
        // the iterative matcher must answer quickly (roadmap 4.4).
        let pat = "*a".repeat(400);
        let name = "a".repeat(400);
        assert!(glob_component_match(&pat, &name));
        assert!(!glob_component_match(&format!("{pat}b"), &name));

        // Repeated `**` components are exponential for a naive
        // recursive path matcher; the memoized version must answer.
        let pat = format!("{}/x", "**/".repeat(30));
        let path = format!("{}/x", "a/".repeat(30));
        assert!(glob_path_match(&pat, &path));
        assert!(!glob_path_match(&pat, &format!("{path}y")));
    }

    #[test]
    fn overlong_member_pattern_is_unmatched() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-longpat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            format!(
                "[workspace]\nmembers = [\"{}\"]\n",
                "a".repeat(MAX_GLOB_PATTERN_LEN + 1)
            ),
        )
        .unwrap();
        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();
        assert!(model.workspace_member_dirs.is_empty());
        assert_eq!(model.workspace_unmatched_members.len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn member_pattern_count_is_capped() {
        // Patterns beyond MAX_GLOB_PATTERNS are reported unmatched
        // rather than expanded — bounds total matcher work per
        // manifest (roadmap 4.4).
        let dir = std::env::temp_dir().join(format!("strata-cargo-manypat-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("tools")).unwrap();
        std::fs::write(
            dir.join("tools").join("Cargo.toml"),
            "[package]\nname = \"x\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        let mut pats: Vec<String> = (0..MAX_GLOB_PATTERNS)
            .map(|i| format!("\"missing{i}\""))
            .collect();
        pats.push("\"tools\"".to_string());
        std::fs::write(
            dir.join("Cargo.toml"),
            format!("[workspace]\nmembers = [{}]\n", pats.join(", ")),
        )
        .unwrap();
        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();
        assert!(model.workspace_member_dirs.is_empty());
        assert!(model
            .workspace_unmatched_members
            .contains(&"tools".to_string()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn exclude_evaluations_are_metered() {
        // AUDIT-BUILD-013: exclude scans share a budget across the
        // whole member resolution; on exhaustion remaining patterns
        // are treated as non-matching (fail-open).
        let excludes = vec!["**/b".to_string()];
        let mut budget = 0usize;
        assert!(!is_excluded_rel(Path::new("a/b"), &excludes, &mut budget));

        let mut budget = 1usize;
        assert!(is_excluded_rel(Path::new("a/b"), &excludes, &mut budget));
        assert_eq!(budget, 0);

        // The first pattern consumes the only evaluation; a matching
        // second pattern is never reached.
        let excludes = vec!["nomatch".to_string(), "**/b".to_string()];
        let mut budget = 1usize;
        assert!(!is_excluded_rel(Path::new("a/b"), &excludes, &mut budget));
    }

    #[test]
    fn repeated_double_star_members_resolve() {
        let dir = std::env::temp_dir().join(format!("strata-cargo-dstar-{}", std::process::id()));
        for sub in ["a/b/c", "a/d", "x/y/z"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
            std::fs::write(
                dir.join(sub).join("Cargo.toml"),
                "[package]\nname = \"x\"\nversion = \"0.1.0\"\n",
            )
            .unwrap();
        }
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\"**/**/c\", \"a/*\"]\n",
        )
        .unwrap();
        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();
        assert!(model
            .workspace_member_dirs
            .contains(&PathBuf::from("a/b/c")));
        assert!(model.workspace_member_dirs.contains(&PathBuf::from("a/d")));
        assert!(!model
            .workspace_member_dirs
            .contains(&PathBuf::from("x/y/z")));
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

    #[test]
    fn patch_version_compatibility_and_unused_patches() {
        let dir =
            std::env::temp_dir().join(format!("strata-cargo-patchver-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"
[package]
name = "app"
version = "0.1.0"

[dependencies]
serde = "1.0"
anyhow = ">=1.0, <2.0"
itoa = "1"

[patch.crates-io]
serde = "1.0.219"
anyhow = "2.0.0"
itoa = { path = "../itoa" }
unused_crate = "0.1"
"#,
        )
        .unwrap();
        let model = parse_cargo_toml(&dir.join("Cargo.toml")).unwrap();

        let serde = model
            .dependencies
            .iter()
            .find(|d| d.name == "serde")
            .unwrap();
        // Patch req "1.0.219" (caret) has min 1.0.219 which satisfies
        // dep req "1.0" (caret → >=1.0.0 <2.0.0).
        assert_eq!(serde.patch_version_compatible, Some(true));

        let anyhow = model
            .dependencies
            .iter()
            .find(|d| d.name == "anyhow")
            .unwrap();
        // Patch min 2.0.0 does not satisfy ">=1.0, <2.0".
        assert_eq!(anyhow.patch_version_compatible, Some(false));

        let itoa = model
            .dependencies
            .iter()
            .find(|d| d.name == "itoa")
            .unwrap();
        // Path patches carry no version requirement → not evaluable.
        assert_eq!(itoa.patch_version_compatible, None);

        // `unused_crate` matches no dependency.
        assert_eq!(model.unused_patches.len(), 1);
        assert_eq!(model.unused_patches[0].name, "unused_crate");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn version_req_forms() {
        use version_req::{min_version, parse, SemVer};
        let v = |maj: u64, min: u64, pat: u64| SemVer {
            major: maj,
            minor: min,
            patch: pat,
        };
        // Caret (bare) requirements.
        let caret = parse("1.2.3").unwrap();
        assert!(caret.accepts(v(1, 2, 3)));
        assert!(caret.accepts(v(1, 9, 0)));
        assert!(!caret.accepts(v(1, 2, 2)));
        assert!(!caret.accepts(v(2, 0, 0)));
        // ^0.x bounds.
        let z = parse("^0.2.3").unwrap();
        assert!(z.accepts(v(0, 2, 9)));
        assert!(!z.accepts(v(0, 3, 0)));
        let z0 = parse("^0.0.3").unwrap();
        assert!(z0.accepts(v(0, 0, 3)));
        assert!(!z0.accepts(v(0, 0, 4)));
        // Tilde.
        let tilde = parse("~1.2").unwrap();
        assert!(tilde.accepts(v(1, 2, 9)));
        assert!(!tilde.accepts(v(1, 3, 0)));
        // Exact and wildcard.
        assert!(parse("=1.2.3").unwrap().accepts(v(1, 2, 3)));
        assert!(!parse("=1.2.3").unwrap().accepts(v(1, 2, 4)));
        let wild = parse("1.2.*").unwrap();
        assert!(wild.accepts(v(1, 2, 7)));
        assert!(!wild.accepts(v(1, 3, 0)));
        assert!(parse("*").unwrap().accepts(v(9, 9, 9)));
        // Comparator sets.
        let set = parse(">=1.0, <2.0").unwrap();
        assert!(set.accepts(v(1, 5, 0)));
        assert!(!set.accepts(v(2, 0, 0)));
        assert!(!set.accepts(v(0, 9, 9)));
        // Min versions.
        assert_eq!(min_version(&parse("1.2.3").unwrap()), Some(v(1, 2, 3)));
        assert_eq!(
            min_version(&parse(">=1.0, <2.0").unwrap()),
            Some(v(1, 0, 0))
        );
        assert_eq!(min_version(&parse("<2.0").unwrap()), None);
        assert_eq!(min_version(&parse("~1.2").unwrap()), Some(v(1, 2, 0)));
        // Pre-release/build suffixes ignored.
        assert!(parse("1.2.3-alpha.1").unwrap().accepts(v(1, 2, 3)));
        // Unparseable → None.
        assert!(parse("not a version").is_none());
    }
}
