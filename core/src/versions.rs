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
//! | `CMakeLists.txt` | `cmake_minimum_required(VERSION x)` (via `core::build::cmake`); `CMAKE_C_STANDARD`/`CMAKE_CXX_STANDARD` |
//! | `.nvmrc` / `.node-version` | Node.js version |
//! | `package.json` | `engines.*` ranges; `typescript` dependency spec |
//! | `pom.xml` | `maven.compiler.release`/`source`/`target`, `java.version` properties |
//! | `build.gradle(.kts)` | `java { toolchain.languageVersion }`, `sourceCompatibility`/`targetCompatibility` |
//! | `compile_commands.json` | `-std=` language-standard flags |
//! | `tsconfig.json` / `jsconfig.json` | effective `compilerOptions.target` (extends-merged; `lib` es* fallback) |
//!
//! C and C++ standard declarations are normalized to the standard's
//! publication year (`c11`/`gnu11`/`CMAKE_C_STANDARD 11` → `"2011"`;
//! `c++17`/`gnu++17` → `"2017"`) so [`crate::capabilities`]
//! comparisons order correctly — bare edition numbers are not
//! comparable across languages (`c99` would sort above `c11`).
//! Dialect (`gnu`/`iso`) differences are not distinguished.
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
    /// Language or tool name: `rust`, `python`, `go`, `cmake`, `node`,
    /// `java`, `typescript`, `c`, `cpp`.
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
        "package.json" => detect_package_json(path, out),
        "pom.xml" => detect_maven(path, out),
        "build.gradle" | "build.gradle.kts" => detect_gradle(path, out),
        "compile_commands.json" => detect_compile_commands(path, out),
        "tsconfig.json" | "jsconfig.json" => detect_tsconfig(path, out),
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
        // `set(CMAKE_C_STANDARD 11)`/`set(CMAKE_CXX_STANDARD 17)` land
        // in the variable tables; `CMAKE_*_EXTENSIONS` selects the gnu
        // dialect, which the year normalization ignores.
        for (var, lang) in [("CMAKE_C_STANDARD", "c"), ("CMAKE_CXX_STANDARD", "cpp")] {
            let value = model
                .variables
                .get(var)
                .or_else(|| model.cache_variables.get(var));
            if let Some(year) = value.and_then(|v| cmake_std_year(lang, v)) {
                push(out, lang, year.to_string(), VersionKind::Language, path);
            }
        }
    }
}

/// `package.json`: `engines.*` version ranges (node, npm, ...) plus
/// the `typescript` dependency spec when present.
fn detect_package_json(path: &Path, out: &mut Vec<LanguageVersion>) {
    let Ok(model) = crate::build::package_json::parse_package_json(path) else {
        return;
    };
    for (tool, range) in &model.engines {
        push(out, tool, range.clone(), VersionKind::Language, path);
    }
    if let Some(ts) = model.dependencies.iter().find(|d| d.name == "typescript") {
        push(
            out,
            "typescript",
            ts.spec.clone(),
            VersionKind::Toolchain,
            path,
        );
    }
}

/// `pom.xml`: Java language level from compiler properties. Priority:
/// `maven.compiler.release` (the modern single knob), then
/// `java.version`, then `maven.compiler.source`/`target`. Legacy
/// `1.x` spellings are normalized (`1.8` -> `8`).
fn detect_maven(path: &Path, out: &mut Vec<LanguageVersion>) {
    let Ok(model) = crate::build::maven::parse_maven_pom(path) else {
        return;
    };
    let prop = |keys: &[&str]| -> Option<String> {
        keys.iter().find_map(|k| {
            model
                .properties
                .get(*k)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty() && !v.contains('$'))
        })
    };
    // `release`/`java.version` is the single modern knob and wins;
    // `source`/`target` are emitted only when it is absent (they
    // normally mirror each other and would duplicate the row).
    if let Some(v) = prop(&["maven.compiler.release", "java.version"]) {
        push(
            out,
            "java",
            normalize_java_version(&v),
            VersionKind::Language,
            path,
        );
    } else {
        let mut emitted = std::collections::BTreeSet::new();
        for key in ["maven.compiler.source", "maven.compiler.target"] {
            if let Some(v) = prop(&[key]) {
                let v = normalize_java_version(&v);
                if emitted.insert(v.clone()) {
                    push(out, "java", v, VersionKind::Language, path);
                }
            }
        }
    }
}

/// Normalize a declared Java version: `1.8` -> `8`, `11` -> `11`.
/// Non-numeric values pass through unchanged (they evaluate to
/// `Unknown` in the capability KB).
fn normalize_java_version(v: &str) -> String {
    if let Some(rest) = v.strip_prefix("1.") {
        if rest.chars().all(|c| c.is_ascii_digit()) {
            return rest.to_string();
        }
    }
    v.to_string()
}

/// `build.gradle(.kts)`: `java_version` rendered by the Gradle
/// model (`toolchain.languageVersion` or source/target
/// compatibility).
fn detect_gradle(path: &Path, out: &mut Vec<LanguageVersion>) {
    let Ok(model) = crate::build::gradle::parse_gradle(path) else {
        return;
    };
    if let Some(v) = &model.java_version {
        let v = v.trim().trim_matches(|c| c == '\'' || c == '"' || c == ';');
        if !v.is_empty() {
            push(out, "java", v.to_string(), VersionKind::Language, path);
        }
    }
}

/// `compile_commands.json`: distinct `-std=` values across entries,
/// normalized to standard years. Language comes from the entry's
/// file extension, falling back to the `-std` spelling (`c++` vs `c`).
fn detect_compile_commands(path: &Path, out: &mut Vec<LanguageVersion>) {
    let Ok(db) = crate::build::compile_commands::parse_compile_commands(path) else {
        return;
    };
    let mut seen = std::collections::BTreeSet::new();
    for entry in &db.entries {
        let Some(std) = &entry.std else { continue };
        let ext = entry
            .file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        let lang = match ext {
            "c" | "h" => Some("c"),
            "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" | "c++" | "h++" => Some("cpp"),
            _ => None,
        }
        .or_else(|| {
            if std.contains("++") {
                Some("cpp")
            } else if std.starts_with('c') {
                Some("c")
            } else {
                None
            }
        });
        let Some(lang) = lang else { continue };
        let Some(year) = std_flag_year(lang, std) else {
            continue;
        };
        if seen.insert((lang, year)) {
            push(out, lang, year.to_string(), VersionKind::Language, path);
        }
    }
}

/// `tsconfig.json`/`jsconfig.json`: the effective ECMAScript target —
/// `compilerOptions.target` after `extends` merging, falling back to
/// the highest numeric `lib` `es*` entry when `target` is unset.
/// Recorded as a `javascript` language declaration; `esnext` and
/// non-numeric spellings pass through verbatim (they evaluate to
/// `Unknown` in the capability KB).
fn detect_tsconfig(path: &Path, out: &mut Vec<LanguageVersion>) {
    let Ok(cfg) = crate::build::tsconfig::parse_tsconfig(path) else {
        return;
    };
    let version = cfg
        .compiler_options
        .target
        .as_deref()
        .and_then(normalize_ecma_target)
        .or_else(|| {
            cfg.compiler_options
                .lib
                .iter()
                .filter_map(|l| ecma_lib_year(l))
                .max()
                .map(|y| y.to_string())
        });
    if let Some(v) = version {
        push(out, "javascript", v, VersionKind::Language, path);
    }
}

/// Normalize a `compilerOptions.target` spelling (`"ES2020"`,
/// `"es5"`, `"esnext"`) to a comparable version string. `es3`/`es5`
/// map to `"3"`/`"5"`; `esYYYY` maps to the year; anything else
/// (`esnext`, dialects) passes through lowercase verbatim.
fn normalize_ecma_target(target: &str) -> Option<String> {
    let t = target.trim().to_ascii_lowercase();
    let digits = t.strip_prefix("es")?;
    if digits.chars().all(|c| c.is_ascii_digit()) && !digits.is_empty() {
        // "es5" -> "5", "es2020" -> "2020"; "es3" -> "3".
        return Some(digits.trim_start_matches('0').to_string());
    }
    // "esnext" and friends: keep verbatim so the record stays
    // faithful; capability evaluation reports Unknown.
    Some(t)
}

/// Extract the ECMAScript year from a `lib` entry (`"es2020"`,
/// `"lib.es2015.d.ts"`); `es3`/`es5` map to 3/5. Non-es entries
/// (`dom`, `webworker`, ...) return `None`.
fn ecma_lib_year(lib: &str) -> Option<u32> {
    let mut s = lib.trim().to_ascii_lowercase();
    if let Some(rest) = s.strip_prefix("lib.") {
        s = rest.to_string();
    }
    if let Some(rest) = s.strip_suffix(".d.ts") {
        s = rest.to_string();
    }
    let digits = s.strip_prefix("es")?;
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u32>().ok()
}

/// Map a `-std=` flag value (`c11`, `gnu++17`, `c++latest`,
/// `iso9899:2011`) to the standard's publication year. Returns `None`
/// for dialects/editions without a fixed year (`latest`, `gnu89`
/// aliases are mapped; vendor extensions are not).
fn std_flag_year(lang: &str, std: &str) -> Option<&'static str> {
    let s = std.trim().to_ascii_lowercase();
    // Strip dialect prefixes: `gnu`, `gnu++`, `iso9899:`.
    let core = s
        .strip_prefix("gnu++")
        .map(|r| format!("++{r}"))
        .or_else(|| s.strip_prefix("gnu").map(str::to_string))
        .unwrap_or_else(|| s.clone());
    let core = core
        .strip_prefix("iso9899:")
        .map(str::to_string)
        .unwrap_or(core);
    let core = core.as_str();
    match (lang, core) {
        ("c", "c89") | ("c", "c90") | ("c", "89") | ("c", "90") => Some("1990"),
        ("c", "c99") | ("c", "99") | ("c", "1999") => Some("1999"),
        ("c", "c11") | ("c", "11") | ("c", "2011") => Some("2011"),
        ("c", "c17") | ("c", "17") | ("c", "2017") => Some("2017"),
        ("c", "c23") | ("c", "23") | ("c", "2023") => Some("2023"),
        ("cpp", "c++98") | ("cpp", "++98") | ("cpp", "98") => Some("1998"),
        ("cpp", "c++03") | ("cpp", "++03") | ("cpp", "03") => Some("2003"),
        ("cpp", "c++11") | ("cpp", "++11") | ("cpp", "11") => Some("2011"),
        ("cpp", "c++14") | ("cpp", "++14") | ("cpp", "14") => Some("2014"),
        ("cpp", "c++17") | ("cpp", "++17") | ("cpp", "17") => Some("2017"),
        ("cpp", "c++20") | ("cpp", "++20") | ("cpp", "20") => Some("2020"),
        ("cpp", "c++23") | ("cpp", "++23") | ("cpp", "23") => Some("2023"),
        ("cpp", "c++26") | ("cpp", "++26") | ("cpp", "26") => Some("2026"),
        _ => None,
    }
}

/// Map a CMake `CMAKE_C_STANDARD`/`CMAKE_CXX_STANDARD` value (a bare
/// edition number like `11`/`17`, possibly with a trailing `.` or
/// dialect suffix) to the standard's publication year.
fn cmake_std_year(lang: &str, value: &str) -> Option<&'static str> {
    let digits: String = value
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return None;
    }
    std_flag_year(lang, &digits)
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
    fn detects_java_typescript_and_native_standards() {
        let root = fixture_dir("extended");
        fs::write(
            root.join("package.json"),
            r#"{"name":"x","engines":{"node":">=18"},"devDependencies":{"typescript":"^5.3.0"}}"#,
        )
        .unwrap();
        fs::write(
            root.join("pom.xml"),
            "<project><properties><maven.compiler.release>17</maven.compiler.release></properties></project>",
        )
        .unwrap();
        fs::write(
            root.join("build.gradle"),
            "java { sourceCompatibility = '11' }\n",
        )
        .unwrap();
        fs::write(
            root.join("compile_commands.json"),
            r#"[{"directory":"/x","file":"src/a.c","arguments":["gcc","-std=gnu11","-c","a.c"]},
                {"directory":"/x","file":"src/b.cpp","arguments":["g++","-std=c++17","-c","b.cpp"]},
                {"directory":"/x","file":"src/c.c","arguments":["gcc","-std=c11","-c","c.c"]}]"#,
        )
        .unwrap();
        fs::write(
            root.join("CMakeLists.txt"),
            "cmake_minimum_required(VERSION 3.20)\nset(CMAKE_CXX_STANDARD 20)\n",
        )
        .unwrap();

        let versions = detect_versions(&root).unwrap();
        let find = |name: &str, kind: VersionKind| {
            versions
                .iter()
                .find(|v| v.name == name && v.kind == kind)
                .map(|v| v.version.clone())
        };
        assert_eq!(find("node", VersionKind::Language).as_deref(), Some(">=18"));
        assert_eq!(
            find("typescript", VersionKind::Toolchain).as_deref(),
            Some("^5.3.0")
        );
        // maven.compiler.release (pom.xml) and gradle sourceCompatibility
        // (build.gradle) each contribute one java row.
        let mut java_versions: Vec<&str> = versions
            .iter()
            .filter(|v| v.name == "java")
            .map(|v| v.version.as_str())
            .collect();
        java_versions.sort_unstable();
        assert_eq!(java_versions, ["11", "17"]);
        // gnu11 and c11 normalize to the same year and dedup to one row.
        let c_versions: Vec<&str> = versions
            .iter()
            .filter(|v| v.name == "c")
            .map(|v| v.version.as_str())
            .collect();
        assert_eq!(c_versions, ["2011"]);
        assert!(versions.iter().any(|v| v.name == "cpp"
            && v.version == "2017"
            && v.source.ends_with("compile_commands.json")));
        assert!(versions.iter().any(|v| v.name == "cpp"
            && v.version == "2020"
            && v.source.ends_with("CMakeLists.txt")));
    }

    #[test]
    fn detects_tsconfig_ecmascript_target() {
        let root = fixture_dir("tsconfig");
        fs::write(
            root.join("tsconfig.base.json"),
            r#"{"compilerOptions": {"target": "ES2019", "lib": ["es2019"]}}"#,
        )
        .unwrap();
        // Child overrides target; lib-only sibling falls back to lib.
        fs::write(
            root.join("tsconfig.json"),
            "// comment\n{\"extends\": \"./tsconfig.base.json\",\"compilerOptions\": {\"target\": \"ES2022\"}}",
        )
        .unwrap();
        fs::create_dir_all(root.join("pkg")).unwrap();
        fs::write(
            root.join("pkg").join("jsconfig.json"),
            r#"{"compilerOptions": {"lib": ["dom", "es2021"]}}"#,
        )
        .unwrap();
        let versions = detect_versions(&root).unwrap();
        let js: Vec<&str> = versions
            .iter()
            .filter(|v| v.name == "javascript")
            .map(|v| v.version.as_str())
            .collect();
        assert_eq!(js, ["2021", "2022"]);
        assert!(versions.iter().all(|v| v.kind == VersionKind::Language));
        // normalize helpers
        assert_eq!(normalize_ecma_target("ES5").as_deref(), Some("5"));
        assert_eq!(normalize_ecma_target("es2015").as_deref(), Some("2015"));
        assert_eq!(normalize_ecma_target("ESNext").as_deref(), Some("esnext"));
        assert_eq!(normalize_ecma_target("amd").as_deref(), None);
        assert_eq!(ecma_lib_year("es2020"), Some(2020));
        assert_eq!(ecma_lib_year("lib.es2015.d.ts"), Some(2015));
        assert_eq!(ecma_lib_year("dom"), None);
        assert_eq!(ecma_lib_year("esnext"), None);
    }

    #[test]
    fn std_flag_year_maps_editions() {
        assert_eq!(std_flag_year("c", "c11"), Some("2011"));
        assert_eq!(std_flag_year("c", "gnu17"), Some("2017"));
        assert_eq!(std_flag_year("c", "c99"), Some("1999"));
        assert_eq!(std_flag_year("cpp", "c++17"), Some("2017"));
        assert_eq!(std_flag_year("cpp", "gnu++20"), Some("2020"));
        assert_eq!(std_flag_year("cpp", "c++03"), Some("2003"));
        assert_eq!(std_flag_year("c", "c++17"), None);
        assert_eq!(std_flag_year("cpp", "c++latest"), None);
        assert_eq!(cmake_std_year("cpp", "17"), Some("2017"));
        assert_eq!(cmake_std_year("c", "99"), Some("1999"));
        assert_eq!(cmake_std_year("c", ""), None);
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
