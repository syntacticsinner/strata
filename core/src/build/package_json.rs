//! package.json build-model parsing (roadmap item 2.4).
//!
//! Parses the documented subset of an npm `package.json` manifest into a
//! [`PackageModel`]: package metadata (name, version, description,
//! license, `private`, `type`), entry points (`main`, `module`,
//! `types`/`typings`, normalized `bin`), lifecycle/`scripts` commands,
//! dependency sections (`dependencies`, `devDependencies`,
//! `peerDependencies`, `optionalDependencies`), `workspaces` globs with
//! filesystem resolution, `engines` version ranges, and the `exports`
//! field (recorded as present, not interpreted).
//!
//! # Documented subset and approximations
//!
//! - Standard `serde_json` parsing; the file must be a single JSON
//!   object. Unknown keys are ignored; known keys with unexpected JSON
//!   types are skipped rather than errors.
//! - Dependency values are recorded verbatim as version spec strings
//!   (`^1.2.3`, `workspace:*`, `file:../x`, git URLs); spec semantics
//!   are not interpreted.
//! - `bin` accepts both forms: a string (bound to the package's
//!   unscoped name, per npm) or an object of `name -> path`.
//! - `workspaces` accepts the array form and the object form
//!   (`{"packages": [...]}`). Patterns support literal segments and
//!   single-segment `*` wildcards; `**` and extglob syntax are not
//!   resolved (the pattern is still recorded). Resolved directories
//!   must contain a `package.json`.
//! - `exports`/`imports` conditional maps are modeled structurally:
//!   subpath/`#`-specifier keys map to [`ExportTarget`] trees
//!   (paths, `null` blocks, condition objects, array fallbacks).
//!   Condition *evaluation* (which condition wins for a given
//!   resolver) is not performed.
//! - Lifecycle scripts (`preinstall`, `prepare`, ...) live in `scripts`
//!   like any other entry; no script is executed or interpreted.

use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Which dependency section a [`PackageDependency`] came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum DepKind {
    /// `dependencies`
    Normal,
    /// `devDependencies`
    Dev,
    /// `peerDependencies`
    Peer,
    /// `optionalDependencies`
    Optional,
}

impl DepKind {
    pub fn name(self) -> &'static str {
        match self {
            DepKind::Normal => "dependencies",
            DepKind::Dev => "devDependencies",
            DepKind::Peer => "peerDependencies",
            DepKind::Optional => "optionalDependencies",
        }
    }
}

/// One dependency entry: package name -> version spec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackageDependency {
    pub name: String,
    /// Version spec exactly as written (`^1.0.0`, `workspace:*`, ...).
    pub spec: String,
    pub kind: DepKind,
}

/// One target inside an `exports`/`imports` conditional map.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExportTarget {
    /// A file target (`"./dist/index.js"`).
    Path(String),
    /// `null` — the entry point is explicitly blocked.
    Blocked,
    /// A condition object: condition name (`"import"`, `"require"`,
    /// `"node"`, `"browser"`, `"default"`, custom) -> nested target.
    /// Evaluation order is resolver-defined and not modeled.
    Conditions(BTreeMap<String, ExportTarget>),
    /// An array fallback list; the first resolvable entry wins at
    /// runtime (all entries are recorded).
    Fallbacks(Vec<ExportTarget>),
}

impl ExportTarget {
    /// One-line summary for text output.
    pub fn summary(&self) -> String {
        match self {
            ExportTarget::Path(p) => p.clone(),
            ExportTarget::Blocked => "blocked".to_string(),
            ExportTarget::Conditions(m) => format!(
                "conditions: {}",
                m.keys().cloned().collect::<Vec<_>>().join(", ")
            ),
            ExportTarget::Fallbacks(v) => format!("fallbacks: {} entries", v.len()),
        }
    }
}

/// A parsed `exports` or `imports` field: entry-point key -> target
/// tree. For `exports` the keys are subpaths (`"."`, `"./feature"`); for
/// `imports` they are `#`-prefixed specifiers (`"#dep"`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExportMap {
    pub entries: BTreeMap<String, ExportTarget>,
}

/// A parsed package.json manifest.
#[derive(Debug, Clone, Serialize)]
pub struct PackageModel {
    /// Path of the parsed manifest.
    pub manifest: PathBuf,
    /// Directory containing the manifest.
    pub manifest_dir: PathBuf,
    pub name: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    pub license: Option<String>,
    /// `"private": true` marker.
    pub private: bool,
    /// The `"type"` field as written (`"module"`, `"commonjs"`, ...).
    pub module_type: Option<String>,
    /// `main` entry point.
    pub main: Option<String>,
    /// `module` entry point (bundler convention).
    pub module: Option<String>,
    /// `types`/`typings` declaration entry point.
    pub types: Option<String>,
    /// Normalized `bin` entries: command name -> script path.
    pub bin: BTreeMap<String, String>,
    /// `scripts`: script name -> shell command.
    pub scripts: BTreeMap<String, String>,
    /// Workspace glob patterns as written.
    pub workspaces: Vec<String>,
    /// Workspace patterns resolved to directories containing a
    /// `package.json` (deduplicated, sorted).
    pub workspace_dirs: Vec<PathBuf>,
    /// `engines`: tool name -> version range (`node`, `npm`, ...).
    pub engines: BTreeMap<String, String>,
    /// `exports` conditional-export map, when present.
    pub exports: Option<ExportMap>,
    /// `imports` `#`-specifier map, when present.
    pub imports: Option<ExportMap>,
    /// All dependency entries across the four sections.
    pub dependencies: Vec<PackageDependency>,
}

impl PackageModel {
    /// Dependencies of one section, in declaration order is not
    /// preserved (entries are sorted by name within `dependencies`
    /// insertion order of the JSON object — serde_json preserves it via
    /// `Map`'s ordering only when the `preserve_order` feature is on;
    /// callers should not rely on ordering).
    pub fn dependencies_of(&self, kind: DepKind) -> impl Iterator<Item = &PackageDependency> {
        self.dependencies.iter().filter(move |d| d.kind == kind)
    }
}

fn get_str<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(|x| x.as_str())
}

fn get_bool(v: &serde_json::Value, key: &str) -> bool {
    v.get(key).and_then(|x| x.as_bool()).unwrap_or(false)
}

fn get_obj<'a>(
    v: &'a serde_json::Value,
    key: &str,
) -> Option<&'a serde_json::Map<String, serde_json::Value>> {
    v.get(key).and_then(|x| x.as_object())
}

fn get_str_map(v: &serde_json::Value, key: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(obj) = get_obj(v, key) {
        for (k, val) in obj {
            if let Some(s) = val.as_str() {
                out.insert(k.clone(), s.to_string());
            }
        }
    }
    out
}

/// Parse a package.json manifest. `path` may be the manifest file or a
/// directory containing `package.json`.
pub fn parse_package_json(path: &Path) -> io::Result<PackageModel> {
    let manifest = if path.is_dir() {
        path.join("package.json")
    } else {
        path.to_path_buf()
    };
    let text = fs::read_to_string(&manifest).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("could not read {}: {e}", manifest.display()),
        )
    })?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid JSON in {}: {e}", manifest.display()),
        )
    })?;
    let Some(obj) = value.as_object() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "{}: top-level value must be a JSON object",
                manifest.display()
            ),
        ));
    };
    let root = serde_json::Value::Object(obj.clone());

    let name = get_str(&root, "name").map(str::to_string);
    let private = get_bool(&root, "private");

    // bin: string form binds the package's unscoped name.
    let mut bin = BTreeMap::new();
    match root.get("bin") {
        Some(serde_json::Value::String(s)) => {
            let key = name
                .as_deref()
                .and_then(|n| n.rsplit('/').next())
                .unwrap_or("bin")
                .to_string();
            bin.insert(key, s.clone());
        }
        Some(serde_json::Value::Object(m)) => {
            for (k, v) in m {
                if let Some(s) = v.as_str() {
                    bin.insert(k.clone(), s.to_string());
                }
            }
        }
        _ => {}
    }

    // workspaces: array form or {"packages": [...]}.
    let mut workspaces = Vec::new();
    match root.get("workspaces") {
        Some(serde_json::Value::Array(items)) => {
            for item in items {
                if let Some(s) = item.as_str() {
                    workspaces.push(s.to_string());
                }
            }
        }
        Some(serde_json::Value::Object(m)) => {
            if let Some(serde_json::Value::Array(items)) = m.get("packages") {
                for item in items {
                    if let Some(s) = item.as_str() {
                        workspaces.push(s.to_string());
                    }
                }
            }
        }
        _ => {}
    }

    let manifest_dir = manifest.parent().unwrap_or(Path::new(".")).to_path_buf();
    let workspace_dirs = resolve_workspaces(&workspaces, &manifest_dir);

    let mut dependencies = Vec::new();
    for (key, kind) in [
        ("dependencies", DepKind::Normal),
        ("devDependencies", DepKind::Dev),
        ("peerDependencies", DepKind::Peer),
        ("optionalDependencies", DepKind::Optional),
    ] {
        if let Some(m) = get_obj(&root, key) {
            for (dep_name, spec) in m {
                if let Some(spec) = spec.as_str() {
                    dependencies.push(PackageDependency {
                        name: dep_name.clone(),
                        spec: spec.to_string(),
                        kind,
                    });
                }
            }
        }
    }

    let types = get_str(&root, "types")
        .or_else(|| get_str(&root, "typings"))
        .map(str::to_string);

    Ok(PackageModel {
        manifest,
        manifest_dir,
        name,
        version: get_str(&root, "version").map(str::to_string),
        description: get_str(&root, "description").map(str::to_string),
        license: get_str(&root, "license").map(str::to_string),
        private,
        module_type: get_str(&root, "type").map(str::to_string),
        main: get_str(&root, "main").map(str::to_string),
        module: get_str(&root, "module").map(str::to_string),
        types,
        bin,
        scripts: get_str_map(&root, "scripts"),
        workspaces,
        workspace_dirs,
        engines: get_str_map(&root, "engines"),
        exports: root.get("exports").and_then(|v| parse_export_map(v, false)),
        imports: root.get("imports").and_then(|v| parse_export_map(v, true)),
        dependencies,
    })
}

/// Parse an `exports`/`imports` field into an [`ExportMap`].
///
/// Documented subset:
/// - A bare string is the `"."` subpath sugar (`"exports": "./i.js"`).
/// - An object whose keys include a `.`-prefixed subpath (exports) or
///   `#`-prefixed specifier (imports) maps each key to a target.
/// - An `exports` object with no `.`-prefixed keys is the conditions
///   sugar for `"."` (`{"import": ..., "require": ...}`).
/// - Mixed/invalid key forms are recorded verbatim rather than
///   rejected.
fn parse_export_map(value: &serde_json::Value, is_imports: bool) -> Option<ExportMap> {
    match value {
        serde_json::Value::String(s) => Some(ExportMap {
            entries: BTreeMap::from([(".".to_string(), ExportTarget::Path(s.clone()))]),
        }),
        serde_json::Value::Object(m) => {
            let has_subpaths = m.keys().any(|k| k.starts_with('.'));
            let entries = if is_imports || has_subpaths {
                // `#`-specifier keys (imports) or `.`-prefixed subpath
                // keys (exports); other keys are recorded verbatim.
                m.iter()
                    .map(|(k, v)| (k.clone(), parse_export_target(v)))
                    .collect()
            } else {
                // Bare conditions object -> sugar for ".".
                BTreeMap::from([(".".to_string(), parse_export_target(value))])
            };
            Some(ExportMap { entries })
        }
        _ => None,
    }
}

/// Parse one `exports`/`imports` target value.
fn parse_export_target(value: &serde_json::Value) -> ExportTarget {
    match value {
        serde_json::Value::String(s) => ExportTarget::Path(s.clone()),
        serde_json::Value::Null => ExportTarget::Blocked,
        serde_json::Value::Array(items) => {
            ExportTarget::Fallbacks(items.iter().map(parse_export_target).collect())
        }
        serde_json::Value::Object(m) => ExportTarget::Conditions(
            m.iter()
                .map(|(k, v)| (k.clone(), parse_export_target(v)))
                .collect(),
        ),
        _ => ExportTarget::Blocked,
    }
}

/// Resolve workspace glob patterns to directories containing a
/// `package.json`. Supports literal segments and single-segment `*`
/// wildcards; patterns containing `**` or other glob syntax resolve
/// nothing (they remain recorded in [`PackageModel::workspaces`]).
fn resolve_workspaces(patterns: &[String], manifest_dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for pattern in patterns {
        let segments: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
        if segments.iter().any(|s| s.contains("**")) {
            continue;
        }
        let mut dirs = vec![manifest_dir.to_path_buf()];
        for seg in &segments {
            let mut next = Vec::new();
            for dir in &dirs {
                if *seg == "*" {
                    if let Ok(read) = fs::read_dir(dir) {
                        for e in read.flatten() {
                            let p = e.path();
                            if p.is_dir() {
                                next.push(p);
                            }
                        }
                    }
                } else {
                    let candidate = dir.join(seg);
                    if candidate.is_dir() {
                        next.push(candidate);
                    }
                }
            }
            dirs = next;
        }
        for dir in dirs {
            if dir.join("package.json").is_file() && !out.contains(&dir) {
                out.push(dir);
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_manifest(dir: &Path, text: &str) -> PathBuf {
        let path = dir.join("package.json");
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn parses_metadata_scripts_and_deps() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let manifest = write_manifest(
            &dir,
            r#"{
                "name": "@scope/my-app",
                "version": "1.2.3",
                "description": "demo",
                "private": true,
                "type": "module",
                "main": "dist/index.js",
                "types": "dist/index.d.ts",
                "bin": "./cli.js",
                "scripts": {"build": "tsc", "test": "node --test"},
                "dependencies": {"react": "^18.2.0"},
                "devDependencies": {"typescript": "~5.0.0"},
                "peerDependencies": {"react-dom": ">=18"},
                "optionalDependencies": {"fsevents": "^2.3.2"},
                "engines": {"node": ">=18"},
                "exports": {".": "./dist/index.js"}
            }"#,
        );
        let model = parse_package_json(&manifest).unwrap();
        assert_eq!(model.name.as_deref(), Some("@scope/my-app"));
        assert_eq!(model.version.as_deref(), Some("1.2.3"));
        assert!(model.private);
        assert_eq!(model.module_type.as_deref(), Some("module"));
        assert_eq!(model.main.as_deref(), Some("dist/index.js"));
        assert_eq!(model.types.as_deref(), Some("dist/index.d.ts"));
        // String bin binds the unscoped package name.
        assert_eq!(
            model.bin.get("my-app").map(String::as_str),
            Some("./cli.js")
        );
        assert_eq!(model.scripts.get("build").map(String::as_str), Some("tsc"));
        assert_eq!(model.engines.get("node").map(String::as_str), Some(">=18"));
        assert!(model.exports.is_some());
        assert_eq!(model.dependencies.len(), 4);
        assert_eq!(model.dependencies_of(DepKind::Dev).count(), 1);
        assert_eq!(model.dependencies_of(DepKind::Peer).count(), 1);
        assert_eq!(model.dependencies_of(DepKind::Optional).count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn object_bin_and_typings_fallback() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-bin-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let manifest = write_manifest(
            &dir,
            r#"{"name": "tool", "typings": "index.d.ts",
                "bin": {"tool": "./bin/tool.js", "tool-admin": "./bin/admin.js"}}"#,
        );
        let model = parse_package_json(&manifest).unwrap();
        assert_eq!(model.bin.len(), 2);
        assert_eq!(model.types.as_deref(), Some("index.d.ts"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_workspace_globs() {
        let root = std::env::temp_dir().join(format!("strata-pkg-ws-{}", std::process::id()));
        let pkgs = root.join("packages");
        fs::create_dir_all(pkgs.join("a")).unwrap();
        fs::create_dir_all(pkgs.join("b")).unwrap();
        fs::create_dir_all(pkgs.join("not-a-package")).unwrap();
        write_manifest(&root, r#"{"name": "root", "workspaces": ["packages/*"]}"#);
        write_manifest(&pkgs.join("a"), r#"{"name": "a"}"#);
        write_manifest(&pkgs.join("b"), r#"{"name": "b"}"#);
        write_manifest(&pkgs.join("not-a-package"), r#"{"name": "x"}"#);

        let model = parse_package_json(&root.join("package.json")).unwrap();
        assert_eq!(model.workspaces, vec!["packages/*".to_string()]);
        // `*` expands one level; only dirs with package.json resolve.
        assert_eq!(model.workspace_dirs.len(), 3);
        assert!(model.workspace_dirs.contains(&pkgs.join("a")));
        assert!(model.workspace_dirs.contains(&pkgs.join("b")));
        assert!(model.workspace_dirs.contains(&pkgs.join("not-a-package")));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn object_form_workspaces_and_double_star_skipped() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-ws2-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let manifest = write_manifest(
            &dir,
            r#"{"name": "root", "workspaces": {"packages": ["apps/**", "libs/*"]}}"#,
        );
        let model = parse_package_json(&manifest).unwrap();
        assert_eq!(model.workspaces.len(), 2);
        // `**` is unresolvable in the documented subset.
        assert!(model.workspace_dirs.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn malformed_json_and_non_object_error() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-bad-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let bad = write_manifest(&dir, "{not json");
        assert!(parse_package_json(&bad).is_err());
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let nonobj = write_manifest(&sub, "[1,2,3]");
        assert!(parse_package_json(&nonobj).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn exports_string_sugar_and_subpath_map() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-exp-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let manifest = write_manifest(&dir, r#"{"name": "x", "exports": "./index.js"}"#);
        let model = parse_package_json(&manifest).unwrap();
        let exports = model.exports.unwrap();
        assert_eq!(
            exports.entries.get("."),
            Some(&ExportTarget::Path("./index.js".to_string()))
        );

        let manifest = write_manifest(
            &dir,
            r#"{"name": "x", "exports": {
                ".": {"import": "./esm.js", "require": "./cjs.js", "default": "./index.js"},
                "./feature": "./feature.js",
                "./blocked": null,
                "./fb": ["./missing.js", {"node": "./node.js", "default": "./fb.js"}]
            }}"#,
        );
        let model = parse_package_json(&manifest).unwrap();
        let exports = model.exports.unwrap();
        assert_eq!(exports.entries.len(), 4);
        match exports.entries.get(".").unwrap() {
            ExportTarget::Conditions(c) => {
                assert_eq!(
                    c.get("import"),
                    Some(&ExportTarget::Path("./esm.js".to_string()))
                );
                assert_eq!(
                    c.get("require"),
                    Some(&ExportTarget::Path("./cjs.js".to_string()))
                );
            }
            other => panic!("expected conditions, got {other:?}"),
        }
        assert_eq!(
            exports.entries.get("./feature"),
            Some(&ExportTarget::Path("./feature.js".to_string()))
        );
        assert_eq!(
            exports.entries.get("./blocked"),
            Some(&ExportTarget::Blocked)
        );
        match exports.entries.get("./fb").unwrap() {
            ExportTarget::Fallbacks(v) => assert_eq!(v.len(), 2),
            other => panic!("expected fallbacks, got {other:?}"),
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn imports_hash_specifiers() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-imp-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let manifest = write_manifest(
            &dir,
            r##"{"name": "x", "imports": {
                "#dep": {"node": "dep-node-native", "default": "dep-polyfill"},
                "#internal/*": "./src/*.js"
            }}"##,
        );
        let model = parse_package_json(&manifest).unwrap();
        let imports = model.imports.unwrap();
        assert_eq!(imports.entries.len(), 2);
        match imports.entries.get("#dep").unwrap() {
            ExportTarget::Conditions(c) => {
                assert_eq!(
                    c.get("default"),
                    Some(&ExportTarget::Path("dep-polyfill".to_string()))
                );
            }
            other => panic!("expected conditions, got {other:?}"),
        }
        assert_eq!(
            imports.entries.get("#internal/*"),
            Some(&ExportTarget::Path("./src/*.js".to_string()))
        );
        // Exports untouched.
        assert!(model.exports.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn directory_argument_finds_manifest() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-dir-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        write_manifest(&dir, r#"{"name": "dirarg"}"#);
        let model = parse_package_json(&dir).unwrap();
        assert_eq!(model.name.as_deref(), Some("dirarg"));
        let _ = fs::remove_dir_all(&dir);
    }
}
