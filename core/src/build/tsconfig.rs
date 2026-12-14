//! tsconfig.json / jsconfig.json parsing (roadmap 2C remaining slice;
//! build-model coverage for the TypeScript/JavaScript ecosystem).
//!
//! `tsconfig.json` (and the JavaScript-only `jsconfig.json`, same
//! shape) declares a project's compiler settings: `compilerOptions`,
//! `include`/`exclude`/`files` globs, project `references`, and
//! `extends` chains pulling in base configurations. This module parses
//! the documented subset into a [`TsConfig`] model with `extends`
//! resolution and merge semantics approximating `tsc`.
//!
//! # Documented subset and approximations
//!
//! - **JSONC input**: tsconfig files permit `//` and `/* */` comments
//!   and trailing commas. [`strip_jsonc`] removes them with a
//!   string/escape-aware scan before `serde_json` parsing; `//` inside
//!   strings (URLs) is preserved.
//! - **`extends`**: a string or array of specifiers. Relative and
//!   absolute specs (`./base.json`, `../tsconfig.base.json`,
//!   `/abs/path`) resolve against the config file's directory —
//!   candidates are the literal path, `<path>.json`, and
//!   `<path>/tsconfig.json`. Non-relative specifiers are package
//!   lookups (`@tsconfig/node18/tsconfig.json`, `tsconfig/bases`)
//!   resolved through `node_modules`: ancestors of the config
//!   directory are probed (bounded at eight levels, stopping after a
//!   `.git` root) for `node_modules/<spec>`, `<spec>.json`, and
//!   `<spec>/tsconfig.json` — the nearest hit wins, matching tsc's
//!   node resolution closely enough for config inheritance
//!   (decision: `docs/decisions/tsconfig-package-extends.md`). Only
//!   the referenced file is read; `node_modules` is never scanned.
//!   Missing targets are recorded unresolved (tsc errors; we degrade
//!   to the child's own settings). Circular extends are detected via
//!   a canonical-path stack and skipped with a note.
//! - **Merge semantics**: bases merge left-to-right, then the child —
//!   later entries win. `compilerOptions` merge key-by-key (child key
//!   overrides base). Top-level `include`/`exclude`/`files`/
//!   `references`/`compileOnSave` are inherited only when the child
//!   omits them (tsc overwrites rather than concatenates).
//!   `watchOptions`/`typeAcquisition` and unrecognized keys are
//!   ignored; unknown `compilerOptions` keys participate in the merge
//!   but are not surfaced on [`CompilerOptions`].
//! - **`files`/`include`/`exclude`/`references`** keep their glob
//!   strings verbatim — no filesystem expansion. Per tsc semantics,
//!   relative paths in an inherited config resolve against the config
//!   file they originated in; [`TsConfig::field_sources`] records
//!   that origin per effective field so consumers can resolve
//!   correctly (AUDIT-BUILD-002).
//! - **jsconfig.json** parses identically; JS-only option differences
//!   are not distinguished.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Maximum `extends` chain depth (roadmap 4.4 input hardening): a
/// chain of distinct base configs could otherwise recurse without
/// bound and overflow the stack on hostile input. The `visited` set
/// holds exactly the current DFS path, so its length is the depth.
const MAX_EXTENDS_DEPTH: usize = 64;

/// A normalized tsconfig/jsconfig model: effective (post-`extends`)
/// settings plus provenance for the chain that produced them.
#[derive(Debug, Clone, Serialize)]
pub struct TsConfig {
    /// Path of the config file this model was parsed from.
    pub file: PathBuf,
    /// `extends` entries across the whole chain in DFS declaration
    /// order (a file's own specs precede its ancestors'), with
    /// resolution status.
    pub extends: Vec<ExtendRef>,
    /// Resolved ancestor config files that contributed settings, in
    /// merge order (deduplicated).
    pub base_files: Vec<PathBuf>,
    /// Effective `compilerOptions` after merging the extends chain.
    pub compiler_options: CompilerOptions,
    /// Effective `include` globs (empty when unset everywhere).
    pub include: Vec<String>,
    /// Effective `exclude` globs (empty when unset everywhere).
    pub exclude: Vec<String>,
    /// Effective `files` entries (empty when unset everywhere).
    pub files: Vec<String>,
    /// Effective project `references`.
    pub references: Vec<ProjectReference>,
    /// Effective `compileOnSave` flag, when set.
    pub compile_on_save: Option<bool>,
    /// Per-field provenance: maps each effective field to the config
    /// file it was inherited from (AUDIT-BUILD-002). Keys are
    /// `"include"`, `"exclude"`, `"files"`, `"references"`,
    /// `"compileOnSave"`, and `"compilerOptions.<key>"` for each
    /// effective `compilerOptions` entry (key spelling as written).
    /// tsc resolves relative paths in an inherited config against the
    /// config file they originated in — consumers resolving
    /// `include`/`files`/path-valued options should join them to
    /// `field_sources[field].parent()`, not to [`TsConfig::file`]'s
    /// directory. Paths are as resolved during extends resolution
    /// (not necessarily canonicalized).
    pub field_sources: BTreeMap<String, PathBuf>,
}

/// One `extends` entry with its resolution outcome.
#[derive(Debug, Clone, Serialize)]
pub struct ExtendRef {
    /// The specifier as written (`"./base.json"`, `"@tsconfig/node18"`).
    pub spec: String,
    /// Resolved config file for relative/absolute specs and
    /// `node_modules` package lookups; `None` for missing targets. A
    /// resolved entry may still carry `note = "circular extends"`
    /// when the merge skipped it to break a cycle.
    pub resolved: Option<PathBuf>,
    /// Resolution/merge note: `"package specifier not found under
    /// node_modules"`, `"package specifier with '..' segments is not
    /// resolvable"`, `"extends target not found"`, or
    /// `"circular extends"`.
    pub note: Option<String>,
}

/// A `references[]` project-reference entry.
#[derive(Debug, Clone, Serialize)]
pub struct ProjectReference {
    /// Path to the referenced project's config directory/file, as
    /// written (relative to this config's directory).
    pub path: String,
}

/// `compilerOptions` subset surfaced on the model. Every field is
/// optional: `None` means unset after the extends merge (tsc applies
/// its own defaults at build time). Serde `camelCase` matches the
/// on-disk spelling; unrecognized options are dropped from this view
/// but still participate in extends merging.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CompilerOptions {
    // Language target / module resolution.
    /// Emit/language target verbatim (`"ES2020"`, `"esnext"`).
    pub target: Option<String>,
    /// Module kind (`"NodeNext"`, `"ESNext"`, `"commonjs"`, ...).
    pub module: Option<String>,
    /// Module resolution strategy (`"bundler"`, `"node16"`, ...).
    pub module_resolution: Option<String>,
    /// JSX factory mode (`"react-jsx"`, `"preserve"`, ...).
    pub jsx: Option<String>,
    /// `lib` entries (`"es2020"`, `"dom"`, ...).
    pub lib: Vec<String>,
    /// `types` allowlist entries.
    pub types: Vec<String>,
    /// `typeRoots` directories.
    pub type_roots: Vec<String>,
    /// `baseUrl` for non-relative module resolution.
    pub base_url: Option<String>,
    /// `paths` mapping: pattern -> candidate specifiers.
    pub paths: BTreeMap<String, Vec<String>>,
    /// `rootDirs` virtual directory merge roots.
    pub root_dirs: Vec<String>,
    // Strictness flags.
    pub strict: Option<bool>,
    pub strict_null_checks: Option<bool>,
    pub strict_function_types: Option<bool>,
    pub strict_bind_call_apply: Option<bool>,
    pub strict_property_initialization: Option<bool>,
    pub no_implicit_any: Option<bool>,
    pub no_implicit_this: Option<bool>,
    pub always_strict: Option<bool>,
    pub use_unknown_in_catch_variables: Option<bool>,
    pub exact_optional_property_types: Option<bool>,
    pub no_unchecked_indexed_access: Option<bool>,
    pub no_implicit_returns: Option<bool>,
    pub no_fallthrough_cases_in_switch: Option<bool>,
    pub no_implicit_override: Option<bool>,
    pub no_property_access_from_index_signature: Option<bool>,
    // Emit / interop / checking conveniences.
    pub allow_js: Option<bool>,
    pub check_js: Option<bool>,
    pub isolated_modules: Option<bool>,
    pub verbatim_module_syntax: Option<bool>,
    pub resolve_json_module: Option<bool>,
    pub es_module_interop: Option<bool>,
    pub allow_synthetic_default_imports: Option<bool>,
    pub force_consistent_casing_in_file_names: Option<bool>,
    pub skip_lib_check: Option<bool>,
    pub declaration: Option<bool>,
    pub emit_declaration_only: Option<bool>,
    pub source_map: Option<bool>,
    pub composite: Option<bool>,
    pub incremental: Option<bool>,
    /// `outDir` emit directory.
    pub out_dir: Option<String>,
    /// `rootDir` input root.
    pub root_dir: Option<String>,
    /// `tsBuildInfoFile` incremental state file.
    pub ts_build_info_file: Option<String>,
}

/// Intermediate per-file shape before extends merging.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RawConfig {
    /// `extends`: string or array of strings (kept as `Value`; both
    /// forms are legal and normalized by [`extends_specs`]).
    extends: Option<serde_json::Value>,
    /// Raw `compilerOptions` object — merged key-wise across the chain
    /// before typed decoding, so unknown keys survive the merge.
    compiler_options: serde_json::Map<String, serde_json::Value>,
    include: Option<Vec<String>>,
    exclude: Option<Vec<String>>,
    files: Option<Vec<String>>,
    references: Option<Vec<RawReference>>,
    compile_on_save: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct RawReference {
    path: String,
}

/// Intermediate merged state: raw option map plus resolved lists.
/// `sources` records which config file contributed each effective
/// field (see [`TsConfig::field_sources`]).
#[derive(Default)]
struct Merged {
    compiler_options: serde_json::Map<String, serde_json::Value>,
    include: Option<Vec<String>>,
    exclude: Option<Vec<String>>,
    files: Option<Vec<String>>,
    references: Option<Vec<RawReference>>,
    compile_on_save: Option<bool>,
    sources: BTreeMap<String, PathBuf>,
}

/// Source-map key for a `compilerOptions` entry (key spelling as
/// written in the config file).
fn option_source_key(key: &str) -> String {
    format!("compilerOptions.{key}")
}

impl Merged {
    /// Overlay `other` onto `self`: `other` wins on conflicts
    /// (tsc's later-wins rule). List fields replace wholesale —
    /// matching tsc's overwrite-not-concat semantics for
    /// include/exclude/files/references. Provenance follows the same
    /// rule: a field taken from `other` keeps `other`'s recorded
    /// origin file.
    fn absorb(&mut self, other: Merged) {
        for (k, v) in other.compiler_options {
            let sk = option_source_key(&k);
            if let Some(src) = other.sources.get(&sk) {
                self.sources.insert(sk, src.clone());
            }
            self.compiler_options.insert(k, v);
        }
        macro_rules! take_field {
            ($field:ident, $key:literal) => {
                if other.$field.is_some() {
                    if let Some(src) = other.sources.get($key) {
                        self.sources.insert($key.to_string(), src.clone());
                    }
                    self.$field = other.$field;
                }
            };
        }
        take_field!(include, "include");
        take_field!(exclude, "exclude");
        take_field!(files, "files");
        take_field!(references, "references");
        take_field!(compile_on_save, "compileOnSave");
    }
}

/// Parse `path` (a `tsconfig.json`/`jsconfig.json` file) into a
/// [`TsConfig`] with its `extends` chain resolved and merged.
pub fn parse_tsconfig(path: &Path) -> io::Result<TsConfig> {
    let mut visited = BTreeSet::new();
    let mut extends_out = Vec::new();
    let mut bases_out = Vec::new();
    let merged = load_merged(path, &mut visited, &mut extends_out, &mut bases_out)?;
    let compiler_options = serde_json::from_value(serde_json::Value::Object(
        merged.compiler_options,
    ))
    .map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid compilerOptions in {}: {e}", path.display()),
        )
    })?;
    // Ancestors recorded in DFS pre-order; deduplicate (diamond
    // extends chains visit shared bases more than once).
    let mut seen = BTreeSet::new();
    let base_files: Vec<PathBuf> = bases_out
        .into_iter()
        .filter(|p| seen.insert(p.clone()))
        .collect();
    Ok(TsConfig {
        file: path.to_path_buf(),
        extends: extends_out,
        base_files,
        compiler_options,
        include: merged.include.unwrap_or_default(),
        exclude: merged.exclude.unwrap_or_default(),
        files: merged.files.unwrap_or_default(),
        references: merged
            .references
            .unwrap_or_default()
            .into_iter()
            .map(|r| ProjectReference { path: r.path })
            .collect(),
        compile_on_save: merged.compile_on_save,
        field_sources: merged.sources,
    })
}

/// Locate a tsconfig/jsconfig file for `path`: `path` itself when it
/// is a file, else `<dir>/tsconfig.json` then `<dir>/jsconfig.json`.
pub fn find_tsconfig(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    for name in ["tsconfig.json", "jsconfig.json"] {
        let candidate = path.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Load one config file and merge its extends chain. `visited` is the
/// canonical-path stack guarding cycles (inserted on entry, removed on
/// exit so diamonds re-merge shared bases); `bases_out` collects each
/// resolved ancestor in DFS pre-order for [`TsConfig::base_files`].
fn load_merged(
    path: &Path,
    visited: &mut BTreeSet<PathBuf>,
    extends_out: &mut Vec<ExtendRef>,
    bases_out: &mut Vec<PathBuf>,
) -> io::Result<Merged> {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let raw = parse_raw(path)?;
    visited.insert(canonical.clone());

    // Resolve extends specs; bases merge left-to-right.
    let mut merged = Merged::default();
    for spec in extends_specs(&raw.extends) {
        let (resolved, note) = resolve_extends(&spec, path.parent().unwrap_or(Path::new("")));
        extends_out.push(ExtendRef {
            spec: spec.clone(),
            resolved: resolved.clone(),
            note: note.clone(),
        });
        if let Some(base) = resolved {
            let base_canon = base.canonicalize().unwrap_or_else(|_| base.clone());
            if visited.contains(&base_canon) {
                // Circular extends — record and skip this branch.
                if let Some(last) = extends_out.last_mut() {
                    last.note = Some("circular extends".to_string());
                }
                continue;
            }
            if visited.len() >= MAX_EXTENDS_DEPTH {
                // Depth limit — record and skip this branch rather
                // than recursing until the stack overflows.
                if let Some(last) = extends_out.last_mut() {
                    last.note = Some("extends depth limit exceeded".to_string());
                }
                continue;
            }
            let base_merged = load_merged(&base, visited, extends_out, bases_out)?;
            // Post-order: deepest ancestors record before their
            // children, matching merge order.
            bases_out.push(base_canon);
            merged.absorb(base_merged);
        }
    }
    // Child settings overlay every base; fields this file sets record
    // it as their provenance origin.
    let mut own = Merged {
        compiler_options: raw.compiler_options,
        include: raw.include,
        exclude: raw.exclude,
        files: raw.files,
        references: raw.references,
        compile_on_save: raw.compile_on_save,
        sources: BTreeMap::new(),
    };
    let option_keys: Vec<String> = own.compiler_options.keys().cloned().collect();
    for key in option_keys {
        own.sources
            .insert(option_source_key(&key), path.to_path_buf());
    }
    for (is_set, key) in [
        (own.include.is_some(), "include"),
        (own.exclude.is_some(), "exclude"),
        (own.files.is_some(), "files"),
        (own.references.is_some(), "references"),
        (own.compile_on_save.is_some(), "compileOnSave"),
    ] {
        if is_set {
            own.sources.insert(key.to_string(), path.to_path_buf());
        }
    }
    merged.absorb(own);
    visited.remove(&canonical);
    Ok(merged)
}

/// Normalize the `extends` field (string or array of strings) into a
/// specifier list. Non-string entries are ignored.
fn extends_specs(value: &Option<serde_json::Value>) -> Vec<String> {
    match value {
        Some(serde_json::Value::String(s)) => vec![s.clone()],
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

/// Resolve one extends specifier. Relative/absolute specs resolve
/// against `dir` with `.json`/`tsconfig.json` fallbacks; anything else
/// is a package specifier resolved through `node_modules` lookup (see
/// [`resolve_package_extends`]).
fn resolve_extends(spec: &str, dir: &Path) -> (Option<PathBuf>, Option<String>) {
    let is_relative = spec.starts_with("./")
        || spec.starts_with("../")
        || spec == "."
        || spec == ".."
        || spec.starts_with('/')
        || (cfg!(windows) && spec.as_bytes().get(1) == Some(&b':'));
    if !is_relative {
        return resolve_package_extends(spec, dir);
    }
    let base = Path::new(spec);
    let base = if base.is_absolute() {
        base.to_path_buf()
    } else {
        dir.join(base)
    };
    let mut candidates = vec![base.clone()];
    if base.extension().is_none() {
        candidates.push(base.with_extension("json"));
    }
    candidates.push(base.join("tsconfig.json"));
    for candidate in candidates {
        if candidate.is_file() {
            return (Some(candidate), None);
        }
    }
    (None, Some("extends target not found".to_string()))
}

/// Resolve a package-style `extends` specifier through `node_modules`
/// lookup (decision:
/// `docs/decisions/tsconfig-package-extends.md`). Walks `dir`'s
/// ancestors bounded at eight levels — stopping after the directory
/// containing `.git`, matching `compile_commands` discovery — probing
/// `<anc>/node_modules/<spec>`, `<spec>.json`, and
/// `<spec>/tsconfig.json` in order; the nearest hit wins. Specs with
/// `..` segments are rejected so lookups cannot escape `node_modules`.
/// Only the referenced config file is read — `node_modules` contents
/// are never scanned or indexed.
fn resolve_package_extends(spec: &str, dir: &Path) -> (Option<PathBuf>, Option<String>) {
    // Split on both separators: on Windows `\` is a path separator, so
    // a spec like `..\..\x` must not slip past the `..` guard.
    if spec.split(['/', '\\']).any(|seg| seg == "..") {
        return (
            None,
            Some("package specifier with '..' segments is not resolvable".to_string()),
        );
    }
    let abs = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    for (i, anc) in abs.ancestors().enumerate() {
        if i > 8 {
            break;
        }
        if !anc.is_dir() {
            continue;
        }
        let nm = anc.join("node_modules");
        let spec_path = Path::new(spec);
        for candidate in [
            nm.join(spec_path),
            nm.join(format!("{spec}.json")),
            nm.join(spec_path).join("tsconfig.json"),
        ] {
            if candidate.is_file() {
                return (Some(candidate), None);
            }
        }
        if anc.join(".git").exists() {
            break;
        }
    }
    (
        None,
        Some("package specifier not found under node_modules".to_string()),
    )
}

/// Parse one config file's raw (unmerged) shape.
fn parse_raw(path: &Path) -> io::Result<RawConfig> {
    let text = fs::read_to_string(path)?;
    let stripped = strip_jsonc(&text);
    let value: serde_json::Value = serde_json::from_str(&stripped).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid JSON in {}: {e}", path.display()),
        )
    })?;
    if !value.is_object() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: top-level value must be an object", path.display()),
        ));
    }
    serde_json::from_value(value).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid tsconfig shape in {}: {e}", path.display()),
        )
    })
}

/// Remove `//` and `/* */` comments and trailing commas from JSONC
/// text, preserving string contents (including `//` inside strings).
/// This is a lexical pass, not a parser — it assumes the input is
/// otherwise well-formed JSON. Bytes are copied verbatim: every
/// delimiter the scan inspects is ASCII, so multi-byte UTF-8
/// sequences pass through unchanged.
fn strip_jsonc(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            out.push(b);
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => {
                in_string = true;
                out.push(b'"');
                i += 1;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                // Line comment: skip to newline (keep the newline).
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                // Block comment: skip to */.
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
            }
            _ => {
                out.push(b);
                i += 1;
            }
        }
    }
    // Input was valid UTF-8 and only ASCII bytes were elided, so the
    // stripped output is valid UTF-8.
    strip_trailing_commas(&String::from_utf8(out).expect("utf-8 passthrough"))
}

/// Remove commas that immediately precede `}` or `]` (ignoring
/// whitespace), which JSONC permits. Like [`strip_jsonc`], bytes are
/// copied verbatim so non-ASCII string contents survive.
fn strip_trailing_commas(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            out.push(b);
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_string = true;
            out.push(b'"');
            i += 1;
            continue;
        }
        if b == b',' {
            // Look ahead past whitespace for a closer.
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && (bytes[j] == b'}' || bytes[j] == b']') {
                i += 1;
                continue;
            }
        }
        out.push(b);
        i += 1;
    }
    String::from_utf8(out).expect("utf-8 passthrough")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("strata-tsconfig-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn strips_comments_and_trailing_commas() {
        let jsonc = r#"{
            // line comment
            "a": 1, /* block
            comment */
            "url": "https://example.com//x",
            "list": [1, 2,],
        }"#;
        let v: serde_json::Value = serde_json::from_str(&strip_jsonc(jsonc)).unwrap();
        assert_eq!(v["a"], 1);
        assert_eq!(v["url"], "https://example.com//x");
        assert_eq!(v["list"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn preserves_non_ascii_utf8() {
        // Multi-byte UTF-8 sequences must survive the byte-wise
        // comment/trailing-comma strips unchanged (AUDIT-BUILD-001).
        let jsonc = "{\n  // café comment — é\n  \"extends\": \"../café/base.json\", /* naïve */\n  \"include\": [\"src/**/*.ts\",],\n}\n";
        let v: serde_json::Value = serde_json::from_str(&strip_jsonc(jsonc)).unwrap();
        assert_eq!(v["extends"], "../café/base.json");
        assert_eq!(v["include"][0], "src/**/*.ts");
    }

    #[test]
    fn parses_plain_config() {
        let dir = fixture_dir("plain");
        let path = dir.join("tsconfig.json");
        fs::write(
            &path,
            r#"{
                // leading comment
                "compilerOptions": {
                    "target": "ES2020",
                    "module": "NodeNext",
                    "moduleResolution": "NodeNext",
                    "strict": true,
                    "jsx": "react-jsx",
                    "lib": ["es2020", "dom",],
                    "paths": {"@app/*": ["src/*"]},
                    "unknownFutureOption": {"x": 1},
                },
                "include": ["src/**/*"],
                "exclude": ["node_modules",],
                "files": [],
                "references": [{"path": "../other"}],
                "compileOnSave": true,
            }"#,
        )
        .unwrap();
        let cfg = parse_tsconfig(&path).unwrap();
        assert!(cfg.extends.is_empty());
        assert_eq!(cfg.compiler_options.target.as_deref(), Some("ES2020"));
        assert_eq!(cfg.compiler_options.module.as_deref(), Some("NodeNext"));
        assert_eq!(
            cfg.compiler_options.module_resolution.as_deref(),
            Some("NodeNext")
        );
        assert_eq!(cfg.compiler_options.strict, Some(true));
        assert_eq!(cfg.compiler_options.jsx.as_deref(), Some("react-jsx"));
        assert_eq!(cfg.compiler_options.lib, vec!["es2020", "dom"]);
        assert_eq!(
            cfg.compiler_options.paths.get("@app/*"),
            Some(&vec!["src/*".to_string()])
        );
        assert_eq!(cfg.include, vec!["src/**/*"]);
        assert_eq!(cfg.exclude, vec!["node_modules"]);
        assert_eq!(cfg.references.len(), 1);
        assert_eq!(cfg.references[0].path, "../other");
        assert_eq!(cfg.compile_on_save, Some(true));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn merges_extends_chain_child_wins() {
        let dir = fixture_dir("extends");
        fs::write(
            dir.join("base.json"),
            r#"{"compilerOptions": {"target": "ES2019", "strict": true,
                "lib": ["es2019"]}, "include": ["base-src"]}"#,
        )
        .unwrap();
        fs::write(
            dir.join("mid.json"),
            r#"{"extends": "./base.json",
                "compilerOptions": {"strict": false}}"#,
        )
        .unwrap();
        let path = dir.join("tsconfig.json");
        fs::write(
            &path,
            r#"{"extends": ["./mid.json", "@tsconfig/node18/tsconfig.json"],
                "compilerOptions": {"target": "ES2022"},
                "files": ["index.ts"]}"#,
        )
        .unwrap();
        let cfg = parse_tsconfig(&path).unwrap();
        // Child target wins; strict comes from mid (false) over base (true).
        assert_eq!(cfg.compiler_options.target.as_deref(), Some("ES2022"));
        assert_eq!(cfg.compiler_options.strict, Some(false));
        // lib inherited from base.
        assert_eq!(cfg.compiler_options.lib, vec!["es2019"]);
        // include inherited from base; files set by child.
        assert_eq!(cfg.include, vec!["base-src"]);
        assert_eq!(cfg.files, vec!["index.ts"]);
        // extends provenance covers the whole chain in DFS order:
        // leaf's "./mid.json", then mid's "./base.json", then the
        // leaf's unresolved package specifier.
        assert_eq!(cfg.extends.len(), 3);
        assert!(cfg.extends[0].resolved.is_some());
        assert!(cfg.extends[0].note.is_none());
        assert!(cfg.extends[1].resolved.is_some());
        assert!(cfg.extends[2].resolved.is_none());
        assert!(cfg.extends[2].note.as_deref().unwrap().contains("package"));
        // base files recorded in merge order (base before mid).
        assert_eq!(cfg.base_files.len(), 2);
        assert!(cfg.base_files[0].ends_with("base.json"));
        assert!(cfg.base_files[1].ends_with("mid.json"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn package_specifier_extends_resolves_via_node_modules() {
        // tsconfig-package-extends decision: non-relative specs walk
        // ancestor node_modules dirs (bounded, .git-stopped) probing
        // <spec>, <spec>.json, and <spec>/tsconfig.json.
        let dir = fixture_dir("pkgextends");
        let nm = dir.join("node_modules").join("@tsconfig").join("node18");
        fs::create_dir_all(&nm).unwrap();
        fs::write(
            nm.join("tsconfig.json"),
            r#"{"compilerOptions": {"target": "ES2022", "lib": ["es2022"]}}"#,
        )
        .unwrap();
        // A second package reachable only via the `<spec>/tsconfig.json`
        // fallback (bare package name, no subpath).
        let bare = dir
            .join("node_modules")
            .join("tsconfig-bases")
            .join("strict");
        fs::create_dir_all(&bare).unwrap();
        fs::write(
            bare.join("tsconfig.json"),
            r#"{"compilerOptions": {"strict": true}}"#,
        )
        .unwrap();
        let path = dir.join("tsconfig.json");
        fs::write(
            &path,
            r#"{"extends": ["@tsconfig/node18/tsconfig.json", "tsconfig-bases/strict", "@scope/missing/tsconfig.json"],
                "compilerOptions": {"target": "ESNext"}}"#,
        )
        .unwrap();
        let cfg = parse_tsconfig(&path).unwrap();
        // Both package specs resolved; the missing one records a note.
        assert_eq!(cfg.extends.len(), 3);
        assert!(cfg.extends[0].resolved.is_some());
        assert!(cfg.extends[0]
            .resolved
            .as_ref()
            .unwrap()
            .ends_with("tsconfig.json"));
        assert!(cfg.extends[1].resolved.is_some());
        assert!(cfg.extends[2].resolved.is_none());
        assert!(cfg.extends[2]
            .note
            .as_deref()
            .unwrap()
            .contains("node_modules"));
        // Merged settings: child target wins; lib/strict inherited.
        assert_eq!(cfg.compiler_options.target.as_deref(), Some("ESNext"));
        assert_eq!(cfg.compiler_options.lib, vec!["es2022"]);
        assert_eq!(cfg.compiler_options.strict, Some(true));
        // Provenance points into the node_modules configs.
        let lib_src = cfg.field_sources.get("compilerOptions.lib").unwrap();
        assert!(lib_src.ends_with("node18/tsconfig.json"), "{lib_src:?}");
        let strict_src = cfg.field_sources.get("compilerOptions.strict").unwrap();
        assert!(
            strict_src.ends_with("strict/tsconfig.json"),
            "{strict_src:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn field_sources_track_origin_files() {
        // AUDIT-BUILD-002: inherited relative paths resolve against
        // the config file they came from — field_sources records
        // which file contributed each effective field.
        let dir = fixture_dir("provenance");
        let base = dir.join("tsconfig.base.json");
        fs::write(
            &base,
            r#"{"compilerOptions": {"target": "ES2019", "outDir": "dist"},
                "include": ["src/**/*"], "exclude": ["node_modules"]}"#,
        )
        .unwrap();
        let app = dir.join("packages/app");
        fs::create_dir_all(&app).unwrap();
        let path = app.join("tsconfig.json");
        fs::write(
            &path,
            r#"{"extends": "../../tsconfig.base.json",
                "compilerOptions": {"target": "ES2022"},
                "files": ["index.ts"]}"#,
        )
        .unwrap();
        let cfg = parse_tsconfig(&path).unwrap();
        let canon = |p: &PathBuf| p.canonicalize().unwrap_or_else(|_| p.clone());
        // Base-contributed fields point at the base file.
        for key in ["include", "exclude", "compilerOptions.outDir"] {
            if let Some(src) = cfg.field_sources.get(key) {
                assert_eq!(
                    canon(src),
                    canon(&base),
                    "field {key} should originate from the base config"
                );
            }
        }
        assert!(cfg.field_sources.contains_key("include"));
        assert!(cfg.field_sources.contains_key("exclude"));
        assert!(cfg.field_sources.contains_key("compilerOptions.outDir"));
        // Child-contributed fields point at the leaf config.
        for key in ["files", "compilerOptions.target"] {
            let src = cfg
                .field_sources
                .get(key)
                .unwrap_or_else(|| panic!("missing source for {key}"));
            assert_eq!(canon(src), canon(&path), "field {key}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn package_specifier_with_backslash_dotdot_is_rejected() {
        // On Windows `\` is a path separator, so `..\x` must trip the
        // same guard as `../x` — the split covers both separators.
        let dir = fixture_dir("pkgextends-guard");
        let path = dir.join("tsconfig.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, r#"{"extends": "..\\evil/tsconfig.json"}"#).unwrap();
        let cfg = parse_tsconfig(&path).unwrap();
        assert!(cfg.extends[0].resolved.is_none());
        assert!(cfg.extends[0].note.as_deref().unwrap().contains(".."));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn circular_extends_is_skipped() {
        let dir = fixture_dir("cycle");
        fs::write(
            dir.join("a.json"),
            r#"{"extends": "./b.json", "compilerOptions": {"target": "ES2020"}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("b.json"),
            r#"{"extends": "./a.json", "compilerOptions": {"strict": true}}"#,
        )
        .unwrap();
        let path = dir.join("tsconfig.json");
        fs::write(&path, r#"{"extends": "./a.json"}"#).unwrap();
        let cfg = parse_tsconfig(&path).unwrap();
        // a's settings merge; b's extends back to a is skipped circular.
        assert_eq!(cfg.compiler_options.target.as_deref(), Some("ES2020"));
        assert_eq!(cfg.compiler_options.strict, Some(true));
        assert!(cfg
            .extends
            .iter()
            .any(|e| e.note.as_deref() == Some("circular extends")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_and_malformed_configs() {
        let dir = fixture_dir("bad");
        let missing = dir.join("nope.json");
        assert!(parse_tsconfig(&missing).is_err());
        let bad = dir.join("tsconfig.json");
        fs::write(&bad, "{ not json").unwrap();
        assert!(parse_tsconfig(&bad).is_err());
        // Top-level array is not a config.
        fs::write(&bad, "[1,2]").unwrap();
        assert!(parse_tsconfig(&bad).is_err());
        // Wrong-typed compilerOptions field errors.
        fs::write(&bad, r#"{"compilerOptions": {"strict": "yes"}}"#).unwrap();
        assert!(parse_tsconfig(&bad).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_tsconfig_prefers_tsconfig_then_jsconfig() {
        let dir = fixture_dir("find");
        assert!(find_tsconfig(&dir).is_none());
        fs::write(dir.join("jsconfig.json"), "{}").unwrap();
        assert_eq!(
            find_tsconfig(&dir).unwrap().file_name().unwrap(),
            "jsconfig.json"
        );
        fs::write(dir.join("tsconfig.json"), "{}").unwrap();
        assert_eq!(
            find_tsconfig(&dir).unwrap().file_name().unwrap(),
            "tsconfig.json"
        );
        let file = dir.join("custom.json");
        assert_eq!(find_tsconfig(&file), None); // nonexistent file
        fs::write(&file, "{}").unwrap();
        assert_eq!(find_tsconfig(&file).unwrap(), file);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extends_chain_depth_is_bounded() {
        // A chain of distinct base configs deeper than
        // MAX_EXTENDS_DEPTH must not recurse until the stack
        // overflows; the over-deep link is recorded with a note and
        // skipped (roadmap 4.4 input hardening).
        let dir = fixture_dir("extends-depth");
        let n = MAX_EXTENDS_DEPTH + 5;
        for i in 0..n {
            let text = if i + 1 < n {
                format!(r#"{{"extends": "./c{}.json"}}"#, i + 1)
            } else {
                "{}".to_string()
            };
            fs::write(dir.join(format!("c{i}.json")), text).unwrap();
        }
        let cfg = parse_tsconfig(&dir.join("c0.json")).unwrap();
        assert!(
            cfg.extends
                .iter()
                .any(|e| e.note.as_deref() == Some("extends depth limit exceeded")),
            "expected a depth-limit note in {:?}",
            cfg.extends
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
