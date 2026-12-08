//! Language and toolchain version detection (roadmap item 2.7).
//!
//! Scans a repository for files that *declare* a language or toolchain
//! version — manifests, toolchain files, and build-system minimums — and
//! returns them as [`LanguageVersion`] records with provenance (the file
//! and the declaration kind). This is detection only: nothing here
//! evaluates whether a given source construct is legal under the declared
//! version. That belongs to capability facts under the variant model
//! (audit finding F3, `docs/audits/2026-12-06-scaling-architecture-review.md`).
//!
//! # Recognized declarations
//!
//! | File | Declaration |
//! |------|-------------|
//! | `Cargo.toml` | `[package] edition`, `rust-version`; `[workspace.package]` same |
//! | `rust-toolchain.toml` / `rust-toolchain` | `channel` |
//! | `go.mod` | `go` directive, `toolchain` directive |
//! | `pyproject.toml` | `[project] requires-python`, `[tool.poetry.dependencies] python` |
//! | `.python-version` | whole-file version string |
//! | `CMakeLists.txt` | `cmake_minimum_required(VERSION x)` (via `core::build::cmake`) |
//! | `.nvmrc` / `.node-version` | Node.js version |
//!
//! Nested manifests are discovered by walking the tree (skipping
//! `target/`, `.git/`, `node_modules/`, `.venv/`/`venv/`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Where a version declaration came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionKind {
    /// Language-level requirement (e.g. `edition`, `requires-python`).
    Language,
    /// Toolchain pin (e.g. `rust-toolchain.toml` channel, `.nvmrc`).
    Toolchain,
}

impl VersionKind {
    pub fn name(self) -> &'static str {
        match self {
            VersionKind::Language => "language",
            VersionKind::Toolchain => "toolchain",
        }
    }
}

/// A single detected version declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageVersion {
    /// Language or tool name: `rust`, `python`, `go`, `cmake`, `node`.
    pub name: String,
    /// Declared version requirement as written (e.g. `"2021"`, `">=3.9"`).
    pub version: String,
    /// What the version constrains.
    pub kind: VersionKind,
    /// File the declaration was found in.
    pub source: PathBuf,
}

/// Directories never descended into during the version scan.
const SKIP_DIRS: &[&str] = &["target", ".git", "node_modules", ".venv", "venv", ".idea"];

/// Scan `root` for version declarations. Returns records sorted by
/// (name, source) for deterministic output.
pub fn detect_versions(root: &Path) -> io::Result<Vec<LanguageVersion>> {
    let mut out = Vec::new();
    walk(root, &mut out)?;
    out.sort_by(|a, b| a.name.cmp(&b.name).then(a.source.cmp(&b.source)));
    Ok(out)
}

fn walk(dir: &Path, out: &mut Vec<LanguageVersion>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy();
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

fn detect_file(path: &Path, out: &mut Vec<LanguageVersion>) {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    match file_name.as_str() {
        "Cargo.toml" => detect_cargo(path, out),
        "rust-toolchain.toml" | "rust-toolchain" => detect_rust_toolchain(path, out),
        "go.mod" => detect_go_mod(path, out),
        "pyproject.toml" => detect_pyproject(path, out),
        ".python-version" => {
            detect_simple_version_file(path, "python", VersionKind::Toolchain, out)
        }
        "CMakeLists.txt" => detect_cmake(path, out),
        ".nvmrc" | ".node-version" => {
            detect_simple_version_file(path, "node", VersionKind::Toolchain, out)
        }
        _ => {}
    }
}

fn push(
    out: &mut Vec<LanguageVersion>,
    name: &str,
    version: String,
    kind: VersionKind,
    source: &Path,
) {
    let version = version.trim().to_string();
    if !version.is_empty() {
        out.push(LanguageVersion {
            name: name.to_string(),
            version,
            kind,
            source: source.to_path_buf(),
        });
    }
}

fn detect_cargo(path: &Path, out: &mut Vec<LanguageVersion>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let Ok(value) = toml::from_str::<toml::Value>(&text) else {
        return;
    };
    let mut emit = |table: Option<&toml::Value>| {
        let Some(t) = table else { return };
        if let Some(e) = t.get("edition").and_then(|v| v.as_str()) {
            push(out, "rust", e.to_string(), VersionKind::Language, path);
        }
        if let Some(v) = t.get("rust-version").and_then(|v| v.as_str()) {
            push(out, "rust", v.to_string(), VersionKind::Language, path);
        }
    };
    emit(value.get("package"));
    emit(value.get("workspace").and_then(|w| w.get("package")));
}

fn detect_rust_toolchain(path: &Path, out: &mut Vec<LanguageVersion>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    // rust-toolchain.toml: channel = "..."; legacy rust-toolchain: bare string.
    if path.extension().is_some_and(|e| e == "toml") {
        if let Ok(v) = toml::from_str::<toml::Value>(&text) {
            if let Some(ch) = v
                .get("toolchain")
                .and_then(|t| t.get("channel"))
                .and_then(|c| c.as_str())
            {
                push(out, "rust", ch.to_string(), VersionKind::Toolchain, path);
            }
        }
    } else if let Some(first) = text.lines().map(str::trim).find(|l| !l.is_empty()) {
        push(out, "rust", first.to_string(), VersionKind::Toolchain, path);
    }
}

fn detect_go_mod(path: &Path, out: &mut Vec<LanguageVersion>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("go ") {
            push(out, "go", rest.to_string(), VersionKind::Language, path);
        } else if let Some(rest) = line.strip_prefix("toolchain ") {
            push(out, "go", rest.to_string(), VersionKind::Toolchain, path);
        }
    }
}

fn detect_pyproject(path: &Path, out: &mut Vec<LanguageVersion>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let Ok(value) = toml::from_str::<toml::Value>(&text) else {
        return;
    };
    if let Some(rp) = value
        .get("project")
        .and_then(|p| p.get("requires-python"))
        .and_then(|v| v.as_str())
    {
        push(out, "python", rp.to_string(), VersionKind::Language, path);
    }
    // Poetry-style: [tool.poetry.dependencies] python = "^3.9"
    if let Some(py) = value
        .get("tool")
        .and_then(|t| t.get("poetry"))
        .and_then(|p| p.get("dependencies"))
        .and_then(|d| d.get("python"))
        .and_then(|v| v.as_str())
    {
        push(out, "python", py.to_string(), VersionKind::Language, path);
    }
}

fn detect_simple_version_file(
    path: &Path,
    name: &str,
    kind: VersionKind,
    out: &mut Vec<LanguageVersion>,
) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    if let Some(v) = text.lines().map(str::trim).find(|l| !l.is_empty()) {
        push(out, name, v.to_string(), kind, path);
    }
}

fn detect_cmake(path: &Path, out: &mut Vec<LanguageVersion>) {
    if let Ok(model) = crate::build::cmake::parse_cmake(path) {
        if let Some(v) = model.min_version {
            push(out, "cmake", v, VersionKind::Language, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("strata-versions-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fixture() -> PathBuf {
        let root = fixture_dir("full");
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"x\"\nversion = \"0.1.0\"\nedition = \"2021\"\nrust-version = \"1.75\"\n",
        )
        .unwrap();
        fs::write(
            root.join("rust-toolchain.toml"),
            "[toolchain]\nchannel = \"1.80.0\"\n",
        )
        .unwrap();
        fs::write(
            root.join("go.mod"),
            "module example.com/x\n\ngo 1.21\n\ntoolchain go1.21.3\n",
        )
        .unwrap();
        fs::write(
            root.join("pyproject.toml"),
            "[project]\nname = \"x\"\nrequires-python = \">=3.9\"\n",
        )
        .unwrap();
        fs::write(root.join(".python-version"), "3.11.4\n").unwrap();
        fs::write(
            root.join("CMakeLists.txt"),
            "cmake_minimum_required(VERSION 3.20)\nproject(x)\n",
        )
        .unwrap();
        fs::write(root.join(".nvmrc"), "20\n").unwrap();
        root
    }

    #[test]
    fn detects_all_supported_declarations() {
        let root = fixture();
        let versions = detect_versions(&root).unwrap();
        let find = |name: &str, kind: VersionKind| {
            versions
                .iter()
                .find(|v| v.name == name && v.kind == kind)
                .map(|v| v.version.clone())
        };
        assert_eq!(find("rust", VersionKind::Language).as_deref(), Some("2021"));
        assert!(versions
            .iter()
            .any(|v| v.name == "rust" && v.version == "1.75"));
        assert_eq!(
            find("rust", VersionKind::Toolchain).as_deref(),
            Some("1.80.0")
        );
        assert_eq!(find("go", VersionKind::Language).as_deref(), Some("1.21"));
        assert_eq!(
            find("go", VersionKind::Toolchain).as_deref(),
            Some("go1.21.3")
        );
        assert_eq!(
            find("python", VersionKind::Language).as_deref(),
            Some(">=3.9")
        );
        assert_eq!(
            find("python", VersionKind::Toolchain).as_deref(),
            Some("3.11.4")
        );
        assert_eq!(
            find("cmake", VersionKind::Language).as_deref(),
            Some("3.20")
        );
        assert_eq!(find("node", VersionKind::Toolchain).as_deref(), Some("20"));
    }

    #[test]
    fn skips_ignored_directories_and_nested_manifests_found() {
        let root = fixture_dir("nested");
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"x\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("target").join("pkg")).unwrap();
        fs::write(
            root.join("target").join("pkg").join("Cargo.toml"),
            "[package]\nedition = \"2015\"\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("crates").join("sub")).unwrap();
        fs::write(
            root.join("crates").join("sub").join("Cargo.toml"),
            "[package]\nedition = \"2018\"\n",
        )
        .unwrap();
        let versions = detect_versions(&root).unwrap();
        // target/ manifest ignored; nested crates/sub found.
        assert!(versions.iter().any(|v| v.version == "2018"));
        assert!(!versions.iter().any(|v| v.version == "2015"));
    }

    #[test]
    fn malformed_files_are_skipped() {
        let root = fixture_dir("malformed");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("Cargo.toml"), "not [valid toml").unwrap();
        fs::write(root.join("pyproject.toml"), "{{{").unwrap();
        assert!(detect_versions(&root).unwrap().is_empty());
    }

    #[test]
    fn empty_dir_yields_empty() {
        let root = fixture_dir("empty");
        fs::create_dir_all(&root).unwrap();
        assert!(detect_versions(&root).unwrap().is_empty());
    }
}
