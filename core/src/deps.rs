//! Dependency/lockfile version detection (roadmap item 2B/B3).
//!
//! Scans a repository for package-manager lockfiles and requirement
//! files and returns the package versions they record as
//! [`DependencyVersion`] records with provenance (the file they came
//! from). This is detection only: it records *versions and
//! provenance*, not a resolved dependency graph — no link following,
//! no version-conflict analysis, no workspace-link semantics.
//!
//! # Recognized files
//!
//! | File | Ecosystem | Records |
//! |------|-----------|---------|
//! | `Cargo.lock` | cargo | `[[package]]` name + version |
//! | `poetry.lock` | python | `[[package]]` name + version |
//! | `uv.lock` | python | `[[package]]` name + version |
//! | `package-lock.json` | npm | `packages` `node_modules/*` entries + legacy `dependencies` tree |
//! | `yarn.lock` | npm | classic `name@spec:` blocks' `version` fields |
//! | `pnpm-lock.yaml` | npm | `packages:`/`snapshots:` section `name@version` keys (minimal YAML scan — no YAML parser) |
//! | `bun.lock` | npm | `packages` object's `name@version` strings (JSONC-tolerant parse) |
//! | `Pipfile.lock` | python | `default`/`develop` entries |
//! | `requirements*.txt`, `requirements/*.txt` | python | `name<spec>` lines (declared specs, not resolved pins) |
//! | `go.sum` | go | `<module> <version>` lines (non-`/go.mod` entries, deduplicated) |
//!
//! Deliberately unsupported in this slice: `bun.lockb` (binary
//! format). `pnpm-lock.yaml` is parsed with a minimal
//! indentation-aware scanner rather than a YAML parser, so exotic
//! YAML (anchors, multiline strings, flow mappings) is not modeled —
//! only the `packages:`/`snapshots:` key structure is read.
//! `requirements.txt` records carry *declared* version specs
//! (`==`, `>=`, ...) rather than resolved versions — callers should
//! treat lockfile records as pins and requirements records as
//! constraints.
//!
//! Nested files are discovered by walking the tree (skipping
//! `target/`, `.git/`, `node_modules/`, `.venv/`/`venv/`).

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A single detected dependency version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyVersion {
    /// Package or module name.
    pub name: String,
    /// Version or version spec as written in the file.
    pub version: String,
    /// Ecosystem the package belongs to: `cargo`, `npm`, `python`,
    /// or `go`.
    pub ecosystem: &'static str,
    /// File the record was found in.
    pub source: PathBuf,
}

/// Directories never descended into during the scan.
const SKIP_DIRS: &[&str] = &["target", ".git", "node_modules", ".venv", "venv", ".idea"];

/// Scan `root` for dependency version records. Returns records sorted
/// by (ecosystem, name, version, source) for deterministic output.
pub fn detect_dependencies(root: &Path) -> io::Result<Vec<DependencyVersion>> {
    let mut out = Vec::new();
    walk(root, &mut out)?;
    out.sort_by(|a, b| {
        a.ecosystem
            .cmp(b.ecosystem)
            .then(a.name.cmp(&b.name))
            .then(a.version.cmp(&b.version))
            .then(a.source.cmp(&b.source))
    });
    out.dedup_by(|a, b| {
        a.ecosystem == b.ecosystem
            && a.name == b.name
            && a.version == b.version
            && a.source == b.source
    });
    Ok(out)
}

fn walk(dir: &Path, out: &mut Vec<DependencyVersion>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if !SKIP_DIRS.contains(&name.as_ref()) {
                walk(&path, out)?;
            }
            continue;
        }
        detect_file(&path, out);
    }
    Ok(())
}

fn detect_file(path: &Path, out: &mut Vec<DependencyVersion>) {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    match file_name.as_str() {
        "Cargo.lock" => detect_toml_lock(path, "cargo", out),
        "poetry.lock" | "uv.lock" => detect_toml_lock(path, "python", out),
        "package-lock.json" => detect_package_lock(path, out),
        "Pipfile.lock" => detect_pipfile_lock(path, out),
        "yarn.lock" => detect_yarn_lock(path, out),
        "pnpm-lock.yaml" => detect_pnpm_lock(path, out),
        "bun.lock" => detect_bun_lock(path, out),
        "go.sum" => detect_go_sum(path, out),
        _ => {
            if is_requirements_file(path, &file_name) {
                detect_requirements(path, out);
            }
        }
    }
}

fn is_requirements_file(path: &Path, file_name: &str) -> bool {
    if file_name == "requirements.txt"
        || (file_name.starts_with("requirements-") && file_name.ends_with(".txt"))
    {
        return true;
    }
    path.parent()
        .and_then(|p| p.file_name())
        .is_some_and(|d| d == "requirements")
        && file_name.ends_with(".txt")
}

fn push(
    out: &mut Vec<DependencyVersion>,
    ecosystem: &'static str,
    name: &str,
    version: &str,
    source: &Path,
) {
    let name = name.trim();
    let version = version.trim();
    if !name.is_empty() && !version.is_empty() {
        out.push(DependencyVersion {
            name: name.to_string(),
            version: version.to_string(),
            ecosystem,
            source: source.to_path_buf(),
        });
    }
}

/// Cargo.lock / poetry.lock / uv.lock all use a `[[package]]` array
/// of `{name, version}` tables.
fn detect_toml_lock(path: &Path, ecosystem: &'static str, out: &mut Vec<DependencyVersion>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let Ok(value) = toml::from_str::<toml::Value>(&text) else {
        return;
    };
    let Some(packages) = value.get("package").and_then(|p| p.as_array()) else {
        return;
    };
    for package in packages {
        let name = package.get("name").and_then(|v| v.as_str());
        let version = package.get("version").and_then(|v| v.as_str());
        if let (Some(n), Some(v)) = (name, version) {
            push(out, ecosystem, n, v, path);
        }
    }
}

/// npm package-lock.json: the `packages` object keys source files to
/// `{version, ...}`; entries under `node_modules/` are dependencies
/// (the package name follows the last `node_modules/` segment, which
/// also handles scoped names and nested installs). The legacy
/// top-level `dependencies` object is walked recursively.
fn detect_package_lock(path: &Path, out: &mut Vec<DependencyVersion>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    if let Some(packages) = value.get("packages").and_then(|p| p.as_object()) {
        for (key, entry) in packages {
            let Some(pos) = key.rfind("node_modules/") else {
                continue;
            };
            let name = &key[pos + "node_modules/".len()..];
            if name.is_empty() {
                continue;
            }
            if let Some(version) = entry.get("version").and_then(|v| v.as_str()) {
                push(out, "npm", name, version, path);
            }
        }
    }
    if let Some(deps) = value.get("dependencies").and_then(|d| d.as_object()) {
        collect_legacy_npm_deps(deps, path, out);
    }
}

fn collect_legacy_npm_deps(
    deps: &serde_json::Map<String, serde_json::Value>,
    path: &Path,
    out: &mut Vec<DependencyVersion>,
) {
    for (name, entry) in deps {
        if let Some(version) = entry.get("version").and_then(|v| v.as_str()) {
            push(out, "npm", name, version, path);
        }
        if let Some(nested) = entry.get("dependencies").and_then(|d| d.as_object()) {
            collect_legacy_npm_deps(nested, path, out);
        }
    }
}

/// Pipfile.lock: `{default: {name: {version}}, develop: {...}}`.
fn detect_pipfile_lock(path: &Path, out: &mut Vec<DependencyVersion>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    for section in ["default", "develop"] {
        if let Some(deps) = value.get(section).and_then(|d| d.as_object()) {
            for (name, entry) in deps {
                if let Some(version) = entry.get("version").and_then(|v| v.as_str()) {
                    push(out, "python", name, version, path);
                }
            }
        }
    }
}

/// yarn.lock (classic v1): header lines ending in `:` introduce a
/// block whose indented `version "x"` field is the resolved version.
/// Headers may list several comma-separated specs
/// (`"a@^1", "a@~1":`); each contributes one record. Nested
/// `dependencies:` blocks are handled via an indent stack so nested
/// spec headers resolve against their own `version` fields.
fn detect_yarn_lock(path: &Path, out: &mut Vec<DependencyVersion>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    // (indent, specs) ancestor stack; specs are consumed on resolve.
    let mut headers: Vec<(usize, Vec<String>)> = Vec::new();
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        if let Some(header) = trimmed.strip_suffix(':') {
            while headers.last().is_some_and(|(i, _)| *i >= indent) {
                headers.pop();
            }
            // Only `name@range` specs are dependencies; container
            // keys like `dependencies:` yield no specs.
            let specs = header
                .split(',')
                .map(|s| s.trim().trim_matches('"').to_string())
                .filter(|s| s.contains('@'))
                .collect();
            headers.push((indent, specs));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("version ") {
            let version = rest.trim().trim_matches('"');
            // The version belongs to the nearest enclosing header.
            if let Some(pos) = headers.iter().rposition(|(i, _)| *i < indent) {
                for spec in std::mem::take(&mut headers[pos].1) {
                    // Spec forms: `name@range`, `@scope/name@range`.
                    // The name is everything before the last `@`.
                    let name = match spec.rfind('@') {
                        Some(i) if i > 0 => &spec[..i],
                        _ => spec.as_str(),
                    };
                    push(out, "npm", name, version, path);
                }
            }
        }
    }
}

/// Split a `name@version` package key into `(name, version)`, handling
/// the key forms used by pnpm/bun lockfiles: surrounding quotes, a
/// leading `/` (pnpm lockfile v6), `(peer...)`/`(patch...)` suffixes,
/// and `npm:` alias indirections (`alias@npm:real@1.0.0` resolves to
/// the real package — the name actually installed). Returns `None`
/// when the key carries no `@version` part.
fn split_name_version(key: &str) -> Option<(&str, &str)> {
    let key = key.trim().trim_matches(|c| c == '"' || c == '\'');
    // Peer/patch suffixes: `name@1.0.0(peer@2.0.0)`, `name@1.0.0(patch_hash=...)`.
    let key = key.split('(').next().unwrap_or(key).trim();
    // pnpm lockfile v6 prefixes package keys with `/`.
    let key = key.strip_prefix('/').unwrap_or(key);
    // `alias@npm:real-name@version` — record the real package.
    let key = match key.split_once("npm:") {
        Some((_, real)) => real.trim(),
        None => key,
    };
    // The version starts at the last `@`; a leading `@` is a scope
    // marker, not a separator.
    let at = key.rfind('@')?;
    if at == 0 {
        return None;
    }
    let (name, version) = (&key[..at], &key[at + 1..]);
    if name.is_empty() || version.is_empty() {
        return None;
    }
    Some((name, version))
}

/// pnpm-lock.yaml: no YAML parser is available, so this scans for the
/// top-level `packages:`/`snapshots:` sections and reads their direct
/// child keys (`name@version`, optionally `/`-prefixed in lockfile v6,
/// quoted, or suffixed with `(peer...)`). Indentation-aware: only
/// `key:` lines at the section's first child indent are considered;
/// deeper keys (`resolution:`, `dependencies:`) are ignored. Peer
/// variants collapse to one record per resolved version via the final
/// dedup in [`detect_dependencies`].
fn detect_pnpm_lock(path: &Path, out: &mut Vec<DependencyVersion>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    // Name of the top-level section currently open.
    let mut section: Option<String> = None;
    // Indent of the package keys directly under `packages:`/`snapshots:`.
    let mut key_indent: Option<usize> = None;
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        if indent == 0 {
            // Top-level `name:` headers open a section; lines with
            // inline values (`lockfileVersion: '9.0'`) open none.
            section = trimmed.strip_suffix(':').map(|s| s.trim().to_string());
            key_indent = None;
            continue;
        }
        let Some(sec) = section.as_deref() else {
            continue;
        };
        if sec != "packages" && sec != "snapshots" {
            continue;
        }
        if !trimmed.ends_with(':') {
            continue;
        }
        let key_indent = match key_indent {
            Some(ki) => ki,
            None => {
                key_indent = Some(indent);
                indent
            }
        };
        if indent != key_indent {
            continue;
        }
        let key = &trimmed[..trimmed.len() - 1];
        if let Some((name, version)) = split_name_version(key) {
            push(out, "npm", name, version, path);
        }
    }
}

/// Parse JSONC text — `//` and `/* */` comments plus trailing commas
/// are legal in `bun.lock`. Both are stripped outside string literals
/// before a normal `serde_json` parse.
fn parse_jsonc(text: &str) -> Option<serde_json::Value> {
    let mut stripped = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            stripped.push(c);
            match c {
                '\\' => {
                    if let Some(next) = chars.next() {
                        stripped.push(next);
                    }
                }
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                stripped.push(c);
            }
            '/' if chars.peek() == Some(&'/') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        stripped.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut prev = '\0';
                for c in chars.by_ref() {
                    if prev == '*' && c == '/' {
                        break;
                    }
                    prev = c;
                }
            }
            _ => stripped.push(c),
        }
    }
    // Drop commas directly followed by `}` or `]` (outside strings).
    let mut cleaned = String::with_capacity(stripped.len());
    let mut in_string = false;
    let mut chars = stripped.chars().peekable();
    while let Some(c) = chars.next() {
        if in_string {
            cleaned.push(c);
            match c {
                '\\' => {
                    if let Some(next) = chars.next() {
                        cleaned.push(next);
                    }
                }
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                cleaned.push(c);
            }
            ',' => {
                let mut lookahead = chars.clone();
                let mut trailing = false;
                while let Some(&n) = lookahead.peek() {
                    if n.is_whitespace() {
                        lookahead.next();
                    } else {
                        trailing = n == '}' || n == ']';
                        break;
                    }
                }
                if !trailing {
                    cleaned.push(',');
                }
            }
            _ => cleaned.push(c),
        }
    }
    serde_json::from_str(&cleaned).ok()
}

/// bun.lock (JSONC): the top-level `packages` object maps each package
/// name to an array of `name@version` spec strings (a bare string is
/// tolerated). `bun.lockb` is binary and never reaches this function —
/// only the `bun.lock` filename is matched.
fn detect_bun_lock(path: &Path, out: &mut Vec<DependencyVersion>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let Some(value) = parse_jsonc(&text) else {
        return;
    };
    let Some(packages) = value.get("packages").and_then(|p| p.as_object()) else {
        return;
    };
    for entries in packages.values() {
        let specs: Vec<&str> = match entries {
            serde_json::Value::Array(items) => items.iter().filter_map(|v| v.as_str()).collect(),
            serde_json::Value::String(s) => vec![s.as_str()],
            _ => Vec::new(),
        };
        for spec in specs {
            if let Some((name, version)) = split_name_version(spec) {
                push(out, "npm", name, version, path);
            }
        }
    }
}

/// go.sum: `<module> <version>[/go.mod] <hash>` lines. `/go.mod`
/// pseudo-versions are skipped (the full version line carries the
/// same module@version identity).
fn detect_go_sum(path: &Path, out: &mut Vec<DependencyVersion>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let mut seen = BTreeSet::new();
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let (Some(module), Some(version)) = (fields.next(), fields.next()) else {
            continue;
        };
        if version.ends_with("/go.mod") || !seen.insert((module.to_string(), version.to_string())) {
            continue;
        }
        push(out, "go", module, version, path);
    }
}

/// requirements.txt-style files: `name[extras] spec` lines. Records
/// the declared spec verbatim (`==1.2`, `>=3.9,<3.12`, ...); a bare
/// name with no spec records `*`. Options (`-r`, `-e`, `--index-url`,
/// ...) and comments are skipped.
fn detect_requirements(path: &Path, out: &mut Vec<DependencyVersion>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    for raw in text.lines() {
        // Strip inline comments (`pkg==1.0  # comment`).
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() || line.starts_with('-') {
            continue;
        }
        // The name ends at whitespace, `[`, or a spec operator.
        let name_end = line
            .find(|c: char| c.is_whitespace() || c == '[' || "=!<>~".contains(c))
            .unwrap_or(line.len());
        let name = &line[..name_end];
        if name.is_empty() || !name.chars().next().is_some_and(|c| c.is_alphabetic()) {
            continue;
        }
        let mut rest = line[name_end..].trim();
        // Strip a leading `[extras]` group (`pkg[extra]>=1.0`).
        if let Some(stripped) = rest.strip_prefix('[') {
            if let Some(end) = stripped.find(']') {
                rest = stripped[end + 1..].trim_start();
            }
        }
        push(
            out,
            "python",
            name,
            if rest.is_empty() { "*" } else { rest },
            path,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("strata-deps-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_all_supported_files() {
        let root = fixture_dir("all");
        fs::write(
            root.join("Cargo.lock"),
            "# lock\nversion = 3\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\n\n[[package]]\nname = \"strata\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(
            root.join("package-lock.json"),
            r#"{"name":"x","version":"1.0.0","lockfileVersion":3,"packages":{"":{"name":"x","version":"1.0.0"},"node_modules/lodash":{"version":"4.17.21"},"packages/app/node_modules/@scope/dep":{"version":"2.0.0"}},"dependencies":{"legacy":{"version":"1.2.3","dependencies":{"nested":{"version":"0.1.0"}}}}}"#,
        )
        .unwrap();
        fs::write(
            root.join("yarn.lock"),
            "# yarn lockfile v1\n\nlodash@^4.17.21:\n  version \"4.17.21\"\n  resolved \"https://x\"\n\n\"@scope/pkg@~1.0.0\", \"@scope/pkg@^1.0.3\":\n  version \"1.0.9\"\n",
        )
        .unwrap();
        fs::write(
            root.join("requirements.txt"),
            "# deps\nrequests==2.31.0\nflask>=3.0,<4  # web\nnumpy\n-r other.txt\n-e git+https://x#egg=editable\n",
        )
        .unwrap();
        fs::write(
            root.join("Pipfile.lock"),
            r#"{"default":{"requests":{"version":"==2.31.0"}},"develop":{"pytest":{"version":"==8.0.0"}}}"#,
        )
        .unwrap();
        fs::write(
            root.join("pnpm-lock.yaml"),
            "lockfileVersion: '9.0'\n\nsettings:\n  autoInstallPeers: true\n\nimporters:\n  .:\n    dependencies:\n      lodash:\n        specifier: ^4.17.21\n        version: 4.17.21\n\npackages:\n  lodash@4.17.21:\n    resolution: {integrity: sha512-aaa}\n  '@scope/pkg@1.0.9':\n    resolution: {integrity: sha512-bbb}\n  /legacy@2.0.0:\n    resolution: {integrity: sha512-ccc}\n  alias@npm:real-name@3.1.4:\n    resolution: {integrity: sha512-ddd}\n\nsnapshots:\n  lodash@4.17.21:\n    dependencies:\n      dep: 1.0.0\n  '@scope/pkg@1.0.9(peer@2.0.0)':\n    dependencies: {}\n",
        )
        .unwrap();
        fs::write(
            root.join("bun.lock"),
            "{\n  // bun lockfile\n  \"lockfileVersion\": 1,\n  \"workspaces\": {\"\": {\"name\": \"x\"}},\n  \"packages\": {\n    \"left-pad\": [\"left-pad@1.3.0\"],\n    \"@scope/tool\": [\"@scope/tool@0.2.1\",],\n  },\n}\n",
        )
        .unwrap();
        fs::write(
            root.join("go.sum"),
            "github.com/x/mod v1.2.3 h1:abc=\ngithub.com/x/mod v1.2.3/go.mod h1:def=\ngithub.com/x/other v0.1.0 h1:ghi=\n",
        )
        .unwrap();
        fs::write(
            root.join("poetry.lock"),
            "[[package]]\nname = \"click\"\nversion = \"8.1.0\"\n",
        )
        .unwrap();
        fs::write(
            root.join("uv.lock"),
            "version = 1\n\n[[package]]\nname = \"anyio\"\nversion = \"4.0.0\"\n",
        )
        .unwrap();

        let deps = detect_dependencies(&root).unwrap();
        let has = |eco: &str, name: &str, version: &str| {
            deps.iter()
                .any(|d| d.ecosystem == eco && d.name == name && d.version == version)
        };
        assert!(has("cargo", "serde", "1.0.0"));
        assert!(has("cargo", "strata", "0.1.0"));
        assert!(has("npm", "lodash", "4.17.21"));
        // Scoped nested package name keeps the scope.
        assert!(has("npm", "@scope/dep", "2.0.0"));
        // Legacy dependencies tree, including nested.
        assert!(has("npm", "legacy", "1.2.3"));
        assert!(has("npm", "nested", "0.1.0"));
        // yarn.lock: both comma-separated specs resolve to one version.
        assert!(
            deps.iter()
                .filter(|d| d.ecosystem == "npm" && d.name == "@scope/pkg" && d.version == "1.0.9")
                .count()
                >= 1
        );
        // requirements.txt: pinned, ranged, bare-name, and skipped lines.
        assert!(has("python", "requests", "==2.31.0"));
        assert!(has("python", "flask", ">=3.0,<4"));
        assert!(has("python", "numpy", "*"));
        assert!(!deps
            .iter()
            .any(|d| d.name == "other.txt" || d.name == "editable"));
        assert!(
            has("python", "requests", "==2.31.0")
                && deps.iter().any(|d| d.source.ends_with("Pipfile.lock"))
        );
        assert!(has("python", "pytest", "==8.0.0"));
        // go.sum: /go.mod pseudo-lines skipped, module versions kept.
        assert!(has("go", "github.com/x/mod", "v1.2.3"));
        assert!(has("go", "github.com/x/other", "v0.1.0"));
        assert!(!deps.iter().any(|d| d.version.contains("/go.mod")));
        assert!(has("python", "click", "8.1.0"));
        assert!(has("python", "anyio", "4.0.0"));
        // pnpm-lock.yaml: packages + snapshots keys, quotes, `/`
        // prefix, peer suffixes collapsed, npm: alias resolved.
        assert!(has("npm", "lodash", "4.17.21"));
        assert!(has("npm", "@scope/pkg", "1.0.9"));
        assert!(has("npm", "legacy", "2.0.0"));
        assert!(has("npm", "real-name", "3.1.4"));
        // The peer-suffixed snapshot must not add a bogus package.
        assert!(!deps.iter().any(|d| d.name.contains('(')));
        // bun.lock (JSONC): comments and trailing commas tolerated.
        assert!(has("npm", "left-pad", "1.3.0"));
        assert!(has("npm", "@scope/tool", "0.2.1"));
        // Sorted by (ecosystem, name, version, source).
        let mut sorted = deps.clone();
        sorted.sort_by(|a, b| {
            a.ecosystem
                .cmp(b.ecosystem)
                .then(a.name.cmp(&b.name))
                .then(a.version.cmp(&b.version))
                .then(a.source.cmp(&b.source))
        });
        assert_eq!(deps, sorted);
    }

    #[test]
    fn skips_ignored_directories_and_malformed_files() {
        let root = fixture_dir("nested");
        fs::create_dir_all(root.join("node_modules").join("dep")).unwrap();
        fs::write(
            root.join("node_modules")
                .join("dep")
                .join("package-lock.json"),
            r#"{"packages":{"node_modules/ignored":{"version":"9.9.9"}}}"#,
        )
        .unwrap();
        fs::write(root.join("Cargo.lock"), "not [valid toml").unwrap();
        fs::write(root.join("package-lock.json"), "{oops").unwrap();
        fs::write(root.join("requirements.txt"), "# only comments\n\n").unwrap();
        assert!(detect_dependencies(&root).unwrap().is_empty());
    }

    #[test]
    fn ignores_bun_lockb_and_malformed_pnpm() {
        let root = fixture_dir("bunp");
        // Binary bun lockfile is never parsed.
        fs::write(root.join("bun.lockb"), b"\x00\x01binary").unwrap();
        fs::write(
            root.join("pnpm-lock.yaml"),
            "lockfileVersion: '9.0'\nnot yaml: [unclosed\n",
        )
        .unwrap();
        assert!(detect_dependencies(&root).unwrap().is_empty());
    }

    #[test]
    fn empty_dir_yields_empty() {
        let root = fixture_dir("empty");
        fs::create_dir_all(&root).unwrap();
        assert!(detect_dependencies(&root).unwrap().is_empty());
    }
}
