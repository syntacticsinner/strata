//! Hostile/untrusted-input regression suite (roadmap 4.4 "Add security
//! tests").
//!
//! Exercises the *public*, path-based parser entry points — the surface
//! `strata` commands actually call — with inputs crafted to hit the
//! documented depth/count/size bounds (`MAX_INCLUDE_DEPTH`,
//! `MAX_EXTENDS_DEPTH`, `MAX_EXPR_DEPTH`, `MAX_XML_DEPTH`,
//! `MAX_GLOB_PATTERN_LEN`, serde recursion limits, iterative scanners).
//! Unit tests cover the same bounds on internal helpers; this suite
//! guards the end-to-end file→parser path and the parsers that had no
//! dedicated hostile-input coverage (Gradle, compile_commands,
//! package.json, CMake presets).
//!
//! Every case runs on a thread with a timeout: a missing bound fails
//! the test instead of hanging CI.
//!
//! Later slices added `strata.toml`/`plugin.toml` toml-recursion
//! coverage and the `core::ingest` JSONL/array parsers — the latter
//! document that serde_json skips unknown fields *iteratively*, so
//! deep nesting in unrecognized keys is linear work, not recursion.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use strata_core::build::{
    cargo, cmake, cmake_presets, compile_commands, gradle, maven, meson, package_json, tsconfig,
};
use strata_core::{config, ingest, plugin};

/// Generous bound — guarded inputs finish in milliseconds; this only
/// catches a missing guard, not a slow machine.
const TIMEOUT: Duration = Duration::from_secs(30);

/// Unique-per-test temp directory removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("strata-sec-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs `f` on a thread and fails the test if it does not return
/// within [`TIMEOUT`].
fn run<T: Send + 'static>(name: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    match rx.recv_timeout(TIMEOUT) {
        Ok(v) => v,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            panic!("{name} did not terminate within {TIMEOUT:?} — missing input bound?")
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => panic!("{name} panicked"),
    }
}

#[test]
fn meson_deep_expression_is_bounded() {
    // MAX_EXPR_DEPTH is 64; 80 levels of parentheses must error rather
    // than recurse until the stack overflows.
    let dir = TempDir::new("meson-depth");
    let depth = 80;
    let src = format!("x = {}1{}\n", "(".repeat(depth), ")".repeat(depth));
    let path = dir.write("meson.build", &src);
    let result = run("meson deep expression", move || meson::parse_meson(&path));
    assert!(
        result.is_err(),
        "expected depth-limit error, got {result:?}"
    );
}

#[test]
fn maven_pom_deep_xml_is_bounded() {
    // MAX_XML_DEPTH is 256; 264 nested elements must error rather than
    // build a drop-recursion-deep tree.
    let dir = TempDir::new("maven-depth");
    let depth = 264;
    let mut src = String::new();
    for _ in 0..depth {
        src.push_str("<a>");
    }
    src.push('x');
    for _ in 0..depth {
        src.push_str("</a>");
    }
    let path = dir.write("pom.xml", &src);
    let result = run("maven deep xml", move || maven::parse_maven_pom(&path));
    assert!(
        result.is_err(),
        "expected depth-limit error, got {result:?}"
    );
}

#[test]
fn makefile_include_chain_is_bounded() {
    // MAX_INCLUDE_DEPTH is 64; a chain of distinct includes must error
    // rather than recurse.
    let dir = TempDir::new("make-include");
    let n = 69;
    for i in 0..n {
        let text = if i + 1 < n {
            format!("include inc{}.mk\n", i + 1)
        } else {
            String::new()
        };
        dir.write(&format!("inc{i}.mk"), &text);
    }
    let path = dir.0.join("inc0.mk");
    let result = run("makefile include chain", move || {
        strata_core::build::parse_makefile(&path)
    });
    assert!(result.is_err(), "expected include-depth error, got ok");
}

#[test]
fn cmake_include_chain_is_bounded() {
    // MAX_INCLUDE_DEPTH is 64; a chain of distinct include() calls must
    // error rather than recurse.
    let dir = TempDir::new("cmake-include");
    let n = 69;
    for i in 0..n {
        let text = if i + 1 < n {
            format!("include(inc{}.cmake)\n", i + 1)
        } else {
            String::new()
        };
        dir.write(&format!("inc{i}.cmake"), &text);
    }
    let path = dir.0.join("inc0.cmake");
    let result = run("cmake include chain", move || cmake::parse_cmake(&path));
    assert!(result.is_err(), "expected include-depth error, got ok");
}

#[test]
fn tsconfig_extends_chain_is_bounded() {
    // MAX_EXTENDS_DEPTH caps chained base configs; the over-deep link is
    // recorded with a note and skipped rather than recursing.
    let dir = TempDir::new("tsconfig-extends");
    let n = 69;
    for i in 0..n {
        let text = if i + 1 < n {
            format!(r#"{{"extends": "./c{}.json"}}"#, i + 1)
        } else {
            "{}".to_string()
        };
        dir.write(&format!("c{i}.json"), &text);
    }
    let path = dir.0.join("c0.json");
    let cfg = run("tsconfig extends chain", move || {
        tsconfig::parse_tsconfig(&path)
    });
    let cfg = cfg.expect("extends chain should still parse");
    assert!(
        cfg.extends
            .iter()
            .any(|e| e.note.as_deref() == Some("extends depth limit exceeded")),
        "expected a depth-limit note in {:?}",
        cfg.extends
    );
}

#[test]
fn cargo_toml_hostile_member_glob_is_bounded() {
    // MAX_GLOB_PATTERN_LEN caps member patterns; an overlong pattern is
    // reported unmatched rather than expanded.
    let dir = TempDir::new("cargo-glob");
    let path = dir.write(
        "Cargo.toml",
        &format!("[workspace]\nmembers = [\"{}\"]\n", "a".repeat(1100)),
    );
    let model = run("cargo hostile glob", move || cargo::parse_cargo_toml(&path));
    let model = model.expect("overlong pattern should not fail parsing");
    assert!(model.workspace_member_dirs.is_empty());
    assert_eq!(model.workspace_unmatched_members.len(), 1);
}

#[test]
fn compile_commands_deep_json_is_bounded() {
    // Unknown keys are ignored, so a deeply nested value in one still
    // reaches serde_json's recursion limit and must error — not crash.
    let dir = TempDir::new("cc-json");
    let mut src = String::from(r#"[{"file": "a.c", "arguments": ["cc"], "x": "#);
    for _ in 0..200 {
        src.push('[');
    }
    for _ in 0..200 {
        src.push(']');
    }
    src.push_str("}]");
    let path = dir.write("compile_commands.json", &src);
    let result = run("compile_commands deep json", move || {
        compile_commands::parse_compile_commands(&path)
    });
    assert!(result.is_err(), "expected serde recursion error, got ok");
}

#[test]
fn package_json_deep_nesting_is_bounded() {
    // package.json parses through serde_json::Value; deep nesting must
    // hit the recursion limit.
    let dir = TempDir::new("pkg-json");
    let mut src = String::from(r#"{"name": "x", "x": "#);
    for _ in 0..200 {
        src.push('[');
    }
    for _ in 0..200 {
        src.push(']');
    }
    src.push('}');
    let path = dir.write("package.json", &src);
    let result = run("package_json deep nesting", move || {
        package_json::parse_package_json(&path)
    });
    assert!(result.is_err(), "expected serde recursion error, got ok");
}

#[test]
fn cmake_presets_deep_nesting_is_bounded() {
    // CMakePresets parses through serde_json::Value; deep nesting must
    // hit the recursion limit.
    let dir = TempDir::new("presets-json");
    let mut src = String::from(r#"{"version": 1, "x": "#);
    for _ in 0..200 {
        src.push('[');
    }
    for _ in 0..200 {
        src.push(']');
    }
    src.push_str(r#", "configurePresets": []}"#);
    let path = dir.write("CMakePresets.json", &src);
    let result = run("cmake_presets deep nesting", move || {
        cmake_presets::parse_cmake_presets(&path)
    });
    assert!(result.is_err(), "expected serde recursion error, got ok");
}

#[test]
fn gradle_deeply_nested_blocks_terminate() {
    // The Gradle parser is iterative (brace-depth counters, no
    // recursion); deeply nested blocks must terminate. Result value is
    // unconstrained — termination is the security property.
    let dir = TempDir::new("gradle-depth");
    let depth = 50_000;
    let mut src = String::from("dependencies {\n");
    for _ in 0..depth {
        src.push('{');
    }
    src.push('x');
    for _ in 0..depth {
        src.push('}');
    }
    src.push_str("\n}\n");
    let path = dir.write("build.gradle", &src);
    run("gradle deep nesting", move || {
        let _ = gradle::parse_gradle(&path);
    });
}

#[test]
fn strata_toml_deep_nesting_is_bounded() {
    // `strata.toml` parses through toml's recursion guard; deeply
    // nested inline tables must error rather than recurse.
    let dir = TempDir::new("strata-toml");
    let mut value = String::from("1");
    for _ in 0..500 {
        value = format!("{{a = {value}}}");
    }
    let path = dir.write("strata.toml", &format!("x = {value}\n"));
    let result = run("strata.toml deep nesting", move || {
        config::ProjectConfig::load(&path)
    });
    assert!(result.is_err(), "expected toml depth error, got ok");
}

#[test]
fn plugin_manifest_deep_nesting_is_bounded() {
    // A hostile `plugin.toml` with deeply nested command schemas must
    // hit the same toml recursion guard.
    let dir = TempDir::new("plugin-manifest");
    let mut schema = String::from(r#"{type = "string"}"#);
    for _ in 0..500 {
        schema = format!(r#"{{type = "object", properties = {{a = {schema}}}}}"#);
    }
    let text = format!(
        "name = \"p\"\nversion = \"1\"\ncommand = [\"true\"]\n\n[commands.ping]\ninput = {schema}\n"
    );
    let path = dir.write(plugin::MANIFEST_FILE, &text);
    let result = run("plugin manifest deep nesting", move || {
        plugin::parse_manifest(&path)
    });
    assert!(result.is_err(), "expected toml depth error, got ok");
}

#[test]
fn ingest_ruff_deep_nesting_is_bounded() {
    // ruff output is a JSON array parsed into flat structs; unknown
    // fields are skipped by serde_json's *iterative* `ignore_value`,
    // so deeply nested junk is linear work, not recursion — the parse
    // must succeed with the entry's real fields intact.
    let dir = TempDir::new("ingest-ruff");
    let mut src = String::from(
        r#"[{"code":"F401","filename":"a.py","location":{"row":1,"column":1},"message":"m","x":"#,
    );
    for _ in 0..200 {
        src.push('[');
    }
    for _ in 0..200 {
        src.push(']');
    }
    src.push_str("}]");
    let path = dir.write("ruff.json", &src);
    let text = std::fs::read_to_string(&path).unwrap();
    let result = run("ingest ruff deep nesting", move || {
        ingest::parse_ruff_json(&text)
    });
    let (diags, skipped) = result.expect("iterative unknown-field skip should succeed");
    assert_eq!(diags.len(), 1);
    assert_eq!(skipped, 0);
}

#[test]
fn ingest_eslint_deep_nesting_is_bounded() {
    // Same iterative-skip posture as ruff: deep nesting inside an
    // unknown field must not recurse.
    let dir = TempDir::new("ingest-eslint");
    let mut src = String::from(r#"[{"filePath":"a.js","x":["#);
    for _ in 0..200 {
        src.push('[');
    }
    for _ in 0..200 {
        src.push(']');
    }
    src.push_str(r#"],"messages":[]}]"#);
    let path = dir.write("eslint.json", &src);
    let text = std::fs::read_to_string(&path).unwrap();
    let result = run("ingest eslint deep nesting", move || {
        ingest::parse_eslint_json(&text)
    });
    let (diags, skipped) = result.expect("iterative unknown-field skip should succeed");
    assert!(diags.is_empty());
    assert_eq!(skipped, 0);
}

#[test]
fn ingest_rustc_deep_nesting_is_bounded() {
    // rustc JSONL: a line whose unknown field nests deeply is skipped
    // iteratively; the spanless message counts as skipped, not fatal.
    let dir = TempDir::new("ingest-rustc");
    let mut line = String::from(r#"{"message":"m","level":"warning","spans":[],"x":["#);
    for _ in 0..200 {
        line.push('[');
    }
    for _ in 0..200 {
        line.push(']');
    }
    line.push_str("]}\n");
    let path = dir.write("rustc.jsonl", &line);
    let text = std::fs::read_to_string(&path).unwrap();
    let result = run("ingest rustc deep nesting", move || {
        ingest::parse_rustc_json(&text)
    });
    let (diags, skipped) = result.expect("iterative unknown-field skip should succeed");
    assert!(diags.is_empty());
    assert_eq!(skipped, 1);
}
