//! Canonical build-project model (roadmap 2B/B1;
//! [`crate::build`] parsers lower into it).
//!
//! Each build-system parser (`makefile`, [`super::cargo`],
//! [`super::cmake`], [`super::meson`], [`super::package_json`],
//! [`super::compile_commands`], [`super::cmake_presets`]) keeps its
//! native model authoritative for parser-specific detail; the `lower_*`
//! functions here project the shared structure — projects/workspaces,
//! targets, artifact edges, declared packages, invoked commands,
//! configuration conditions, and diagnostics — into one
//! [`BuildProject`] vocabulary that concepts, variants, generated
//! artifacts, workflows, UIs, and plugins can consume uniformly.
//!
//! # Contract notes
//!
//! - **Lowering, not rewriting** (decision `canonical-build-model`):
//!   native detail with no canonical home is preserved under
//!   [`BuildProject::extensions`] as `"<parser>.<field>"` keys; the
//!   native models remain authoritative.
//! - **Total lowering**: unmodelable constructs produce
//!   [`BuildProject::diagnostics`], never silent drops. Lowerings are
//!   pure and deterministic (sorted/deduped where the source is a
//!   map).
//! - **Ids**: canonical target/package/command ids are stable within a
//!   snapshot and embed the project id; path fields are `/`-separated
//!   and relative to the manifest directory *as provided* (absolute
//!   when the input path was absolute) — consumers relativize against
//!   their own root.
//! - **Commands are opaque templates**: `argv` records the invocation
//!   as written; no build-script execution or shell semantics are
//!   modeled.
//! - **`consumes`/`produces`** on [`BuildCommand`] and [`BuildEdge`]
//!   carry canonical ids *or* repo-relative paths, verbatim from the
//!   native model.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::diagnostics::{Diagnostic, DiagnosticKind, Severity};
use crate::variant::Variant;

use super::cargo::{CargoModel, DepKind as CargoDepKind, DepSource, TargetKind as CargoTargetKind};
use super::cmake::{CMakeModel, TargetKind as CMakeTargetKind};
use super::cmake_presets::CMakePresets;
use super::compile_commands::CompileDatabase;
use super::gradle::{GradleDepKind, GradleModel, GradleNotation};
use super::maven::{DepSection as MavenDepSection, MavenModel};
use super::meson::{MesonModel, MesonTargetKind};
use super::package_json::{DepKind as NpmDepKind, PackageModel};
use super::BuildModel;

/// Schema version stamped on every [`BuildProject`]. Bump on
/// incompatible shape changes; additive field changes keep the
/// version (consumers must tolerate unknown fields).
pub const BUILD_MODEL_SCHEMA_VERSION: u32 = 1;

/// The kind of build system a [`BuildProject`] was lowered from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildProjectKind {
    /// Cargo workspace (virtual or with `[workspace]`).
    CargoWorkspace,
    /// Single Cargo package manifest.
    CargoPackage,
    /// CMake project (CMakeLists.txt).
    CMake,
    /// Meson project (meson.build).
    Meson,
    /// npm/package.json project.
    Npm,
    /// Makefile project.
    Make,
    /// compile_commands.json database.
    CompileDb,
    /// CMakePresets.json file.
    CMakePresets,
    /// Maven pom.xml.
    Maven,
    /// Gradle build file.
    Gradle,
    /// Anything else.
    Unknown,
}

impl BuildProjectKind {
    /// Stable snake_case name (matches serde representation).
    pub fn as_str(self) -> &'static str {
        match self {
            BuildProjectKind::CargoWorkspace => "cargo-workspace",
            BuildProjectKind::CargoPackage => "cargo-package",
            BuildProjectKind::CMake => "cmake",
            BuildProjectKind::Meson => "meson",
            BuildProjectKind::Npm => "npm",
            BuildProjectKind::Make => "make",
            BuildProjectKind::CompileDb => "compile-db",
            BuildProjectKind::CMakePresets => "cmake-presets",
            BuildProjectKind::Maven => "maven",
            BuildProjectKind::Gradle => "gradle",
            BuildProjectKind::Unknown => "unknown",
        }
    }
}

/// A workspace member, subdirectory, or nested package contributing to
/// the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildUnit {
    /// Canonical unit id (`build-unit:<project>:<path>`).
    pub id: String,
    /// Display name (directory or package name).
    pub name: String,
    /// Unit kind as written by the lowering (`workspace-member`,
    /// `subdir`, `package`).
    pub kind: String,
    /// Root directory, manifest-relative or as provided.
    pub root: PathBuf,
}

/// Canonical target kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CanonicalTargetKind {
    Lib,
    Bin,
    Test,
    Bench,
    Example,
    Custom,
    Phony,
    Script,
    Artifact,
    Unknown,
}

impl CanonicalTargetKind {
    /// Stable name used in canonical ids.
    pub fn name(self) -> &'static str {
        match self {
            CanonicalTargetKind::Lib => "lib",
            CanonicalTargetKind::Bin => "bin",
            CanonicalTargetKind::Test => "test",
            CanonicalTargetKind::Bench => "bench",
            CanonicalTargetKind::Example => "example",
            CanonicalTargetKind::Custom => "custom",
            CanonicalTargetKind::Phony => "phony",
            CanonicalTargetKind::Script => "script",
            CanonicalTargetKind::Artifact => "artifact",
            CanonicalTargetKind::Unknown => "unknown",
        }
    }
}

/// A build target or produced artifact in canonical form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalTarget {
    /// Canonical id: `build-target:<project-id>:<kind>:<name>`.
    pub id: String,
    pub name: String,
    pub kind: CanonicalTargetKind,
    /// Repo-relative inputs (best-effort; may be empty).
    pub sources: Vec<String>,
    /// Produced artifacts/paths (may be empty).
    pub outputs: Vec<String>,
    /// Feature gates the target requires (e.g. Cargo
    /// `required-features`).
    #[serde(default)]
    pub required_features: Vec<String>,
    /// Configuration constraints gating the target, when the native
    /// model records them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conditions: Option<Variant>,
    /// Ids of [`BuildCommand`]s that build this target.
    #[serde(default)]
    pub commands: Vec<String>,
}

/// Build-graph edge kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    /// `from` depends on `to` (target→target, target→package).
    DependsOn,
    /// `from` generates `to` (generator→artifact).
    Generates,
    /// `from` consumes `to`.
    Consumes,
    /// `from` provides `to` (artifact→path, package→spec).
    Provides,
}

/// A typed edge between canonical ids or repo-relative paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildEdge {
    pub kind: EdgeKind,
    pub from: String,
    pub to: String,
    /// Configuration constraints on the edge, when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conditions: Option<Variant>,
}

/// Dependency section a [`CanonicalPackage`] came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageKind {
    Normal,
    Dev,
    Build,
    Peer,
    /// `optionalDependencies` / `optional = true` meta.
    Optional,
}

/// Where a package is sourced from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageSource {
    Registry,
    Path,
    Git,
    Workspace,
    Bundled,
    Unknown,
}

/// A declared package dependency in canonical form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalPackage {
    /// Local dependency name (rename key when renamed).
    pub name: String,
    /// Real package name when the entry renames it (`package = "..."`,
    /// `npm:` aliases); `None` when `name` is the package name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    pub kind: PackageKind,
    /// Version spec verbatim (`^1.2.3`, `workspace:*`, git URL, ...).
    pub spec: String,
    /// Spec classification (`semver`, `path`, `git`, `workspace`,
    /// `alias`, `url`, `tag`, `unknown`) — mirrors the native
    /// classifiers; kept as a string for forward compatibility.
    pub spec_kind: String,
    pub source: PackageSource,
    /// Resolved version when known (lockfile detection is a separate
    /// producer; `None` for declared-requirement-only models).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_version: Option<String>,
    /// Package URL (PURL) when the ecosystem mapping is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purl: Option<String>,
}

/// A tool invocation recorded by the build model (compile command,
/// script, custom target, generator, preset step). `argv` is an
/// opaque template — no shell semantics are modeled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildCommand {
    /// Canonical command id (`build-command:<project>:<n>` or a
    /// semantic id like `npm:script:<name>`).
    pub id: String,
    /// Tool/driver name (`cc`, `cmake`, `npm`, generator script, ...).
    pub tool: String,
    /// Argument vector as recorded (may contain placeholders like
    /// `@INPUT@` already expanded by the native parser).
    pub argv: Vec<String>,
    /// Working directory as provided, when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
    /// Canonical target/artifact ids or repo-relative paths this
    /// command produces.
    #[serde(default)]
    pub produces: Vec<String>,
    /// Canonical ids or repo-relative paths this command consumes.
    #[serde(default)]
    pub consumes: Vec<String>,
    /// Configuration constraints gating the command, when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conditions: Option<Variant>,
}

/// Which [`Variant`] dimension a [`VariantSource`] constrains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VariantDimension {
    Platform,
    BuildType,
    Features,
    Versions,
    Custom,
}

/// One enumerable configuration condition and the [`Variant`]
/// constraint it contributes — e.g. a Cargo `cfg(target)` dependency
/// table, a `required-features` gate, an npm `engines` range, or a
/// CMake preset's cache variables.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariantSource {
    pub dimension: VariantDimension,
    /// The native condition text (`cfg(windows)`, `engines.node`,
    /// preset name, feature name).
    pub expression: String,
    /// The variant constraint this condition contributes.
    pub variant: Variant,
    /// File/manifest that produced the source (provenance).
    pub origin: String,
}

/// The canonical build-project model all build parsers lower into.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildProject {
    /// [`BUILD_MODEL_SCHEMA_VERSION`] at serialization time.
    pub schema_version: u32,
    /// Canonical project id (`<kind>:<root>`, e.g. `cargo:app`).
    pub id: String,
    pub kind: BuildProjectKind,
    /// Project root directory, as provided (manifest parent).
    pub root: PathBuf,
    /// Display name where declared (package/project name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Version where declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Workspace members, subdirectories, nested packages.
    #[serde(default)]
    pub members: Vec<BuildUnit>,
    #[serde(default)]
    pub targets: Vec<CanonicalTarget>,
    #[serde(default)]
    pub edges: Vec<BuildEdge>,
    #[serde(default)]
    pub packages: Vec<CanonicalPackage>,
    #[serde(default)]
    pub commands: Vec<BuildCommand>,
    #[serde(default)]
    pub variants: Vec<VariantSource>,
    /// Unsupported/over-approximated constructs surfaced by lowering.
    #[serde(default)]
    pub diagnostics: Vec<Diagnostic>,
    /// Native-model detail with no canonical home, keyed
    /// `"<parser>.<field>"` (e.g. `cargo.profiles`, `npm.exports`).
    #[serde(default)]
    pub extensions: BTreeMap<String, serde_json::Value>,
}

impl BuildProject {
    /// An empty project shell; lowerings fill the collections.
    pub fn new(
        kind: BuildProjectKind,
        id: impl Into<String>,
        root: PathBuf,
        name: Option<String>,
        version: Option<String>,
    ) -> Self {
        BuildProject {
            schema_version: BUILD_MODEL_SCHEMA_VERSION,
            id: id.into(),
            kind,
            root,
            name,
            version,
            members: Vec::new(),
            targets: Vec::new(),
            edges: Vec::new(),
            packages: Vec::new(),
            commands: Vec::new(),
            variants: Vec::new(),
            diagnostics: Vec::new(),
            extensions: BTreeMap::new(),
        }
    }

    /// Canonical target id for `name` of `kind` under this project.
    pub fn target_id(&self, kind: CanonicalTargetKind, name: &str) -> String {
        format!("build-target:{}:{}:{}", self.id, kind.name(), name)
    }

    /// Record an unsupported/over-approximated construct. `file` is
    /// the manifest path; positions are unknown for build parsers.
    pub fn push_diagnostic(&mut self, message: impl Into<String>, file: &Path) {
        self.diagnostics.push(Diagnostic {
            kind: DiagnosticKind::UnsupportedConstruct,
            severity: Severity::Info,
            message: message.into(),
            file: file.display().to_string(),
            row: 0,
            col: 0,
            end_row: None,
            end_col: None,
            snippet: None,
            rule_id: Some("build-project.unsupported-construct".to_string()),
            producer: "build-project".to_string(),
        });
    }

    /// Insert a native-detail extension value (serialized JSON).
    pub fn set_extension<T: Serialize>(&mut self, key: &str, value: &T) {
        if let Ok(v) = serde_json::to_value(value) {
            self.extensions.insert(key.to_string(), v);
        }
    }

    /// Compose another project's fragments into this one (e.g. a
    /// Cargo workspace plus a wrapping Makefile). Collections append;
    /// targets/commands dedup by id (later wins), members by id,
    /// packages by `(name, kind, spec)`, edges by
    /// `(kind, from, to, conditions)` — edges that differ only in
    /// their configuration conditions are distinct — and variants /
    /// diagnostics dedup on full equality (exact duplicates from
    /// overlapping manifests collapse; differing entries keep both).
    /// Extensions merge with `other` winning key conflicts.
    pub fn merge(&mut self, other: BuildProject) {
        for m in other.members {
            if !self.members.iter().any(|u| u.id == m.id) {
                self.members.push(m);
            }
        }
        for t in other.targets {
            match self.targets.iter_mut().find(|x| x.id == t.id) {
                Some(slot) => *slot = t,
                None => self.targets.push(t),
            }
        }
        for e in other.edges {
            if !self.edges.iter().any(|x| {
                x.kind == e.kind && x.from == e.from && x.to == e.to && x.conditions == e.conditions
            }) {
                self.edges.push(e);
            }
        }
        for p in other.packages {
            let key = (p.name.clone(), p.kind, p.spec.clone());
            if !self
                .packages
                .iter()
                .any(|x| (x.name.clone(), x.kind, x.spec.clone()) == key)
            {
                self.packages.push(p);
            }
        }
        for c in other.commands {
            match self.commands.iter_mut().find(|x| x.id == c.id) {
                Some(slot) => *slot = c,
                None => self.commands.push(c),
            }
        }
        for v in other.variants {
            if !self.variants.contains(&v) {
                self.variants.push(v);
            }
        }
        for d in other.diagnostics {
            if !self.diagnostics.contains(&d) {
                self.diagnostics.push(d);
            }
        }
        self.extensions.extend(other.extensions);
        if self.name.is_none() {
            self.name = other.name;
        }
        if self.version.is_none() {
            self.version = other.version;
        }
    }
}

/// Build-manifest file names [`lower_manifest`] recognizes, in
/// directory-probe order (first existing manifest wins).
pub const MANIFEST_FILE_NAMES: &[&str] = &[
    "Cargo.toml",
    "CMakeLists.txt",
    "meson.build",
    "package.json",
    "Makefile",
    "makefile",
    "GNUmakefile",
    "compile_commands.json",
    "CMakePresets.json",
    "CMakeUserPresets.json",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
];

/// Parse `path` as a recognized build manifest and lower it into a
/// [`BuildProject`]. Returns `Ok(None)` when the file name is not a
/// supported manifest; parse failures return `Err` with the manifest
/// path in the message. This is the single dispatch point shared by
/// `strata build-model` and repository-wide discovery (concept
/// stage evidence, `strata analyze` build diagnostics).
pub fn lower_manifest(path: &Path) -> Result<Option<BuildProject>, String> {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return Ok(None);
    };
    let result = match name {
        "Cargo.toml" => super::cargo::parse_cargo_toml(path)
            .map(|m| lower_cargo(&m))
            .map_err(|e| e.to_string()),
        "CMakeLists.txt" => super::cmake::parse_cmake(path)
            .map(|m| lower_cmake(&m))
            .map_err(|e| e.to_string()),
        "meson.build" => super::meson::parse_meson(path)
            .map(|m| lower_meson(&m))
            .map_err(|e| e.to_string()),
        "package.json" => super::package_json::parse_package_json(path)
            .map(|m| lower_package_json(&m))
            .map_err(|e| e.to_string()),
        "Makefile" | "makefile" | "GNUmakefile" => super::parse_makefile(path)
            .map(|m| lower_makefile(&m))
            .map_err(|e| e.to_string()),
        "compile_commands.json" => super::compile_commands::parse_compile_commands(path)
            .map(|m| lower_compile_commands(&m))
            .map_err(|e| e.to_string()),
        "CMakePresets.json" | "CMakeUserPresets.json" => {
            super::cmake_presets::parse_cmake_presets(path)
                .map(|m| lower_cmake_presets(&m))
                .map_err(|e| e.to_string())
        }
        "pom.xml" => super::maven::parse_maven_pom(path)
            .map(|m| lower_maven(&m))
            .map_err(|e| e.to_string()),
        "build.gradle" | "build.gradle.kts" => super::gradle::parse_gradle(path)
            .map(|m| lower_gradle(&m))
            .map_err(|e| e.to_string()),
        _ => return Ok(None),
    };
    result
        .map(Some)
        .map_err(|e| format!("error parsing {}: {e}", path.display()))
}

/// `/`-joined path string for `base.join(rel)` without touching the
/// filesystem (lexical only).
fn join_slash(base: &Path, rel: &str) -> String {
    let mut out = base.to_path_buf();
    out.push(rel);
    out.to_string_lossy().replace('\\', "/")
}

fn manifest_dir(manifest: &Path) -> PathBuf {
    manifest
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn kind_id(kind: BuildProjectKind, root: &Path) -> String {
    let kind_name = match kind {
        BuildProjectKind::CargoWorkspace => "cargo-workspace",
        BuildProjectKind::CargoPackage => "cargo",
        BuildProjectKind::CMake => "cmake",
        BuildProjectKind::Meson => "meson",
        BuildProjectKind::Npm => "npm",
        BuildProjectKind::Make => "make",
        BuildProjectKind::CompileDb => "compile-db",
        BuildProjectKind::CMakePresets => "cmake-presets",
        BuildProjectKind::Maven => "maven",
        BuildProjectKind::Gradle => "gradle",
        BuildProjectKind::Unknown => "build",
    };
    format!("{kind_name}:{}", root.display())
}

/// Lower a parsed Makefile [`BuildModel`] into a [`BuildProject`].
///
/// Explicit targets become `custom`/`phony` canonical targets with
/// `depends_on` edges to prerequisites that are themselves targets;
/// non-target prerequisites land in `sources`. Recipes become one
/// `make -f <file> <target>` [`BuildCommand`] each. Generated
/// artifacts become `artifact` targets plus generator commands.
pub fn lower_makefile(model: &BuildModel) -> BuildProject {
    let root = manifest_dir(&model.makefile);
    let proj = kind_id(BuildProjectKind::Make, &root);
    let mut project = BuildProject::new(
        BuildProjectKind::Make,
        proj.clone(),
        root.clone(),
        None,
        None,
    );
    project.set_extension("make.variables", &model.variables);
    project.set_extension("make.pattern_rules", &model.pattern_rules);

    for (name, target) in &model.targets {
        let kind = if target.phony {
            CanonicalTargetKind::Phony
        } else {
            CanonicalTargetKind::Custom
        };
        let id = project.target_id(kind, name);
        let prereqs = model.expanded_prerequisites(name, &BTreeMap::new());
        let mut sources: Vec<String> = Vec::new();
        for p in &prereqs {
            if model.targets.contains_key(p) {
                project.edges.push(BuildEdge {
                    kind: EdgeKind::DependsOn,
                    from: id.clone(),
                    to: project.target_id(
                        if model.targets[p].phony {
                            CanonicalTargetKind::Phony
                        } else {
                            CanonicalTargetKind::Custom
                        },
                        p,
                    ),
                    conditions: None,
                });
            } else {
                sources.push(p.clone());
            }
        }
        sources.extend(target.order_only_prerequisites.iter().cloned());
        sources.sort();
        sources.dedup();
        let cmd_id = format!("build-command:{proj}:make:{name}");
        if !target.recipe.is_empty() {
            project.commands.push(BuildCommand {
                id: cmd_id.clone(),
                tool: "make".to_string(),
                argv: vec![
                    "make".to_string(),
                    "-f".to_string(),
                    model.makefile.display().to_string(),
                    name.clone(),
                ],
                working_dir: Some(root.display().to_string()),
                produces: vec![id.clone()],
                consumes: prereqs,
                conditions: None,
            });
        }
        project.targets.push(CanonicalTarget {
            id,
            name: name.clone(),
            kind,
            sources,
            outputs: vec![name.clone()],
            required_features: Vec::new(),
            conditions: None,
            commands: if target.recipe.is_empty() {
                Vec::new()
            } else {
                vec![cmd_id]
            },
        });
    }

    for art in &model.generated_artifacts {
        let id = format!("build-target:{proj}:artifact:{}", art.output_path.display());
        let cmd_id = format!("build-command:{proj}:gen:{}", art.output_path.display());
        project.commands.push(BuildCommand {
            id: cmd_id.clone(),
            tool: art.generator.clone(),
            argv: vec![art.generator.clone()],
            working_dir: Some(root.display().to_string()),
            produces: vec![id.clone()],
            consumes: art
                .inputs
                .iter()
                .map(|p| join_slash(&root, &p.display().to_string()))
                .collect(),
            conditions: None,
        });
        project.targets.push(CanonicalTarget {
            id: id.clone(),
            name: art.output_path.display().to_string(),
            kind: CanonicalTargetKind::Artifact,
            sources: art
                .inputs
                .iter()
                .map(|p| join_slash(&root, &p.display().to_string()))
                .collect(),
            outputs: vec![join_slash(&root, &art.output_path.display().to_string())],
            required_features: Vec::new(),
            conditions: None,
            commands: vec![cmd_id],
        });
        project.edges.push(BuildEdge {
            kind: EdgeKind::Generates,
            from: id,
            to: join_slash(&root, &art.output_path.display().to_string()),
            conditions: None,
        });
    }
    project
}

fn cargo_target_kind(kind: CargoTargetKind) -> CanonicalTargetKind {
    match kind {
        CargoTargetKind::Lib => CanonicalTargetKind::Lib,
        CargoTargetKind::Bin => CanonicalTargetKind::Bin,
        CargoTargetKind::Example => CanonicalTargetKind::Example,
        CargoTargetKind::Test => CanonicalTargetKind::Test,
        CargoTargetKind::Bench => CanonicalTargetKind::Bench,
    }
}

fn cargo_dep_kind(kind: CargoDepKind) -> PackageKind {
    match kind {
        CargoDepKind::Normal => PackageKind::Normal,
        CargoDepKind::Dev => PackageKind::Dev,
        CargoDepKind::Build => PackageKind::Build,
    }
}

/// `cfg(...)` dependency-table target → [`Variant`]: `cfg(expr)`
/// predicates lower through [`crate::cfgexpr`]; bare triples become
/// platform constraints.
fn cargo_target_variant(target: &str) -> Option<Variant> {
    let inner = target
        .strip_prefix("cfg(")
        .and_then(|s| s.strip_suffix(')'));
    match inner {
        Some(expr) => crate::cfgexpr::variant_from_expr(expr),
        None => Some(Variant::platform(target)),
    }
}

/// Lower a parsed Cargo manifest into a [`BuildProject`].
///
/// Targets map kind-for-kind; `required-features` becomes both
/// [`CanonicalTarget::required_features`] and a `conditions` variant.
/// Dependencies become [`CanonicalPackage`]s (`package = "..."`
/// renames preserved; `workspace = true` → `source: workspace`;
/// `[patch]`-applied deps keep their declared spec — the patch is
/// recorded under `cargo.patches`/`cargo.unused_patches`
/// extensions). `cfg(target)` tables and `[features]` names become
/// [`VariantSource`]s. `Cargo.lock` resolution is *not* performed —
/// `resolved_version` stays `None` (lockfile producers feed it later).
pub fn lower_cargo(model: &CargoModel) -> BuildProject {
    let root = manifest_dir(&model.manifest);
    let is_workspace = model.package_name.is_none() || !model.workspace_member_dirs.is_empty();
    let kind = if is_workspace {
        BuildProjectKind::CargoWorkspace
    } else {
        BuildProjectKind::CargoPackage
    };
    let proj = kind_id(kind, &root);
    let mut project = BuildProject::new(
        kind,
        proj.clone(),
        root.clone(),
        model.package_name.clone(),
        model.package_version.clone(),
    );
    project.set_extension("cargo.features", &model.features);
    project.set_extension("cargo.patches", &model.patches);
    project.set_extension("cargo.unused_patches", &model.unused_patches);
    project.set_extension("cargo.profiles", &model.profiles);
    project.set_extension("cargo.profile_overrides", &model.profile_overrides);
    project.set_extension("cargo.package_inherited", &model.package_inherited);

    for dir in &model.workspace_member_dirs {
        project.members.push(BuildUnit {
            id: format!("build-unit:{proj}:member:{}", dir.display()),
            name: dir
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| dir.display().to_string()),
            kind: "workspace-member".to_string(),
            root: dir.clone(),
        });
    }
    for pat in &model.workspace_unmatched_members {
        project.push_diagnostic(
            format!("workspace member pattern matched no package: {pat}"),
            &model.manifest,
        );
    }

    let origin = model.manifest.display().to_string();
    for (feature, enables) in &model.features {
        project.variants.push(VariantSource {
            dimension: VariantDimension::Features,
            expression: feature.clone(),
            variant: Variant::agnostic().with_feature(feature.clone()),
            origin: origin.clone(),
        });
        let _ = enables;
    }

    for dep in &model.dependencies {
        let (spec, spec_kind, source) = match &dep.source {
            DepSource::Registry(v) => (v.clone(), "semver".to_string(), PackageSource::Registry),
            DepSource::Path(p) => (
                join_slash(&root, p),
                "path".to_string(),
                PackageSource::Path,
            ),
            DepSource::Git { url, detail } => {
                let spec = if detail.is_empty() {
                    url.clone()
                } else {
                    format!("{url} ({detail})")
                };
                (spec, "git".to_string(), PackageSource::Git)
            }
            DepSource::Workspace => (
                "workspace".to_string(),
                "workspace".to_string(),
                PackageSource::Workspace,
            ),
        };
        let kind = if dep.optional {
            PackageKind::Optional
        } else {
            cargo_dep_kind(dep.kind)
        };
        let real_name = dep.package.clone().unwrap_or_else(|| dep.name.clone());
        let purl = match source {
            PackageSource::Registry => Some(format!("pkg:cargo/{real_name}")),
            _ => None,
        };
        project.packages.push(CanonicalPackage {
            name: dep.name.clone(),
            package: dep.package.clone(),
            kind,
            spec,
            spec_kind,
            source,
            resolved_version: None,
            purl,
        });
        if let Some(target) = &dep.target {
            let variant = cargo_target_variant(target);
            let dimension = match &variant {
                Some(v) if v.platform.is_some() => VariantDimension::Platform,
                _ => VariantDimension::Features,
            };
            project.variants.push(VariantSource {
                dimension,
                expression: target.clone(),
                variant: variant.unwrap_or_else(Variant::agnostic),
                origin: origin.clone(),
            });
        }
    }

    for target in &model.targets {
        let kind = cargo_target_kind(target.kind);
        let conditions = if target.required_features.is_empty() {
            None
        } else {
            let mut v = Variant::agnostic();
            for f in &target.required_features {
                v = v.with_feature(f.clone());
            }
            Some(v)
        };
        project.targets.push(CanonicalTarget {
            id: project.target_id(kind, &target.name),
            name: target.name.clone(),
            kind,
            sources: vec![join_slash(&root, &target.path.display().to_string())],
            outputs: Vec::new(),
            required_features: target.required_features.clone(),
            conditions: conditions.clone(),
            commands: Vec::new(),
        });
        if !target.required_features.is_empty() {
            project.variants.push(VariantSource {
                dimension: VariantDimension::Features,
                expression: format!("required-features: {}", target.name),
                variant: conditions.unwrap_or_else(Variant::agnostic),
                origin: origin.clone(),
            });
        }
    }
    project
}

/// Lower a parsed CMake project into a [`BuildProject`].
///
/// `executable`/`library`/`custom` targets map to `bin`/`lib`/`custom`;
/// `add_custom_command` outputs become generator [`BuildCommand`]s.
/// `link_libraries` entries matching sibling target names become
/// `depends_on` edges. `if()` conditions were arm-selected at parse
/// time; `option()`/cache variables and `${VAR}` details stay in the
/// `cmake.*` extensions (no variant constraints are derivable from
/// values alone).
pub fn lower_cmake(model: &CMakeModel) -> BuildProject {
    let root = manifest_dir(&model.manifest);
    let proj = kind_id(BuildProjectKind::CMake, &root);
    let mut project = BuildProject::new(
        BuildProjectKind::CMake,
        proj.clone(),
        root.clone(),
        model.project_name.clone(),
        None,
    );
    project.set_extension("cmake.variables", &model.variables);
    project.set_extension("cmake.cache_variables", &model.cache_variables);
    for sub in &model.subdirectories {
        project.members.push(BuildUnit {
            id: format!("build-unit:{proj}:subdir:{}", sub),
            name: sub.clone(),
            kind: "subdir".to_string(),
            root: root.join(sub),
        });
    }

    let target_kind = |k: CMakeTargetKind| match k {
        CMakeTargetKind::Executable => CanonicalTargetKind::Bin,
        CMakeTargetKind::Library => CanonicalTargetKind::Lib,
        CMakeTargetKind::Custom => CanonicalTargetKind::Custom,
    };
    let mut by_name: BTreeMap<String, String> = BTreeMap::new();
    for t in &model.targets {
        let kind = target_kind(t.kind);
        let id = project.target_id(kind, &t.name);
        by_name.insert(t.name.clone(), id.clone());
        // Sources are relative to the declaring directory scope
        // (`add_subdirectory()`/`include()` tracked on `t.dir`,
        // AUDIT-BUILD-003); `join_slash` passes absolute entries
        // through.
        let base = root.join(&t.dir);
        project.targets.push(CanonicalTarget {
            id,
            name: t.name.clone(),
            kind,
            sources: t.sources.iter().map(|s| join_slash(&base, s)).collect(),
            outputs: Vec::new(),
            required_features: Vec::new(),
            conditions: None,
            commands: Vec::new(),
        });
    }
    for t in &model.targets {
        let from = project.target_id(target_kind(t.kind), &t.name);
        for lib in &t.link_libraries {
            if let Some(to) = by_name.get(lib) {
                project.edges.push(BuildEdge {
                    kind: EdgeKind::DependsOn,
                    from: from.clone(),
                    to: to.clone(),
                    conditions: None,
                });
            }
        }
    }
    for (i, gen) in model.generated.iter().enumerate() {
        // Outputs/depends are relative to the declaring scope
        // (`gen.dir`), same as target sources (AUDIT-BUILD-003).
        let base = root.join(&gen.dir);
        project.commands.push(BuildCommand {
            id: format!("build-command:{proj}:custom-command:{i}"),
            tool: "cmake".to_string(),
            argv: gen.command.clone(),
            working_dir: Some(root.display().to_string()),
            produces: gen.outputs.iter().map(|o| join_slash(&base, o)).collect(),
            consumes: gen
                .depends_on
                .iter()
                .map(|d| join_slash(&base, d))
                .collect(),
            conditions: None,
        });
    }
    project
}

/// Lower a parsed meson.build into a [`BuildProject`].
///
/// `executable`/`library`/`shared_library`/`static_library`/
/// `both_libraries`/`jar` map to `bin`/`lib`; `custom_target()` maps
/// to `custom` with its `command:` recorded as a [`BuildCommand`].
/// `dependency()` names become declared [`CanonicalPackage`]s with
/// `source: unknown` (resolution needs the system package database —
/// unmodeled). `run_command()`/`generator()` invocations become
/// commands; `configure_file()` outputs become `artifact` targets;
/// declared options become [`VariantSource`]s keyed `name=value`.
pub fn lower_meson(model: &MesonModel) -> BuildProject {
    let root = manifest_dir(&model.manifest);
    let proj = kind_id(BuildProjectKind::Meson, &root);
    let mut project = BuildProject::new(
        BuildProjectKind::Meson,
        proj.clone(),
        root.clone(),
        model.project_name.clone(),
        model.project_version.clone(),
    );
    project.set_extension("meson.default_options", &model.default_options);
    project.set_extension("meson.options", &model.options);

    let origin = model.manifest.display().to_string();
    for opt in &model.options {
        project.variants.push(VariantSource {
            dimension: VariantDimension::Custom,
            expression: format!("option {}", opt.name),
            variant: Variant::agnostic().with_feature(format!("{}={}", opt.name, opt.value)),
            origin: origin.clone(),
        });
    }

    for dep in &model.dependencies {
        project.packages.push(CanonicalPackage {
            name: dep.clone(),
            package: None,
            kind: PackageKind::Normal,
            spec: "meson dependency()".to_string(),
            spec_kind: "unknown".to_string(),
            source: PackageSource::Unknown,
            resolved_version: None,
            purl: None,
        });
    }

    let mut n = 0usize;
    for target in &model.targets {
        let base = target.file.parent().unwrap_or(&root);
        let rel = |s: &String| join_slash(base, s);
        match target.kind {
            MesonTargetKind::Executable => {
                project.targets.push(CanonicalTarget {
                    id: project.target_id(CanonicalTargetKind::Bin, &target.name),
                    name: target.name.clone(),
                    kind: CanonicalTargetKind::Bin,
                    sources: target.sources.iter().map(rel).collect(),
                    outputs: Vec::new(),
                    required_features: Vec::new(),
                    conditions: None,
                    commands: Vec::new(),
                });
            }
            MesonTargetKind::Library
            | MesonTargetKind::SharedLibrary
            | MesonTargetKind::StaticLibrary
            | MesonTargetKind::BothLibraries
            | MesonTargetKind::Jar => {
                project.targets.push(CanonicalTarget {
                    id: project.target_id(CanonicalTargetKind::Lib, &target.name),
                    name: target.name.clone(),
                    kind: CanonicalTargetKind::Lib,
                    sources: target.sources.iter().map(rel).collect(),
                    outputs: Vec::new(),
                    required_features: Vec::new(),
                    conditions: None,
                    commands: Vec::new(),
                });
            }
            MesonTargetKind::CustomTarget => {
                let id = project.target_id(CanonicalTargetKind::Custom, &target.name);
                let cmd_id = format!("build-command:{proj}:custom-target:{n}");
                n += 1;
                if !target.command.is_empty() {
                    project.commands.push(BuildCommand {
                        id: cmd_id.clone(),
                        tool: "meson".to_string(),
                        argv: target.command.clone(),
                        working_dir: Some(base.display().to_string()),
                        produces: target.outputs.iter().map(rel).collect(),
                        consumes: target.inputs.iter().map(rel).collect(),
                        conditions: None,
                    });
                }
                project.targets.push(CanonicalTarget {
                    id,
                    name: target.name.clone(),
                    kind: CanonicalTargetKind::Custom,
                    sources: target.sources.iter().map(rel).collect(),
                    outputs: target.outputs.iter().map(rel).collect(),
                    required_features: Vec::new(),
                    conditions: None,
                    commands: if target.command.is_empty() {
                        Vec::new()
                    } else {
                        vec![cmd_id]
                    },
                });
            }
        }
    }

    for (i, rc) in model.run_commands.iter().enumerate() {
        let mut argv = vec![rc.program.clone()];
        argv.extend(rc.args.iter().cloned());
        project.commands.push(BuildCommand {
            id: format!("build-command:{proj}:run-command:{i}"),
            tool: rc.program.clone(),
            argv,
            working_dir: Some(root.display().to_string()),
            produces: Vec::new(),
            consumes: Vec::new(),
            conditions: None,
        });
    }
    for (i, gen) in model.generators.iter().enumerate() {
        let mut argv = vec![gen.script.clone()];
        argv.extend(gen.arguments.iter().cloned());
        project.commands.push(BuildCommand {
            id: format!("build-command:{proj}:generator:{i}"),
            tool: gen.script.clone(),
            argv,
            working_dir: Some(root.display().to_string()),
            produces: gen.outputs.iter().map(|o| join_slash(&root, o)).collect(),
            consumes: Vec::new(),
            conditions: None,
        });
    }
    for (i, out) in model.configure_outputs.iter().enumerate() {
        project.targets.push(CanonicalTarget {
            id: format!("build-target:{proj}:artifact:configure:{i}"),
            name: out.clone(),
            kind: CanonicalTargetKind::Artifact,
            sources: Vec::new(),
            outputs: vec![join_slash(&root, out)],
            required_features: Vec::new(),
            conditions: None,
            commands: Vec::new(),
        });
    }
    project
}

/// Lower a parsed package.json into a [`BuildProject`].
///
/// `scripts` become `npm run`/`sh -c` [`BuildCommand`]s (the script
/// body is recorded as argv, not executed), `bin` entries become
/// `script` targets, `workspaces` become members, the four dependency
/// sections become [`CanonicalPackage`]s (`file:`/`link:` → `path`,
/// `git:`/`github:` → `git`, `workspace:` → `workspace`, `npm:` →
/// registry alias), `engines` ranges become [`VariantSource`]s, and
/// `exports`/`imports` conditional maps stay under `npm.*`
/// extensions. Lockfile resolution is *not* performed.
pub fn lower_package_json(model: &PackageModel) -> BuildProject {
    let root = model.manifest_dir.clone();
    let proj = kind_id(BuildProjectKind::Npm, &root);
    let mut project = BuildProject::new(
        BuildProjectKind::Npm,
        proj.clone(),
        root.clone(),
        model.name.clone(),
        model.version.clone(),
    );
    project.set_extension("npm.exports", &model.exports);
    project.set_extension("npm.imports", &model.imports);

    for dir in &model.workspace_dirs {
        project.members.push(BuildUnit {
            id: format!("build-unit:{proj}:workspace:{}", dir.display()),
            name: dir
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| dir.display().to_string()),
            kind: "workspace-member".to_string(),
            root: dir.clone(),
        });
    }

    let origin = model.manifest.display().to_string();
    for (name, range) in &model.engines {
        project.variants.push(VariantSource {
            dimension: VariantDimension::Versions,
            expression: format!("engines.{name} {range}"),
            variant: Variant::agnostic().with_version(name.clone(), range.clone()),
            origin: origin.clone(),
        });
    }

    for (script, body) in &model.scripts {
        project.commands.push(BuildCommand {
            id: format!("npm:script:{proj}:{script}"),
            tool: "npm".to_string(),
            argv: vec!["sh".to_string(), "-c".to_string(), body.clone()],
            working_dir: Some(root.display().to_string()),
            produces: Vec::new(),
            consumes: Vec::new(),
            conditions: None,
        });
    }
    for (cmd, script) in &model.bin {
        project.targets.push(CanonicalTarget {
            id: project.target_id(CanonicalTargetKind::Script, cmd),
            name: cmd.clone(),
            kind: CanonicalTargetKind::Script,
            sources: vec![join_slash(&root, script)],
            outputs: Vec::new(),
            required_features: Vec::new(),
            conditions: None,
            commands: Vec::new(),
        });
    }
    for (field, entry) in [
        ("main", model.main.as_ref()),
        ("module", model.module.as_ref()),
        ("types", model.types.as_ref()),
    ] {
        if let Some(path) = entry {
            project.targets.push(CanonicalTarget {
                id: format!("build-target:{proj}:artifact:{field}"),
                name: field.to_string(),
                kind: CanonicalTargetKind::Artifact,
                sources: Vec::new(),
                outputs: vec![join_slash(&root, path)],
                required_features: Vec::new(),
                conditions: None,
                commands: Vec::new(),
            });
        }
    }

    for dep in &model.dependencies {
        let spec_kind = dep.spec_kind();
        let (source, package) = match spec_kind {
            super::package_json::DepSpecKind::LocalPath => (PackageSource::Path, None),
            super::package_json::DepSpecKind::Git => (PackageSource::Git, None),
            super::package_json::DepSpecKind::Workspace => (PackageSource::Workspace, None),
            super::package_json::DepSpecKind::Alias => {
                // `npm:real-name@range` — best-effort real-name split.
                let real = dep
                    .spec
                    .trim()
                    .strip_prefix("npm:")
                    .and_then(|s| s.split('@').next())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                (PackageSource::Registry, real)
            }
            super::package_json::DepSpecKind::Url => (PackageSource::Unknown, None),
            _ => (PackageSource::Registry, None),
        };
        let kind = match dep.kind {
            NpmDepKind::Normal => PackageKind::Normal,
            NpmDepKind::Dev => PackageKind::Dev,
            NpmDepKind::Peer => PackageKind::Peer,
            NpmDepKind::Optional => PackageKind::Optional,
        };
        project.packages.push(CanonicalPackage {
            name: dep.name.clone(),
            package,
            kind,
            spec: dep.spec.clone(),
            spec_kind: spec_kind.name().to_string(),
            source,
            resolved_version: None,
            purl: match source {
                PackageSource::Registry => Some(format!("pkg:npm/{}", dep.name)),
                _ => None,
            },
        });
    }
    project
}

/// Lower a compile_commands.json database into a [`BuildProject`].
///
/// Each entry becomes a [`BuildCommand`] (tool = argv[0], argv
/// verbatim, `directory` as working dir, resolved file/output as
/// consumes/produces) plus an [`CanonicalTargetKind::Artifact`]
/// target for the compile action — the source file in `sources`, the
/// resolved output (when present) in `outputs`, and the entry's
/// command id in `commands` — so consumers asking "which build step
/// compiles this file?" get a canonical answer. `-D` defines become
/// per-entry [`VariantSource`]s under the `features` dimension (define
/// names only — values unmodeled, matching `CompileEntry::defined_macros`).
/// Entries skipped by the parser are surfaced as diagnostics.
pub fn lower_compile_commands(db: &CompileDatabase) -> BuildProject {
    let root = manifest_dir(&db.database);
    let proj = kind_id(BuildProjectKind::CompileDb, &root);
    let mut project = BuildProject::new(BuildProjectKind::CompileDb, proj, root, None, None);
    if db.skipped_entries > 0 {
        project.push_diagnostic(
            format!(
                "{} compile_commands entries skipped (missing file/arguments)",
                db.skipped_entries
            ),
            &db.database,
        );
    }
    let origin = db.database.display().to_string();
    // Canonical target names must be unique within the project —
    // same-basename outputs/inputs in different directories get an
    // `-<entry index>` suffix (AUDIT-BUILD-004).
    let mut used_names: BTreeMap<String, usize> = BTreeMap::new();
    for (i, entry) in db.entries.iter().enumerate() {
        let tool = entry.compiler().unwrap_or("cc").to_string();
        let mut produces = Vec::new();
        if let Some(out) = entry.resolved_output() {
            produces.push(out.display().to_string().replace('\\', "/"));
        }
        let file = entry
            .resolved_file()
            .display()
            .to_string()
            .replace('\\', "/");
        let cmd_id = format!("build-command:{}:compile:{i}", project.id);
        // Stage-friendly name: the output file name when known,
        // otherwise the source file stem.
        let name = produces
            .first()
            .and_then(|o| {
                Path::new(o)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
            })
            .or_else(|| {
                Path::new(&file)
                    .file_stem()
                    .map(|n| n.to_string_lossy().to_string())
            })
            .unwrap_or_else(|| format!("compile-{i}"));
        let base_name = name;
        let mut name = base_name.clone();
        if used_names.contains_key(&name) {
            name = format!("{base_name}-{i}");
            let mut k = 1;
            while used_names.contains_key(&name) {
                name = format!("{base_name}-{i}-{k}");
                k += 1;
            }
        }
        used_names.insert(name.clone(), i);
        project.targets.push(CanonicalTarget {
            id: project.target_id(CanonicalTargetKind::Artifact, &name),
            name,
            kind: CanonicalTargetKind::Artifact,
            sources: vec![file.clone()],
            outputs: produces.clone(),
            required_features: Vec::new(),
            conditions: None,
            commands: vec![cmd_id.clone()],
        });
        let defines: Vec<String> = entry.defined_macros().into_iter().collect();
        if !defines.is_empty() {
            let mut v = Variant::agnostic();
            for d in &defines {
                v = v.with_feature(d.clone());
            }
            project.variants.push(VariantSource {
                dimension: VariantDimension::Features,
                expression: format!("-D {}", defines.join(" -D ")),
                variant: v,
                origin: origin.clone(),
            });
        }
        project.commands.push(BuildCommand {
            id: cmd_id,
            tool,
            argv: entry.arguments.clone(),
            working_dir: Some(entry.directory.display().to_string()),
            produces,
            consumes: vec![file],
            conditions: None,
        });
    }
    project
}

/// Lower a CMakePresets file into a [`BuildProject`].
///
/// Configure presets become `cmake -G/-D` [`BuildCommand`]s, build
/// presets `cmake --build`, test presets `ctest`; each configure
/// preset's generator/architecture/cache variables become a
/// [`VariantSource`] (platform + `k=v` feature atoms). `inherits`
/// chains are not expanded — recorded under `cmake-presets.inherits`.
pub fn lower_cmake_presets(model: &CMakePresets) -> BuildProject {
    let root = manifest_dir(&model.file);
    let proj = kind_id(BuildProjectKind::CMakePresets, &root);
    let mut project = BuildProject::new(
        BuildProjectKind::CMakePresets,
        proj.clone(),
        root.clone(),
        None,
        None,
    );
    let origin = model.file.display().to_string();

    let mut inherits: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for p in &model.configure_presets {
        inherits.insert(format!("configure:{}", p.name), p.inherits.clone());
        let mut argv = vec!["cmake".to_string(), "-S".to_string(), ".".to_string()];
        if let Some(g) = &p.generator {
            argv.push("-G".to_string());
            argv.push(g.clone());
        }
        if let Some(a) = &p.architecture {
            argv.push("-A".to_string());
            argv.push(a.clone());
        }
        if let Some(t) = &p.toolset {
            argv.push("-T".to_string());
            argv.push(t.clone());
        }
        if let Some(b) = &p.binary_dir {
            argv.push("-B".to_string());
            argv.push(b.clone());
        }
        for (k, v) in &p.cache_variables {
            argv.push(format!("-D{k}={v}"));
        }
        project.commands.push(BuildCommand {
            id: format!("build-command:{proj}:configure:{}", p.name),
            tool: "cmake".to_string(),
            argv,
            working_dir: Some(root.display().to_string()),
            produces: Vec::new(),
            consumes: Vec::new(),
            conditions: None,
        });

        let mut variant = Variant::agnostic();
        if let Some(a) = &p.architecture {
            variant = Variant::platform(a.clone());
        }
        for (k, v) in &p.cache_variables {
            variant = variant.with_feature(format!("{k}={v}"));
        }
        project.variants.push(VariantSource {
            dimension: if p.architecture.is_some() {
                VariantDimension::Platform
            } else {
                VariantDimension::Features
            },
            expression: format!("configure preset {}", p.name),
            variant,
            origin: origin.clone(),
        });
    }
    for p in &model.build_presets {
        inherits.insert(format!("build:{}", p.name), p.inherits.clone());
        let mut argv = vec!["cmake".to_string(), "--build".to_string(), ".".to_string()];
        if let Some(c) = &p.configuration {
            argv.push("--config".to_string());
            argv.push(c.clone());
        }
        project.commands.push(BuildCommand {
            id: format!("build-command:{proj}:build:{}", p.name),
            tool: "cmake".to_string(),
            argv,
            working_dir: Some(root.display().to_string()),
            produces: Vec::new(),
            consumes: Vec::new(),
            conditions: p
                .configuration
                .as_ref()
                .map(|c| Variant::agnostic().with_build_type(c.to_ascii_lowercase())),
        });
        if let Some(c) = &p.configuration {
            project.variants.push(VariantSource {
                dimension: VariantDimension::BuildType,
                expression: format!("build preset {}", p.name),
                variant: Variant::agnostic().with_build_type(c.to_ascii_lowercase()),
                origin: origin.clone(),
            });
        }
    }
    for p in &model.test_presets {
        inherits.insert(format!("test:{}", p.name), p.inherits.clone());
        project.commands.push(BuildCommand {
            id: format!("build-command:{proj}:test:{}", p.name),
            tool: "ctest".to_string(),
            argv: vec!["ctest".to_string(), "--output-on-failure".to_string()],
            working_dir: Some(root.display().to_string()),
            produces: Vec::new(),
            consumes: Vec::new(),
            conditions: None,
        });
    }
    if !inherits.is_empty() {
        project.set_extension("cmake-presets.inherits", &inherits);
    }
    project
}

/// Lower a parsed Maven POM into a [`BuildProject`].
///
/// `<modules>` become members; real dependency sections
/// (`<dependencies>` and profile `<dependencies>` —
/// `dependencyManagement` entries stay under `maven.dependencies`)
/// become [`CanonicalPackage`]s named `groupId:artifactId` with
/// `pkg:maven/` purls (scope `test` → dev, `optional` → optional);
/// profile dependencies are read from `MavenProfile.dependencies`
/// (the native model keeps them out of `MavenModel.dependencies`);
/// each `<profile>` becomes a [`VariantSource`] (activation hints
/// are recorded verbatim, never evaluated); the packaged module
/// becomes one `lib` target. Plugins, repositories, properties,
/// parent, packaging, and unmatched modules stay under `maven.*`
/// extensions — Maven has no canonical command/target-source model
/// yet (conventional `src/main/java` layout is not assumed).
pub fn lower_maven(model: &MavenModel) -> BuildProject {
    let root = manifest_dir(&model.manifest);
    let proj = kind_id(BuildProjectKind::Maven, &root);
    let mut project = BuildProject::new(
        BuildProjectKind::Maven,
        proj.clone(),
        root.clone(),
        model.artifact_id.clone(),
        model.version.clone(),
    );
    project.set_extension("maven.group_id", &model.group_id);
    project.set_extension("maven.packaging", &model.packaging);
    project.set_extension("maven.parent", &model.parent);
    project.set_extension("maven.properties", &model.properties);
    project.set_extension("maven.dependencies", &model.dependencies);
    project.set_extension("maven.profiles", &model.profiles);
    project.set_extension("maven.plugins", &model.build_plugins);
    project.set_extension("maven.repositories", &model.repositories);
    project.set_extension("maven.plugin_repositories", &model.plugin_repositories);
    project.set_extension("maven.modules", &model.modules);
    project.set_extension("maven.unmatched_modules", &model.unmatched_modules);

    for dir in &model.module_dirs {
        project.members.push(BuildUnit {
            id: format!("build-unit:{proj}:module:{}", dir.display()),
            name: dir
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| dir.display().to_string()),
            kind: "module".to_string(),
            root: dir.clone(),
        });
    }
    for m in &model.unmatched_modules {
        project.push_diagnostic(
            format!("module entry resolved to no pom.xml: {m}"),
            &model.manifest,
        );
    }

    let origin = model.manifest.display().to_string();
    for p in &model.profiles {
        project.variants.push(VariantSource {
            dimension: VariantDimension::Custom,
            expression: format!("profile {}", p.id),
            variant: Variant::agnostic().with_feature(format!("profile:{}", p.id)),
            origin: origin.clone(),
        });
    }

    if let Some(artifact) = &model.artifact_id {
        project.targets.push(CanonicalTarget {
            id: project.target_id(CanonicalTargetKind::Lib, artifact),
            name: artifact.clone(),
            kind: CanonicalTargetKind::Lib,
            sources: Vec::new(),
            outputs: Vec::new(),
            required_features: Vec::new(),
            conditions: None,
            commands: Vec::new(),
        });
    }

    let profile_deps = model.profiles.iter().flat_map(|p| p.dependencies.iter());
    for dep in model.dependencies.iter().chain(profile_deps) {
        if !matches!(
            dep.section,
            MavenDepSection::Dependencies | MavenDepSection::ProfileDependencies
        ) {
            continue;
        }
        let kind = if dep.optional {
            PackageKind::Optional
        } else if dep.scope == "test" {
            PackageKind::Dev
        } else {
            PackageKind::Normal
        };
        let (spec, spec_kind) = match &dep.version {
            Some(v) => (v.clone(), "version".to_string()),
            None => (String::new(), "managed".to_string()),
        };
        let purl = match &dep.version {
            Some(v) => Some(format!(
                "pkg:maven/{}/{}@{v}",
                dep.group_id, dep.artifact_id
            )),
            None => Some(format!("pkg:maven/{}/{}", dep.group_id, dep.artifact_id)),
        };
        project.packages.push(CanonicalPackage {
            name: format!("{}:{}", dep.group_id, dep.artifact_id),
            package: None,
            kind,
            spec,
            spec_kind,
            source: PackageSource::Registry,
            resolved_version: None,
            purl,
        });
    }
    project
}

/// Lower a parsed Gradle build script into a [`BuildProject`].
///
/// Declared tasks become `gradle <task>` [`BuildCommand`]s; declared
/// `sourceSets` directories aggregate into one `lib` target's
/// `sources`; dependencies become [`CanonicalPackage`]s
/// (`group:name` coordinates, `pkg:maven/` purls when the group is
/// known — `platform(...)`/`libs.*` opaque notations get
/// `source: unknown` plus a summary diagnostic); the Java
/// toolchain/`sourceCompatibility` becomes a [`VariantSource`].
/// Plugins, repositories, and source-set detail stay under
/// `gradle.*` extensions.
pub fn lower_gradle(model: &GradleModel) -> BuildProject {
    let root = manifest_dir(&model.manifest);
    let proj = kind_id(BuildProjectKind::Gradle, &root);
    let name = model
        .archives_name
        .clone()
        .or_else(|| root.file_name().map(|n| n.to_string_lossy().to_string()));
    let mut project = BuildProject::new(
        BuildProjectKind::Gradle,
        proj.clone(),
        root.clone(),
        name.clone(),
        model.version.clone(),
    );
    project.set_extension("gradle.group", &model.group);
    project.set_extension("gradle.kotlin_dsl", &model.kotlin_dsl);
    project.set_extension("gradle.java_version", &model.java_version);
    project.set_extension("gradle.plugins", &model.plugins);
    project.set_extension("gradle.apply_plugins", &model.apply_plugins);
    project.set_extension("gradle.repositories", &model.repositories);
    project.set_extension("gradle.source_dirs", &model.source_dirs);

    let origin = model.manifest.display().to_string();
    if let Some(v) = &model.java_version {
        project.variants.push(VariantSource {
            dimension: VariantDimension::Versions,
            expression: format!("java toolchain {v}"),
            variant: Variant::agnostic().with_version("java".to_string(), v.clone()),
            origin: origin.clone(),
        });
    }

    for task in &model.tasks {
        project.commands.push(BuildCommand {
            id: format!("build-command:{proj}:task:{task}"),
            tool: "gradle".to_string(),
            argv: vec!["gradle".to_string(), task.clone()],
            working_dir: Some(root.display().to_string()),
            produces: Vec::new(),
            consumes: Vec::new(),
            conditions: None,
        });
    }

    let mut sources: Vec<String> = model
        .source_dirs
        .iter()
        .flat_map(|s| s.dirs.iter().map(|d| join_slash(&root, d)))
        .collect();
    sources.sort();
    sources.dedup();
    if !sources.is_empty() {
        let tname = name.unwrap_or_else(|| "project".to_string());
        project.targets.push(CanonicalTarget {
            id: project.target_id(CanonicalTargetKind::Lib, &tname),
            name: tname,
            kind: CanonicalTargetKind::Lib,
            sources,
            outputs: Vec::new(),
            required_features: Vec::new(),
            conditions: None,
            commands: Vec::new(),
        });
    }

    let mut opaque = 0usize;
    for dep in &model.dependencies {
        if dep.notation_kind == GradleNotation::Opaque {
            opaque += 1;
        }
        let kind = match dep.kind {
            GradleDepKind::Normal | GradleDepKind::Other => PackageKind::Normal,
            GradleDepKind::Test => PackageKind::Dev,
            GradleDepKind::Build => PackageKind::Build,
        };
        let (spec, spec_kind) = match &dep.version {
            Some(v) => (v.clone(), "version".to_string()),
            None if dep.notation_kind == GradleNotation::Opaque => {
                (dep.notation.clone(), "opaque".to_string())
            }
            None => (dep.notation.clone(), "unversioned".to_string()),
        };
        let coord = if dep.group.is_empty() {
            dep.name.clone()
        } else {
            format!("{}:{}", dep.group, dep.name)
        };
        let (source, purl) = if dep.group.is_empty() {
            (PackageSource::Unknown, None)
        } else {
            (
                PackageSource::Registry,
                Some(format!("pkg:maven/{}/{}", dep.group, dep.name)),
            )
        };
        project.packages.push(CanonicalPackage {
            name: coord,
            package: None,
            kind,
            spec,
            spec_kind,
            source,
            resolved_version: None,
            purl,
        });
    }
    if opaque > 0 {
        project.push_diagnostic(
            format!(
                "{opaque} dependencies use opaque notation (version catalog/platform) — coordinates unresolved"
            ),
            &model.manifest,
        );
    }
    project
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmpdir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("strata-buildproj-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn makefile_lowers_targets_edges_and_artifacts() {
        let dir = tmpdir("make");
        let mk = dir.join("Makefile");
        fs::write(
            &mk,
            "all: build report\n\t@echo all\nbuild: src/a.c src/b.c\n\tcc -o build src/a.c src/b.c\nreport: build data.txt\n\t./build > report\n.PHONY: all\n",
        )
        .unwrap();
        let model = super::super::parse_makefile(&mk).unwrap();
        let proj = lower_makefile(&model);
        assert_eq!(proj.kind, BuildProjectKind::Make);
        assert_eq!(proj.id, format!("make:{}", dir.display()));
        // all is phony; build/report are custom.
        let all = proj.targets.iter().find(|t| t.name == "all").unwrap();
        assert_eq!(all.kind, CanonicalTargetKind::Phony);
        let build = proj.targets.iter().find(|t| t.name == "build").unwrap();
        assert_eq!(build.kind, CanonicalTargetKind::Custom);
        // depends_on edges to sibling targets.
        assert!(proj.edges.iter().any(|e| e.kind == EdgeKind::DependsOn
            && e.from == all.id
            && e.to.contains(":custom:build")));
        // Non-target prereqs land in sources.
        assert!(build.sources.iter().any(|s| s == "src/a.c"));
        // Recipes become commands.
        assert_eq!(proj.commands.len(), 3);
        assert!(proj.commands.iter().all(|c| c.tool == "make"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cargo_lowers_targets_packages_variants() {
        let dir = tmpdir("cargo");
        let manifest = dir.join("Cargo.toml");
        fs::write(
            &manifest,
            r#"
[package]
name = "demo"
version = "0.1.0"
edition = "2021"

[features]
serde = []

[dependencies]
serde = { version = "1", features = ["derive"], optional = true }
local = { path = "../local" }

[target.'cfg(windows)'.dependencies]
winapi = "0.3"

[target.x86_64-unknown-linux-gnu.dependencies]
libc = "0.2"

[[bin]]
name = "demo-cli"
path = "src/main.rs"
required-features = ["serde"]
"#,
        )
        .unwrap();
        let model = super::super::cargo::parse_cargo_toml(&manifest).unwrap();
        let proj = lower_cargo(&model);
        assert_eq!(proj.kind, BuildProjectKind::CargoPackage);
        assert_eq!(proj.name.as_deref(), Some("demo"));
        // Optional dep → Optional kind; path dep → path source.
        let serde = proj.packages.iter().find(|p| p.name == "serde").unwrap();
        assert_eq!(serde.kind, PackageKind::Optional);
        assert_eq!(serde.purl.as_deref(), Some("pkg:cargo/serde"));
        let local = proj.packages.iter().find(|p| p.name == "local").unwrap();
        assert_eq!(local.source, PackageSource::Path);
        // cfg target tables → variant sources.
        assert!(proj.variants.iter().any(|v| v.expression == "cfg(windows)"));
        assert!(proj
            .variants
            .iter()
            .any(|v| v.expression == "x86_64-unknown-linux-gnu"));
        // required-features bin → conditions + variant source.
        let bin = proj.targets.iter().find(|t| t.name == "demo-cli").unwrap();
        assert_eq!(bin.required_features, vec!["serde".to_string()]);
        assert!(bin.conditions.is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn package_json_lowers_scripts_bins_deps_engines() {
        let dir = tmpdir("npm");
        let manifest = dir.join("package.json");
        fs::write(
            &manifest,
            r#"{
                "name": "demo-js",
                "version": "1.0.0",
                "bin": {"demo": "./cli.js"},
                "scripts": {"build": "tsc"},
                "engines": {"node": ">=18"},
                "dependencies": {"react": "^18.2.0", "local": "file:../local"},
                "devDependencies": {"vitest": "^1.0.0"}
            }"#,
        )
        .unwrap();
        let model = super::super::package_json::parse_package_json(&manifest).unwrap();
        let proj = lower_package_json(&model);
        assert_eq!(proj.kind, BuildProjectKind::Npm);
        assert_eq!(proj.name.as_deref(), Some("demo-js"));
        assert!(proj
            .targets
            .iter()
            .any(|t| t.kind == CanonicalTargetKind::Script && t.name == "demo"));
        assert!(proj
            .commands
            .iter()
            .any(|c| c.id.starts_with("npm:script:") && c.id.ends_with(":build")));
        let react = proj.packages.iter().find(|p| p.name == "react").unwrap();
        assert_eq!(react.purl.as_deref(), Some("pkg:npm/react"));
        let local = proj.packages.iter().find(|p| p.name == "local").unwrap();
        assert_eq!(local.source, PackageSource::Path);
        assert!(proj
            .variants
            .iter()
            .any(|v| v.dimension == VariantDimension::Versions));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn compile_commands_entries_become_commands_and_targets() {
        let dir = tmpdir("compile-db");
        let db = dir.join("compile_commands.json");
        fs::write(
            &db,
            r#"[{"directory": ".", "file": "src/main.c", "output": "build/main.o",
                 "arguments": ["cc", "-DLINUX", "-c", "src/main.c", "-o", "build/main.o"]},
                {"directory": ".", "file": "src/util.c",
                 "arguments": ["cc", "-c", "src/util.c"]}]"#,
        )
        .unwrap();
        let model = super::super::compile_commands::parse_compile_commands(&db).unwrap();
        let proj = lower_compile_commands(&model);
        assert_eq!(proj.kind, BuildProjectKind::CompileDb);
        assert_eq!(proj.commands.len(), 2);
        // Each entry also yields an Artifact target naming the compile
        // action, with the source file and resolved output attached.
        assert_eq!(proj.targets.len(), 2);
        let main = proj
            .targets
            .iter()
            .find(|t| t.name == "main.o")
            .expect("main.o target");
        assert_eq!(main.kind, CanonicalTargetKind::Artifact);
        assert!(main.sources.iter().any(|s| s.ends_with("src/main.c")));
        assert!(main.outputs.iter().any(|s| s.ends_with("build/main.o")));
        assert_eq!(main.commands.len(), 1);
        let util = proj
            .targets
            .iter()
            .find(|t| t.name == "util")
            .expect("util target");
        assert!(util.outputs.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn maven_lowers_modules_packages_profiles() {
        let dir = tmpdir("maven");
        fs::create_dir_all(dir.join("app")).unwrap();
        fs::write(dir.join("app/pom.xml"), "<project/>").unwrap();
        let manifest = dir.join("pom.xml");
        fs::write(
            &manifest,
            r#"<project>
                <modelVersion>4.0.0</modelVersion>
                <groupId>com.example</groupId>
                <artifactId>demo</artifactId>
                <version>1.0.0</version>
                <packaging>jar</packaging>
                <modules><module>app</module><module>missing</module></modules>
                <dependencies>
                    <dependency><groupId>junit</groupId><artifactId>junit</artifactId>
                        <version>4.13.2</version><scope>test</scope></dependency>
                    <dependency><groupId>com.google.guava</groupId><artifactId>guava</artifactId>
                        <version>33.0.0</version><optional>true</optional></dependency>
                </dependencies>
                <profiles><profile><id>ci</id>
                    <dependencies><dependency><groupId>g</groupId><artifactId>a</artifactId></dependency></dependencies>
                </profile></profiles>
            </project>"#,
        )
        .unwrap();
        let model = super::super::maven::parse_maven_pom(&manifest).unwrap();
        let proj = lower_maven(&model);
        assert_eq!(proj.kind, BuildProjectKind::Maven);
        assert_eq!(proj.name.as_deref(), Some("demo"));
        assert_eq!(proj.version.as_deref(), Some("1.0.0"));
        // Resolved module → member; unresolved → diagnostic.
        assert!(proj.members.iter().any(|m| m.kind == "module"));
        assert!(proj
            .diagnostics
            .iter()
            .any(|d| d.message.contains("missing")));
        // test scope → dev; optional → optional; managed version.
        let junit = proj
            .packages
            .iter()
            .find(|p| p.name == "junit:junit")
            .unwrap();
        assert_eq!(junit.kind, PackageKind::Dev);
        assert_eq!(junit.purl.as_deref(), Some("pkg:maven/junit/junit@4.13.2"));
        let guava = proj
            .packages
            .iter()
            .find(|p| p.name == "com.google.guava:guava")
            .unwrap();
        assert_eq!(guava.kind, PackageKind::Optional);
        // Profile dependency (no version) → managed spec; profile → variant.
        let a = proj.packages.iter().find(|p| p.name == "g:a").unwrap();
        assert_eq!(a.spec_kind, "managed");
        assert!(proj.variants.iter().any(|v| v.expression == "profile ci"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn gradle_lowers_tasks_sources_deps_variants() {
        let dir = tmpdir("gradle");
        let manifest = dir.join("build.gradle");
        fs::write(
            &manifest,
            r#"plugins { id 'java' }
group = 'com.example'
version = '1.0.0'
java { toolchain { languageVersion = JavaLanguageVersion.of(17) } }
dependencies {
    implementation 'com.google.guava:guava:33.0.0-jre'
    testImplementation 'junit:junit:4.13.2'
    implementation libs.netty.core
}
sourceSets { main { java { srcDirs 'src/main/java' } } }
tasks.register('shadowJar')
"#,
        )
        .unwrap();
        let model = super::super::gradle::parse_gradle(&manifest).unwrap();
        let proj = lower_gradle(&model);
        assert_eq!(proj.kind, BuildProjectKind::Gradle);
        // archives_name unset → falls back to the manifest dir name.
        let expected = dir.file_name().unwrap().to_string_lossy().to_string();
        assert_eq!(proj.name.as_deref(), Some(expected.as_str()));
        assert!(proj
            .commands
            .iter()
            .any(|c| c.id.ends_with(":task:shadowJar")));
        let lib = proj
            .targets
            .iter()
            .find(|t| t.kind == CanonicalTargetKind::Lib)
            .unwrap();
        assert!(lib.sources.iter().any(|s| s.ends_with("src/main/java")));
        let guava = proj
            .packages
            .iter()
            .find(|p| p.name == "com.google.guava:guava")
            .unwrap();
        assert_eq!(
            guava.purl.as_deref(),
            Some("pkg:maven/com.google.guava/guava")
        );
        assert_eq!(guava.spec_kind, "version");
        let junit = proj
            .packages
            .iter()
            .find(|p| p.name == "junit:junit")
            .unwrap();
        assert_eq!(junit.kind, PackageKind::Dev);
        // Opaque libs.* notation → unknown source + diagnostic.
        assert!(proj
            .packages
            .iter()
            .any(|p| p.spec_kind == "opaque" && p.source == PackageSource::Unknown));
        assert!(proj
            .diagnostics
            .iter()
            .any(|d| d.message.contains("opaque")));
        assert!(proj
            .variants
            .iter()
            .any(|v| v.dimension == VariantDimension::Versions));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cmake_subdirectory_sources_rebase_to_declaring_scope() {
        // AUDIT-BUILD-003: targets declared in add_subdirectory()'d
        // files record sources relative to that scope; include()d
        // files keep the includer's scope (CMake directory-scope
        // semantics).
        let dir = tmpdir("cmake-sub");
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::create_dir_all(dir.join("cmake")).unwrap();
        let manifest = dir.join("CMakeLists.txt");
        fs::write(
            &manifest,
            "cmake_minimum_required(VERSION 3.20)\nproject(demo)\nadd_subdirectory(sub)\ninclude(cmake/helpers.cmake)\n",
        )
        .unwrap();
        fs::write(
            dir.join("sub/CMakeLists.txt"),
            "add_executable(app main.c helper.c)\nadd_custom_command(OUTPUT gen.c COMMAND gen --out gen.c DEPENDS in.txt)\n",
        )
        .unwrap();
        fs::write(
            dir.join("cmake/helpers.cmake"),
            "add_library(util util.c)\n",
        )
        .unwrap();
        let model = super::super::cmake::parse_cmake(&manifest).unwrap();
        let proj = lower_cmake(&model);
        let app = proj.targets.iter().find(|t| t.name == "app").unwrap();
        assert!(
            app.sources.iter().any(|s| s.ends_with("sub/main.c")),
            "sources: {:?}",
            app.sources
        );
        assert!(app.sources.iter().any(|s| s.ends_with("sub/helper.c")));
        // include()d target keeps the includer's (root) scope.
        let util = proj.targets.iter().find(|t| t.name == "util").unwrap();
        assert!(
            util.sources
                .iter()
                .any(|s| s.ends_with("util.c") && !s.contains("cmake/")),
            "sources: {:?}",
            util.sources
        );
        let cmd = proj
            .commands
            .iter()
            .find(|c| c.id.contains("custom-command"))
            .unwrap();
        assert!(cmd.produces.iter().any(|p| p.ends_with("sub/gen.c")));
        assert!(cmd.consumes.iter().any(|p| p.ends_with("sub/in.txt")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn compile_commands_same_basename_outputs_get_unique_target_ids() {
        // AUDIT-BUILD-004: same-basename outputs in different
        // directories must not collide on canonical target id.
        let dir = tmpdir("cc-collide");
        let db = dir.join("compile_commands.json");
        fs::write(
            &db,
            r#"[{"directory": ".", "file": "a/main.c", "output": "a/main.o",
                 "arguments": ["cc", "-c", "a/main.c", "-o", "a/main.o"]},
                {"directory": ".", "file": "b/main.c", "output": "b/main.o",
                 "arguments": ["cc", "-c", "b/main.c", "-o", "b/main.o"]}]"#,
        )
        .unwrap();
        let model = super::super::compile_commands::parse_compile_commands(&db).unwrap();
        let proj = lower_compile_commands(&model);
        let ids: std::collections::BTreeSet<_> =
            proj.targets.iter().map(|t| t.id.clone()).collect();
        assert_eq!(ids.len(), proj.targets.len());
        assert!(proj.targets.iter().any(|t| t.name == "main.o"));
        assert!(proj.targets.iter().any(|t| t.name == "main.o-1"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lower_manifest_dispatches_by_filename() {
        let dir = tmpdir("manifest");
        let mk = dir.join("Makefile");
        fs::write(&mk, "all:\n\t@echo hi\n").unwrap();
        let proj = lower_manifest(&mk).unwrap().expect("makefile lowers");
        assert_eq!(proj.kind, BuildProjectKind::Make);
        assert!(lower_manifest(&dir.join("README.md")).unwrap().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn merge_dedups_targets_and_commands() {
        let dir = tmpdir("merge");
        let mk = dir.join("Makefile");
        fs::write(&mk, "all:\n\t@echo hi\n").unwrap();
        let model = super::super::parse_makefile(&mk).unwrap();
        let mut a = lower_makefile(&model);
        let b = lower_makefile(&model);
        let before = a.targets.len();
        a.merge(b);
        assert_eq!(a.targets.len(), before);
        assert_eq!(a.commands.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn merge_edge_dedup_includes_conditions() {
        // AUDIT-BUILD-005: edges differing only in `conditions` are
        // distinct; exact duplicates still collapse.
        let mut a = BuildProject::new(
            BuildProjectKind::Make,
            "make:x",
            PathBuf::from("."),
            None,
            None,
        );
        let edge = |conditions: Option<Variant>| BuildEdge {
            kind: EdgeKind::DependsOn,
            from: "t1".to_string(),
            to: "t2".to_string(),
            conditions,
        };
        let linux = Some(Variant::platform("linux"));
        a.edges.push(edge(linux.clone()));
        a.edges.push(edge(None));
        let mut b = BuildProject::new(
            BuildProjectKind::Make,
            "make:y",
            PathBuf::from("."),
            None,
            None,
        );
        b.edges.push(edge(linux));
        b.edges.push(edge(Some(Variant::platform("windows"))));
        a.merge(b);
        assert_eq!(a.edges.len(), 3);
    }

    #[test]
    fn merge_dedups_variants_and_diagnostics() {
        // AUDIT-BUILD-005: exact-duplicate variants/diagnostics from
        // overlapping manifests collapse; differing entries keep both.
        let mut a = BuildProject::new(
            BuildProjectKind::Make,
            "make:x",
            PathBuf::from("."),
            None,
            None,
        );
        let source = |expr: &str| VariantSource {
            dimension: VariantDimension::Features,
            expression: expr.to_string(),
            variant: Variant::agnostic().with_feature("f"),
            origin: "Makefile".to_string(),
        };
        a.variants.push(source("a"));
        a.diagnostics.push(Diagnostic {
            kind: DiagnosticKind::UnsupportedConstruct,
            severity: Severity::Info,
            message: "m1".to_string(),
            file: "Makefile".to_string(),
            row: 0,
            col: 0,
            end_row: None,
            end_col: None,
            snippet: None,
            rule_id: None,
            producer: "build-project".to_string(),
        });
        let mut b = BuildProject::new(
            BuildProjectKind::Make,
            "make:x",
            PathBuf::from("."),
            None,
            None,
        );
        b.variants.push(source("a"));
        b.variants.push(source("b"));
        b.diagnostics.push(Diagnostic {
            kind: DiagnosticKind::UnsupportedConstruct,
            severity: Severity::Info,
            message: "m1".to_string(),
            file: "Makefile".to_string(),
            row: 0,
            col: 0,
            end_row: None,
            end_col: None,
            snippet: None,
            rule_id: None,
            producer: "build-project".to_string(),
        });
        b.diagnostics.push(Diagnostic {
            kind: DiagnosticKind::UnsupportedConstruct,
            severity: Severity::Info,
            message: "m2".to_string(),
            file: "Makefile".to_string(),
            row: 0,
            col: 0,
            end_row: None,
            end_col: None,
            snippet: None,
            rule_id: None,
            producer: "build-project".to_string(),
        });
        a.merge(b);
        assert_eq!(a.variants.len(), 2);
        assert_eq!(a.diagnostics.len(), 2);
    }
}
