//! Planted-defect generation for the eval harness (capability
//! catalog X36 mutate slice — `docs/planning/capability-extensions.md`,
//! decision `docs/decisions/corpus-mutation.md`).
//!
//! `mutate_path` takes a source file or directory, appends one
//! self-contained defect function per applicable operator, writes the
//! mutants under an output directory preserving relative paths, and
//! emits an `expect.toml` manifest that `strata eval` scores directly.
//! Mutations are source-level defect injection (one per mutant file),
//! deterministic (FNV-1a-derived identifiers, no RNG), and limited to
//! the operator×language matrix proven by the hand-planted fixture.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::planted::Expectation;

/// Languages with v1 mutation operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Language {
    /// Rust (`.rs`).
    Rust,
    /// Python (`.py`).
    Python,
    /// Go (`.go`).
    Go,
    /// C (`.c`, `.h`).
    C,
    /// JavaScript (`.js`, `.jsx`, `.mjs`, `.cjs`).
    JavaScript,
}

impl Language {
    /// Comment prefix for the generated marker line.
    fn comment(self) -> &'static str {
        match self {
            Self::Python => "#",
            _ => "//",
        }
    }
}

/// Detect the mutation language from a file extension.
pub fn language_for_path(path: &Path) -> Option<Language> {
    match path.extension()?.to_str()? {
        "rs" => Some(Language::Rust),
        "py" => Some(Language::Python),
        "go" => Some(Language::Go),
        "c" | "h" => Some(Language::C),
        "js" | "jsx" | "mjs" | "cjs" => Some(Language::JavaScript),
        _ => None,
    }
}

/// One defect-injection operator: appends a function carrying a known
/// defect and emits the matching `[[expect]]` row.
pub struct Operator {
    /// Operator id used in mutant filenames and `--operators`
    /// filtering (`dead-store`).
    pub id: &'static str,
    /// `core::dataflow::ANALYSES` name the expectation targets.
    pub analysis: &'static str,
    /// Fact type discriminator the expectation targets.
    pub fact: &'static str,
    /// Whether `contains` targets the generated function name
    /// (`dead_branch` facts key on `function`) rather than the
    /// variable name.
    pub contains_fn: bool,
    /// Snippet templates keyed by language name (`"rust"`, ...);
    /// `{f}` = function name, `{v}` = variable name.
    templates: &'static [(&'static str, &'static str)],
}

impl Operator {
    fn template(&self, lang: Language) -> Option<&'static str> {
        let key = match lang {
            Language::Rust => "rust",
            Language::Python => "python",
            Language::Go => "go",
            Language::C => "c",
            Language::JavaScript => "js",
        };
        self.templates
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, t)| *t)
    }

    /// Snake-case form of the operator id for identifier-safe use.
    fn snake(&self) -> String {
        self.id.replace('-', "_")
    }
}

/// The v1 operator table — mirrors the defect classes proven by
/// `tests/fixtures/planted-bugs` (see
/// `docs/decisions/corpus-mutation.md` for the coverage rationale).
pub const OPERATORS: &[Operator] = &[
    Operator {
        id: "dead-store",
        analysis: "dead-stores",
        fact: "dead_store",
        contains_fn: false,
        templates: &[
            ("rust", "fn {f}() {{\n    let mut {v} = 1;\n    {v} = 2;\n}}\n"),
            ("python", "def {f}():\n    {v} = 1\n    {v} = 2\n    return None\n"),
            ("go", "func {f}() int {{\n\t{v} := 1\n\t{v} = 2\n\treturn 0\n}}\n"),
            ("c", "int {f}(void) {{\n    int {v} = 1;\n    {v} = 2;\n    return 0;\n}}\n"),
            ("js", "function {f}() {{\n    let {v} = 1;\n    {v} = 2;\n    return 0;\n}}\n"),
        ],
    },
    Operator {
        id: "unused-variable",
        analysis: "unused-variables",
        fact: "unused_variable",
        contains_fn: false,
        templates: &[
            ("rust", "fn {f}(p: i32) {{\n    let {v} = p + 1;\n}}\n"),
            ("python", "def {f}(p):\n    {v} = p + 1\n    return 0\n"),
            ("go", "func {f}(p int) int {{\n\t{v} := p + 1\n\treturn 0\n}}\n"),
            ("c", "int {f}(int p) {{\n    int {v} = p + 1;\n    return 0;\n}}\n"),
            ("js", "function {f}(p) {{\n    const {v} = p + 1;\n    return 0;\n}}\n"),
        ],
    },
    Operator {
        id: "uninitialized-use",
        analysis: "uninitialized-uses",
        fact: "uninitialized_use",
        contains_fn: false,
        // JS `let x;` is `undefined`-initialized — not a defect
        // (same reason the hand fixture dropped its JS expectation).
        templates: &[
            (
                "rust",
                "fn {f}(flag: bool) -> i32 {{\n    let {v}: i32;\n    if flag {{\n        {v} = 1;\n    }}\n    {v}\n}}\n",
            ),
            (
                "python",
                "def {f}(flag):\n    if flag:\n        {v} = 1\n    return {v}\n",
            ),
            (
                "c",
                "int {f}(int flag) {{\n    int {v};\n    if (flag) {{\n        {v} = 1;\n    }}\n    return {v};\n}}\n",
            ),
        ],
    },
    Operator {
        id: "unreachable-block",
        analysis: "unreachable-blocks",
        fact: "unreachable_block",
        contains_fn: false,
        templates: &[
            ("rust", "fn {f}() -> i32 {{\n    return 1;\n    let {v} = 2;\n    {v}\n}}\n"),
            ("python", "def {f}():\n    return 1\n    {v} = 2\n    return {v}\n"),
            ("c", "int {f}(void) {{\n    return 1;\n    int {v} = 2;\n    return {v};\n}}\n"),
            ("js", "function {f}() {{\n    return 1;\n    let {v} = 2;\n    return {v};\n}}\n"),
        ],
    },
    Operator {
        id: "taint-analysis",
        analysis: "taint-analysis",
        fact: "tainted_use",
        contains_fn: false,
        templates: &[
            ("rust", "fn {f}(input: String) -> usize {{\n    let {v} = input.len();\n    {v} + 1\n}}\n"),
            ("python", "def {f}(user):\n    {v} = str(user)\n    return len({v})\n"),
            ("go", "func {f}(user string) int {{\n\t{v} := len(user)\n\treturn {v} + 1\n}}\n"),
            ("c", "int {f}(char *input) {{\n    int {v} = input[0];\n    return {v} + 1;\n}}\n"),
            ("js", "function {f}(user) {{\n    const {v} = String(user);\n    return {v}.length + 1;\n}}\n"),
        ],
    },
    Operator {
        id: "dead-branch",
        analysis: "branch-pruning",
        fact: "dead_branch",
        contains_fn: true,
        // Only Rust is proven to record constant-false guards; other
        // lowerings may not populate `BranchGuard`s for literals.
        templates: &[(
            "rust",
            "fn {f}(_flag: bool) -> i32 {{\n    if false {{\n        return 99;\n    }}\n    1\n}}\n",
        )],
    },
];

/// Operators applicable to `lang`, in table order.
pub fn operators_for(lang: Language) -> Vec<&'static Operator> {
    OPERATORS
        .iter()
        .filter(|op| op.template(lang).is_some())
        .collect()
}

/// Look up an operator by id.
pub fn operator_by_id(id: &str) -> Option<&'static Operator> {
    OPERATORS.iter().find(|op| op.id == id)
}

/// FNV-1a 64-bit hash (same construction as `cache`/`config`).
fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// One generated mutant: mutant file content plus its expectation.
#[derive(Debug)]
pub struct Mutant {
    /// Operator id (`dead-store`).
    pub operator: &'static str,
    /// Path of the mutant file relative to the output root
    /// (`/`-separated, matching `expect.toml` `file` entries).
    pub rel_path: String,
    /// Full mutant file content (original + appended defect fn).
    pub content: String,
    /// The expectation row for this mutant.
    pub expectation: Expectation,
}

/// Generate mutants for one source file. `rel` is the source's
/// `/`-separated path relative to the mutation root (used for hash
/// derivation and output layout). `ops` selects operators; an empty
/// slice generates nothing. Returns mutants in operator order.
pub fn mutants_for(rel: &str, source: &str, lang: Language, ops: &[&Operator]) -> Vec<Mutant> {
    let path = Path::new(rel);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "mutant".to_string());
    let ext = path
        .extension()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let parent = path
        .parent()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .filter(|p| !p.is_empty() && p != ".")
        .unwrap_or_default();

    let mut out = Vec::new();
    for op in ops {
        let hash = fnv1a64(format!("{rel}\u{0}{}", op.id).as_bytes());
        let tag = format!("{hash:016x}");
        let f = format!("strata_m_{}_{}", op.snake(), &tag[..12]);
        let v = format!("v_{tag}");
        let snippet = op
            .template(lang)
            .expect("operators_for filters by template")
            .replace("{f}", &f)
            .replace("{v}", &v);

        let mut content = source.trim_end().to_string();
        content.push_str("\n\n");
        content.push_str(lang.comment());
        content.push_str(&format!(" strata-mutate {}\n", op.id));
        content.push_str(&snippet);

        let file_name = format!("{stem}.{}.{ext}", op.id);
        let rel_out = if parent.is_empty() {
            file_name
        } else {
            format!("{parent}/{file_name}")
        };
        out.push(Mutant {
            operator: op.id,
            rel_path: rel_out.clone(),
            content,
            expectation: Expectation {
                file: rel_out,
                analysis: op.analysis.to_string(),
                fact: op.fact.to_string(),
                contains: if op.contains_fn { f } else { v },
            },
        });
    }
    out
}

/// One generated mutant on disk (for reporting).
#[derive(Debug, Serialize)]
pub struct MutantRecord {
    /// Mutant file path relative to the output root.
    pub file: String,
    /// Operator id.
    pub operator: String,
    /// Analysis the expectation targets.
    pub analysis: String,
    /// Fact type the expectation targets.
    pub fact: String,
    /// `contains` substring the expectation asserts.
    pub contains: String,
}

/// Inputs skipped during mutation (unsupported language, unreadable).
#[derive(Debug, Serialize)]
pub struct SkippedSource {
    /// Path relative to the mutation root.
    pub file: String,
    /// Reason it was skipped.
    pub reason: String,
}

/// Result of `mutate_path`.
#[derive(Debug, Default)]
pub struct MutateReport {
    /// Output root the mutants and `expect.toml` were written under.
    pub out_dir: PathBuf,
    /// Generated mutants (sorted by file).
    pub mutants: Vec<MutantRecord>,
    /// Sources skipped (unsupported extension or read failure).
    pub skipped: Vec<SkippedSource>,
    /// Path of the written `expect.toml`.
    pub manifest: PathBuf,
}

/// Recursively collect regular files under `dir`, skipping hidden
/// entries and `target`/`.git` directories.
fn collect_files(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || name == "target" {
            continue;
        }
        if path.is_dir() {
            collect_files(&path, base, out);
        } else if path.is_file() {
            let rel = path
                .strip_prefix(base)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
}

/// Generate mutants for `input` (a file or directory) into `out_dir`
/// and write `<out_dir>/expect.toml`. `operators` filters by
/// operator id; `None` applies every applicable operator.
pub fn mutate_path(
    input: &Path,
    out_dir: &Path,
    operators: Option<&[String]>,
) -> Result<MutateReport, String> {
    // (rel path for hashing/layout, absolute source path)
    let mut sources: Vec<(String, PathBuf)> = Vec::new();
    if input.is_file() {
        let rel = input
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "input".to_string());
        sources.push((rel, input.to_path_buf()));
    } else if input.is_dir() {
        collect_files(input, input, &mut sources);
        sources.sort();
    } else {
        return Err(format!("no such file or directory: {}", input.display()));
    }

    let mut report = MutateReport {
        out_dir: out_dir.to_path_buf(),
        ..Default::default()
    };
    let mut expectations: Vec<Expectation> = Vec::new();

    for (rel, abs) in sources {
        let Some(lang) = language_for_path(&abs) else {
            report.skipped.push(SkippedSource {
                file: rel,
                reason: "unsupported language".to_string(),
            });
            continue;
        };
        let source = match std::fs::read_to_string(&abs) {
            Ok(s) => s,
            Err(e) => {
                report.skipped.push(SkippedSource {
                    file: rel,
                    reason: format!("unreadable: {e}"),
                });
                continue;
            }
        };
        let selected: Vec<&Operator> = operators_for(lang)
            .into_iter()
            .filter(|op| {
                operators
                    .map(|f| f.iter().any(|id| id == op.id))
                    .unwrap_or(true)
            })
            .collect();
        for mutant in mutants_for(&rel, &source, lang, &selected) {
            let dest = out_dir.join(&mutant.rel_path);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
            }
            std::fs::write(&dest, &mutant.content)
                .map_err(|e| format!("cannot write {}: {e}", dest.display()))?;
            report.mutants.push(MutantRecord {
                file: mutant.rel_path.clone(),
                operator: mutant.operator.to_string(),
                analysis: mutant.expectation.analysis.clone(),
                fact: mutant.expectation.fact.clone(),
                contains: mutant.expectation.contains.clone(),
            });
            expectations.push(mutant.expectation);
        }
    }

    report.mutants.sort_by(|a, b| a.file.cmp(&b.file));
    report.manifest = out_dir.join("expect.toml");
    if let Some(parent) = report.manifest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    #[derive(Serialize)]
    struct Manifest<'a> {
        expect: &'a [Expectation],
    }
    let text = toml::to_string(&Manifest {
        expect: &expectations,
    })
    .map_err(|e| format!("cannot serialize expect.toml: {e}"))?;
    std::fs::write(&report.manifest, text)
        .map_err(|e| format!("cannot write {}: {e}", report.manifest.display()))?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_detection() {
        assert_eq!(language_for_path(Path::new("a.rs")), Some(Language::Rust));
        assert_eq!(language_for_path(Path::new("a.py")), Some(Language::Python));
        assert_eq!(language_for_path(Path::new("a.go")), Some(Language::Go));
        assert_eq!(language_for_path(Path::new("a.c")), Some(Language::C));
        assert_eq!(language_for_path(Path::new("a.h")), Some(Language::C));
        assert_eq!(
            language_for_path(Path::new("a.js")),
            Some(Language::JavaScript)
        );
        assert_eq!(language_for_path(Path::new("a.ts")), None);
        assert_eq!(language_for_path(Path::new("a.java")), None);
        assert_eq!(language_for_path(Path::new("Makefile")), None);
    }

    #[test]
    fn operator_matrix_matches_fixture_coverage() {
        let rust = operators_for(Language::Rust);
        assert_eq!(rust.len(), OPERATORS.len());
        assert!(operators_for(Language::Go)
            .iter()
            .all(|op| op.template(Language::Go).is_some()));
        assert!(!operators_for(Language::Go)
            .iter()
            .any(|op| op.id == "uninitialized-use" || op.id == "dead-branch"));
        assert!(!operators_for(Language::JavaScript)
            .iter()
            .any(|op| op.id == "uninitialized-use"));
        assert_eq!(operators_for(Language::JavaScript).len(), 4);
    }

    #[test]
    fn mutants_are_deterministic_and_unique() {
        let ops = operators_for(Language::Rust);
        let a = mutants_for("src/a.rs", "fn f() {}\n", Language::Rust, &ops);
        let b = mutants_for("src/a.rs", "fn f() {}\n", Language::Rust, &ops);
        assert_eq!(a.len(), OPERATORS.len());
        for (x, y) in a.iter().zip(b.iter()) {
            assert_eq!(x.rel_path, y.rel_path);
            assert_eq!(x.content, y.content);
            assert_eq!(x.expectation.contains, y.expectation.contains);
        }
        let names: std::collections::BTreeSet<_> = a.iter().map(|m| m.rel_path.as_str()).collect();
        assert_eq!(names.len(), a.len());
    }

    #[test]
    fn mutant_content_appends_defect_and_expectation_targets_var() {
        let ops: Vec<&Operator> = OPERATORS.iter().collect();
        let m = mutants_for("a.rs", "fn f() {}\n", Language::Rust, &ops)
            .into_iter()
            .find(|m| m.operator == "dead-store")
            .unwrap();
        assert!(m.content.contains("fn f() {}"));
        assert!(m.content.contains("strata-mutate dead-store"));
        assert!(m.content.contains(&m.expectation.contains));
        assert_eq!(m.expectation.file, m.rel_path);
        assert_eq!(m.expectation.analysis, "dead-stores");
        assert_eq!(m.expectation.fact, "dead_store");
        assert!(m.rel_path.starts_with("a.dead-store."));
    }

    #[test]
    fn dead_branch_expectation_targets_function_name() {
        let ops: Vec<&Operator> = OPERATORS.iter().collect();
        let m = mutants_for("a.rs", "fn f() {}\n", Language::Rust, &ops)
            .into_iter()
            .find(|m| m.operator == "dead-branch")
            .unwrap();
        assert!(m.expectation.contains.starts_with("strata_m_dead_branch_"));
        assert!(m
            .content
            .contains(&format!("fn {}(", m.expectation.contains)));
    }

    #[test]
    fn mutate_path_writes_mutants_and_loadable_manifest() {
        let dir = std::env::temp_dir().join(format!("strata-mutate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src = dir.join("in");
        let out = dir.join("out");
        std::fs::create_dir_all(src.join("sub")).unwrap();
        std::fs::write(src.join("sub/a.rs"), "fn f() {}\n").unwrap();
        std::fs::write(src.join("b.txt"), "not source\n").unwrap();

        let report = mutate_path(&src, &out, None).unwrap();
        assert_eq!(report.mutants.len(), OPERATORS.len());
        assert_eq!(report.skipped.len(), 1);
        assert!(report.skipped[0].file.ends_with("b.txt"));
        assert!(out.join("sub/a.dead-store.rs").is_file());
        assert!(out.join("expect.toml").is_file());

        // The generated manifest must round-trip through planted::load.
        let manifest = crate::planted::load(&report.manifest).unwrap();
        assert_eq!(manifest.expect.len(), OPERATORS.len());
        assert!(crate::planted::validate(&manifest, &out).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn operators_filter_selects_subset() {
        let dir = std::env::temp_dir().join(format!("strata-mutate-f-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src = dir.join("in.rs");
        let out = dir.join("out");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&src, "fn f() {}\n").unwrap();
        let report = mutate_path(&src, &out, Some(&["dead-store".to_string()])).unwrap();
        assert_eq!(report.mutants.len(), 1);
        assert_eq!(report.mutants[0].operator, "dead-store");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
