//! Repository scanning: file discovery and language detection.
//!
//! This is the first increment of roadmap item 1.1 (repository and build
//! discovery). It walks a directory tree and classifies files by language
//! based on extension. Build-system parsing is a separate, later increment.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use ignore::Match;
use serde::{Deserialize, Serialize};

/// Programming or file language detected from a file's extension.
///
/// `Unknown` is used for files with no recognized extension; such files are
/// still inventoried so the scan remains complete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    C,
    Cpp,
    Go,
    Java,
    Shell,
    Toml,
    Json,
    Yaml,
    Markdown,
    Html,
    Css,
    Sql,
    Protobuf,
    Unknown,
}

impl Language {
    /// Human-readable name for diagnostics and reports.
    pub fn name(self) -> &'static str {
        match self {
            Language::Rust => "Rust",
            Language::Python => "Python",
            Language::JavaScript => "JavaScript",
            Language::TypeScript => "TypeScript",
            Language::C => "C",
            Language::Cpp => "C++",
            Language::Go => "Go",
            Language::Java => "Java",
            Language::Shell => "Shell",
            Language::Toml => "TOML",
            Language::Json => "JSON",
            Language::Yaml => "YAML",
            Language::Markdown => "Markdown",
            Language::Html => "HTML",
            Language::Css => "CSS",
            Language::Sql => "SQL",
            Language::Protobuf => "Protocol Buffers",
            Language::Unknown => "Unknown",
        }
    }
}

/// Detect a language from a file name or path, using the extension.
///
/// The match is case-insensitive on the final extension. Files without an
/// extension or with an unrecognized extension return `Language::Unknown`.
pub fn detect_language(path: &Path) -> Language {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return Language::Unknown;
    };
    match ext.to_ascii_lowercase().as_str() {
        "rs" => Language::Rust,
        "py" | "pyi" => Language::Python,
        "js" | "jsx" | "mjs" | "cjs" => Language::JavaScript,
        "ts" | "tsx" | "mts" | "cts" => Language::TypeScript,
        "c" | "h" => Language::C,
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => Language::Cpp,
        "go" => Language::Go,
        "java" => Language::Java,
        "sh" | "bash" | "zsh" => Language::Shell,
        "toml" => Language::Toml,
        "json" | "jsonc" => Language::Json,
        "yaml" | "yml" => Language::Yaml,
        "md" | "markdown" => Language::Markdown,
        "html" | "htm" => Language::Html,
        "css" | "scss" | "less" => Language::Css,
        "sql" => Language::Sql,
        "proto" => Language::Protobuf,
        _ => Language::Unknown,
    }
}

/// A single file discovered during a repository scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileEntry {
    /// Path relative to the scanned root, using `/` separators.
    pub path: String,
    /// Absolute path on disk.
    pub absolute_path: PathBuf,
    pub language: Language,
    pub size_bytes: u64,
    /// Whether the file is detected as generated: it either carries a
    /// generated-code marker in its header or matches the configured
    /// `generated_dirs` patterns.
    pub generated: bool,
}

/// Result of scanning a repository root.
#[derive(Debug, Clone, Serialize)]
pub struct Repository {
    pub root: PathBuf,
    pub files: Vec<FileEntry>,
    /// Non-fatal problems encountered during the scan, e.g. nested
    /// `strata.toml` files that failed to parse or carried ignored
    /// settings (see [`crate::config`] nested-config discovery).
    pub warnings: Vec<String>,
}

impl Repository {
    /// Files classified as the given language.
    pub fn files_with_language(&self, language: Language) -> impl Iterator<Item = &FileEntry> {
        self.files.iter().filter(move |f| f.language == language)
    }

    /// Count of files per language, in first-seen order of `Language` variants.
    pub fn language_counts(&self) -> Vec<(Language, usize)> {
        let mut counts: Vec<(Language, usize)> = Vec::new();
        for file in &self.files {
            match counts.iter_mut().find(|(l, _)| *l == file.language) {
                Some((_, n)) => *n += 1,
                None => counts.push((file.language, 1)),
            }
        }
        counts
    }
}

/// Directories skipped during traversal. These are tool/build outputs or VCS
/// internals that are never source inputs.
const SKIP_DIRS: &[&str] = &[".git", "target", "node_modules", ".svn", ".hg"];

/// Maximum directory depth to traverse, guarding against pathological trees.
const MAX_DEPTH: usize = 64;

/// Ignore files honored in each directory, in precedence order (later
/// entries override earlier ones at the same depth).
const IGNORE_FILE_NAMES: &[&str] = &[".gitignore", ".ignore"];

/// Matchers for git's global `core.excludesFile` and
/// `$GIT_DIR/info/exclude`, seeded at the bottom of the ignore chain so
/// per-directory `.gitignore`/`.ignore` files override them (git
/// semantics: global < info/exclude < .gitignore). The global matcher
/// comes from [`Gitignore::global`]; `info/exclude` patterns are
/// relative to the worktree root, matching git.
fn vcs_exclude_matchers(root: &Path) -> Vec<Gitignore> {
    let mut out = Vec::new();
    let (global, _) = Gitignore::global();
    out.push(global);
    if let Some((toplevel, gitdir)) = git_context(root) {
        let info = common_git_dir(&gitdir).join("info").join("exclude");
        if let Ok(text) = fs::read_to_string(&info) {
            let mut builder = GitignoreBuilder::new(&toplevel);
            for line in text.lines() {
                let line = line.trim_end();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                // Malformed lines are skipped, not fatal.
                let _ = builder.add_line(None, line);
            }
            if let Ok(matcher) = builder.build() {
                out.push(matcher);
            }
        }
    }
    out
}

/// The `(worktree root, git dir)` for the repository containing `root`,
/// walking up to the nearest `.git` entry. `.git` may be a directory or
/// a `gitdir: <path>` file (worktrees/submodules). Returns `None` when
/// `root` is not inside a git worktree.
fn git_context(root: &Path) -> Option<(PathBuf, PathBuf)> {
    let mut dir = root;
    loop {
        let dotgit = dir.join(".git");
        if dotgit.is_dir() {
            return Some((dir.to_path_buf(), dotgit));
        }
        if dotgit.is_file() {
            if let Ok(text) = fs::read_to_string(&dotgit) {
                if let Some(rest) = text.trim().strip_prefix("gitdir:") {
                    let p = rest.trim();
                    let resolved = if Path::new(p).is_absolute() {
                        PathBuf::from(p)
                    } else {
                        dir.join(p)
                    };
                    return Some((dir.to_path_buf(), resolved));
                }
            }
            return None;
        }
        dir = dir.parent()?;
    }
}

/// The common git dir for `gitdir`, following the `commondir` pointer
/// used by linked worktrees.
fn common_git_dir(gitdir: &Path) -> PathBuf {
    if let Ok(text) = fs::read_to_string(gitdir.join("commondir")) {
        let rel = text.trim();
        if !rel.is_empty() {
            return gitdir.join(rel);
        }
    }
    gitdir.to_path_buf()
}

/// Load the `.gitignore`/`.ignore` matchers for `dir`, appended to
/// `parent`'s chain. Unreadable or malformed files are skipped — a broken
/// ignore file must not fail the scan.
fn dir_matchers(dir: &Path, parent: &[Gitignore]) -> Vec<Gitignore> {
    let mut matchers = parent.to_vec();
    for name in IGNORE_FILE_NAMES {
        let path = dir.join(name);
        if path.is_file() {
            let (matcher, _) = Gitignore::new(&path);
            matchers.push(matcher);
        }
    }
    matchers
}

/// Whether `path` is ignored by the matcher chain, checked deepest-first
/// so nearer ignore files override shallower ones and `!` whitelists can
/// re-include files (but not files under an ignored directory, which is
/// never descended into — the same rule git applies).
fn ignored_by(matchers: &[Gitignore], path: &Path, is_dir: bool) -> bool {
    for matcher in matchers.iter().rev() {
        match matcher.matched(path, is_dir) {
            Match::Ignore(_) => return true,
            Match::Whitelist(_) => return false,
            Match::None => {}
        }
    }
    false
}

/// Byte markers identifying generated files, searched case-sensitively in
/// the first [`GENERATED_MARKER_BYTES`] of each file.
const GENERATED_MARKERS: &[&str] = &["@generated", "DO NOT EDIT", "AUTOGENERATED"];

/// How much of each file's head is searched for generated markers.
const GENERATED_MARKER_BYTES: usize = 8192;

/// Whether `path`'s header contains a generated-code marker.
fn has_generated_marker(path: &Path) -> bool {
    use std::io::Read;
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    let mut head = Vec::new();
    if file
        .take(GENERATED_MARKER_BYTES as u64)
        .read_to_end(&mut head)
        .is_err()
    {
        return false;
    }
    GENERATED_MARKERS
        .iter()
        .any(|m| head.windows(m.len()).any(|w| w == m.as_bytes()))
}

/// Options controlling which files a scan discovers and how they are
/// tagged.
#[derive(Debug, Clone, Copy)]
pub struct ScanOptions<'a> {
    /// Extra gitignore-style exclusions (typically
    /// [`crate::config::ProjectConfig::matcher`]). Excluded directories are
    /// not descended into, so `!` re-includes cannot resurrect files
    /// beneath them — the same limitation git has.
    pub excludes: Option<&'a Gitignore>,
    /// Whether files detected as generated (header markers or
    /// `generated_dirs` matches) are included in the scan. Defaults to
    /// `true`; set `false` to exclude them entirely.
    pub include_generated: bool,
    /// Gitignore-style matcher marking files as generated (typically
    /// [`crate::config::ProjectConfig::generated_matcher`]). Matches are
    /// tagged, never excluded on their own.
    pub generated_dirs: Option<&'a Gitignore>,
    /// Discover `strata.toml` files inside the scanned tree and apply
    /// their `[scan]` settings to their subtree (see
    /// [`crate::config`] and `docs/decisions/nested-strata-config.md`).
    /// `applied_config` names the config file already represented by
    /// the options above; it is skipped during discovery.
    pub nested_configs: bool,
    /// Path of the `strata.toml` already applied via `excludes`/
    /// `generated_dirs`/`include_generated`, skipped during nested
    /// discovery.
    pub applied_config: Option<&'a Path>,
}

impl Default for ScanOptions<'_> {
    fn default() -> Self {
        Self {
            excludes: None,
            include_generated: true,
            generated_dirs: None,
            nested_configs: false,
            applied_config: None,
        }
    }
}

/// Scan a repository rooted at `root`, returning all regular files found.
///
/// Paths in the result are relative to `root` with `/` separators, sorted
/// lexicographically for deterministic output. Symlinks are not followed.
/// `.gitignore` and `.ignore` files are honored at every level of the
/// tree (deeper files and `.ignore` take precedence; `!` whitelists apply
/// except beneath ignored directories), as are git's global
/// `core.excludesFile` and the enclosing repository's
/// `.git/info/exclude` (both lower precedence than any `.gitignore`).
/// Other ignore files above `root` are not consulted. Returns an error
/// if `root` does not exist or cannot be read.
pub fn scan_repository(root: &Path) -> io::Result<Repository> {
    scan_repository_opts(root, &ScanOptions::default())
}

/// Scan like [`scan_repository`], additionally skipping files and
/// directories matched by `excludes`.
pub fn scan_repository_filtered(
    root: &Path,
    excludes: Option<&Gitignore>,
) -> io::Result<Repository> {
    scan_repository_opts(
        root,
        &ScanOptions {
            excludes,
            ..ScanOptions::default()
        },
    )
}

/// Scan like [`scan_repository_filtered`], with full control over
/// generated-file handling via [`ScanOptions`].
pub fn scan_repository_opts(root: &Path, opts: &ScanOptions<'_>) -> io::Result<Repository> {
    scan_repository_inner(root, opts)
}

/// A nested `strata.toml` discovered during traversal. Frames form a
/// chain via `parent`; matching walks from the innermost frame outward.
struct NestedFrame {
    parent: Option<usize>,
    /// This config's own `scan.extra_excludes` matcher (rooted at the
    /// config file's directory).
    excludes: Gitignore,
    /// This config's own `scan.generated_dirs` matcher.
    generated: Gitignore,
    /// `scan.include_generated` when explicitly set; `None` inherits
    /// from the next frame out (or the invocation-level options).
    include_generated: Option<bool>,
}

/// Iterate a frame chain from innermost to outermost.
fn frame_chain<'a>(
    frames: &'a [NestedFrame],
    mut frame: Option<usize>,
) -> impl Iterator<Item = &'a NestedFrame> + 'a {
    std::iter::from_fn(move || {
        let i = frame?;
        frame = frames[i].parent;
        Some(&frames[i])
    })
}

/// Whether two paths name the same file, tolerating canonicalization
/// differences (discovery canonicalizes; traversal paths derive from a
/// canonical root).
fn same_file_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Resolve the nested-config frame for `dir`: when `dir` contains a
/// `strata.toml` other than the already-applied config, load it and
/// push a [`NestedFrame`]. Returns the innermost frame index applying
/// to `dir`'s subtree (`parent` when nothing new applies). Parse
/// failures and ignored `[analysis]` settings become warnings — a bad
/// nested config never fails the scan.
fn nested_frame(
    dir: &Path,
    parent: Option<usize>,
    applied_config: Option<&Path>,
    frames: &mut Vec<NestedFrame>,
    warnings: &mut Vec<String>,
) -> Option<usize> {
    let candidate = dir.join(crate::config::CONFIG_FILE_NAME);
    if !candidate.is_file() {
        return parent;
    }
    if applied_config.is_some_and(|applied| same_file_path(applied, &candidate)) {
        return parent;
    }
    match crate::config::ProjectConfig::load(&candidate) {
        Ok(cfg) => {
            warnings.extend(
                cfg.warnings
                    .iter()
                    .map(|w| format!("{}: {w}", candidate.display())),
            );
            if cfg.analysis_default_variant.is_some() || cfg.analysis_enabled.is_some() {
                warnings.push(format!(
                    "{}: [analysis] settings are ignored in nested configs",
                    candidate.display()
                ));
            }
            let idx = frames.len();
            frames.push(NestedFrame {
                parent,
                excludes: cfg.matcher().clone(),
                generated: cfg.generated_matcher().clone(),
                include_generated: cfg.include_generated_override(),
            });
            Some(idx)
        }
        Err(e) => {
            warnings.push(format!("ignoring {}: {e}", candidate.display()));
            parent
        }
    }
}

fn scan_repository_inner(root: &Path, opts: &ScanOptions<'_>) -> io::Result<Repository> {
    let root = root.canonicalize()?;
    let mut files = Vec::new();
    let mut warnings = Vec::new();
    // Nested `strata.toml` frames discovered during traversal; each
    // stack entry carries the innermost frame applying to its directory
    // (None = only the invocation-level options apply).
    let mut frames: Vec<NestedFrame> = Vec::new();
    // Each stack entry carries the ignore-matcher chain for its directory:
    // git's global/info-exclude matchers (lowest precedence), then
    // ancestor `.gitignore`/`.ignore` files plus this directory's own.
    let mut stack = vec![(
        root.clone(),
        0usize,
        vcs_exclude_matchers(&root),
        None::<usize>,
    )];

    while let Some((dir, depth, matchers, parent_frame)) = stack.pop() {
        if depth > MAX_DEPTH {
            continue;
        }
        let dir_matchers = dir_matchers(&dir, &matchers);
        let frame = if opts.nested_configs {
            nested_frame(
                &dir,
                parent_frame,
                opts.applied_config,
                &mut frames,
                &mut warnings,
            )
        } else {
            parent_frame
        };
        // `include_generated`: the innermost explicit nested setting
        // wins; otherwise the invocation-level value applies.
        let include_generated = frame_chain(&frames, frame)
            .find_map(|f| f.include_generated)
            .unwrap_or(opts.include_generated);
        let entries = fs::read_dir(&dir)?;
        let mut subdirs = Vec::new();
        for entry in entries {
            let entry = entry?;
            let file_type = entry.file_type()?;
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            let absolute_path = entry.path();
            let is_dir = file_type.is_dir();

            // Project-config exclusions are additive-only: they can exclude
            // but never re-include what ignore files exclude. The
            // invocation-level matcher and every applicable nested config
            // matcher all apply.
            if opts
                .excludes
                .is_some_and(|m| m.matched(&absolute_path, is_dir).is_ignore())
                || frame_chain(&frames, frame)
                    .any(|f| f.excludes.matched(&absolute_path, is_dir).is_ignore())
            {
                continue;
            }
            if ignored_by(&dir_matchers, &absolute_path, is_dir) {
                continue;
            }

            if is_dir {
                if !SKIP_DIRS.contains(&name_str.as_ref()) {
                    subdirs.push((entry.path(), dir_matchers.clone(), frame));
                }
            } else if file_type.is_file() {
                let generated = has_generated_marker(&absolute_path)
                    || opts.generated_dirs.is_some_and(|m| {
                        m.matched_path_or_any_parents(&absolute_path, false)
                            .is_ignore()
                    })
                    || frame_chain(&frames, frame).any(|f| {
                        f.generated
                            .matched_path_or_any_parents(&absolute_path, false)
                            .is_ignore()
                    });
                if generated && !include_generated {
                    continue;
                }
                let relative = absolute_path
                    .strip_prefix(&root)
                    .unwrap_or(&absolute_path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                files.push(FileEntry {
                    language: detect_language(&absolute_path),
                    path: relative,
                    absolute_path,
                    size_bytes,
                    generated,
                });
            }
            // Symlinks and other special file types are ignored.
        }
        // Push in reverse so traversal order is deterministic.
        subdirs.sort_by(|a, b| a.0.cmp(&b.0));
        for (subdir, sub_matchers, sub_frame) in subdirs.into_iter().rev() {
            stack.push((subdir, depth + 1, sub_matchers, sub_frame));
        }
    }

    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Repository {
        root,
        files,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("strata-scan-test-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_common_languages() {
        assert_eq!(detect_language(Path::new("main.rs")), Language::Rust);
        assert_eq!(detect_language(Path::new("app.py")), Language::Python);
        assert_eq!(
            detect_language(Path::new("index.tsx")),
            Language::TypeScript
        );
        assert_eq!(
            detect_language(Path::new("script.jsx")),
            Language::JavaScript
        );
        assert_eq!(detect_language(Path::new("main.go")), Language::Go);
        assert_eq!(detect_language(Path::new("Main.CPP")), Language::Cpp);
        assert_eq!(detect_language(Path::new("Makefile")), Language::Unknown);
        assert_eq!(detect_language(Path::new("data.bin")), Language::Unknown);
    }

    #[test]
    fn scans_files_recursively_and_sorts() {
        let root = temp_dir("recursive");
        fs::create_dir_all(root.join("src/nested")).unwrap();
        fs::write(root.join("b.py"), "x = 1\n").unwrap();
        fs::write(root.join("src/nested/a.rs"), "fn main() {}\n").unwrap();
        fs::write(root.join("src/lib.go"), "package lib\n").unwrap();

        let repo = scan_repository(&root).unwrap();
        let paths: Vec<&str> = repo.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, vec!["b.py", "src/lib.go", "src/nested/a.rs"]);

        assert_eq!(repo.files[0].language, Language::Python);
        assert_eq!(repo.files[2].language, Language::Rust);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn skips_vcs_and_build_dirs() {
        let root = temp_dir("skip");
        fs::create_dir_all(root.join(".git/objects")).unwrap();
        fs::create_dir_all(root.join("target/debug")).unwrap();
        fs::write(root.join(".git/config"), "x").unwrap();
        fs::write(root.join("target/out.rs"), "x").unwrap();
        fs::write(root.join("keep.rs"), "x").unwrap();

        let repo = scan_repository(&root).unwrap();
        assert_eq!(repo.files.len(), 1);
        assert_eq!(repo.files[0].path, "keep.rs");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reports_language_counts() {
        let root = temp_dir("counts");
        fs::write(root.join("a.rs"), "x").unwrap();
        fs::write(root.join("b.rs"), "x").unwrap();
        fs::write(root.join("c.py"), "x").unwrap();

        let repo = scan_repository(&root).unwrap();
        let counts = repo.language_counts();
        assert!(counts.contains(&(Language::Rust, 2)));
        assert!(counts.contains(&(Language::Python, 1)));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn filtered_scan_skips_excluded_paths() {
        use ignore::gitignore::GitignoreBuilder;
        let root = temp_dir("filtered");
        fs::create_dir_all(root.join("vendor/pkg")).unwrap();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("vendor/pkg/lib.rs"), "x").unwrap();
        fs::write(root.join("src/main.rs"), "x").unwrap();

        let mut builder = GitignoreBuilder::new(&root);
        builder.add_line(None, "vendor/").unwrap();
        let excludes = builder.build().unwrap();

        let repo = scan_repository_filtered(&root, Some(&excludes)).unwrap();
        let paths: Vec<&str> = repo.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, vec!["src/main.rs"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn honors_gitignore_and_ignore_files() {
        let root = temp_dir("gitignore");
        fs::create_dir_all(root.join("src/nested")).unwrap();
        fs::create_dir_all(root.join("ignored-dir")).unwrap();
        fs::write(root.join(".gitignore"), "*.log\nignored-dir/\n").unwrap();
        fs::write(root.join(".ignore"), "src/nested/\n").unwrap();
        fs::write(root.join("keep.rs"), "x").unwrap();
        fs::write(root.join("debug.log"), "x").unwrap();
        fs::write(root.join("ignored-dir/x.rs"), "x").unwrap();
        fs::write(root.join("src/nested/deep.rs"), "x").unwrap();
        fs::write(root.join("src/top.rs"), "x").unwrap();

        let repo = scan_repository(&root).unwrap();
        let paths: Vec<&str> = repo.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            vec![".gitignore", ".ignore", "keep.rs", "src/top.rs"]
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn gitignore_whitelist_reincludes_within_same_dir() {
        let root = temp_dir("whitelist");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join(".gitignore"), "*.rs\n!keep.rs\n").unwrap();
        fs::write(root.join("src/drop.rs"), "x").unwrap();
        fs::write(root.join("src/keep.rs"), "x").unwrap();

        let repo = scan_repository(&root).unwrap();
        let paths: Vec<&str> = repo.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, vec![".gitignore", "src/keep.rs"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn tags_files_with_generated_markers() {
        let root = temp_dir("markers");
        fs::write(
            root.join("gen.rs"),
            "// Code generated by protoc. DO NOT EDIT.\nfn x() {}\n",
        )
        .unwrap();
        fs::write(root.join("at.rs"), "// @generated\nfn y() {}\n").unwrap();
        fs::write(root.join("plain.rs"), "fn z() {}\n").unwrap();

        let repo = scan_repository(&root).unwrap();
        let gen = |p: &str| repo.files.iter().find(|f| f.path == p).unwrap().generated;
        assert!(gen("gen.rs"));
        assert!(gen("at.rs"));
        assert!(!gen("plain.rs"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn generated_dirs_tag_and_include_generated_excludes() {
        use ignore::gitignore::GitignoreBuilder;
        let root = temp_dir("gen-dirs");
        fs::create_dir_all(root.join("out")).unwrap();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("out/bindings.rs"), "// @generated\n").unwrap();
        fs::write(root.join("out/plain.rs"), "fn p() {}\n").unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();

        let mut builder = GitignoreBuilder::new(&root);
        builder.add_line(None, "out/").unwrap();
        let generated_dirs = builder.build().unwrap();

        let repo = scan_repository_opts(
            &root,
            &ScanOptions {
                generated_dirs: Some(&generated_dirs),
                ..ScanOptions::default()
            },
        )
        .unwrap();
        let gen = |p: &str| repo.files.iter().find(|f| f.path == p).unwrap().generated;
        assert!(gen("out/bindings.rs"));
        assert!(gen("out/plain.rs"));
        assert!(!gen("src/main.rs"));

        // include_generated = false drops marker files and generated_dirs
        // matches entirely.
        let repo = scan_repository_opts(
            &root,
            &ScanOptions {
                generated_dirs: Some(&generated_dirs),
                include_generated: false,
                ..ScanOptions::default()
            },
        )
        .unwrap();
        let paths: Vec<&str> = repo.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, vec!["src/main.rs"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn honors_git_info_exclude() {
        let root = temp_dir("info-exclude");
        fs::create_dir_all(root.join(".git/info")).unwrap();
        fs::create_dir_all(root.join("build")).unwrap();
        fs::write(root.join(".git/info/exclude"), "*.gen\nbuild/\n").unwrap();
        fs::write(root.join("keep.rs"), "x").unwrap();
        fs::write(root.join("out.gen"), "x").unwrap();
        fs::write(root.join("build/x.rs"), "x").unwrap();

        let repo = scan_repository(&root).unwrap();
        let paths: Vec<&str> = repo.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, vec!["keep.rs"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn gitignore_overrides_info_exclude() {
        let root = temp_dir("info-precedence");
        fs::create_dir_all(root.join(".git/info")).unwrap();
        fs::write(root.join(".git/info/exclude"), "*.gen\n").unwrap();
        fs::write(root.join(".gitignore"), "*.gen\n!keep.gen\n").unwrap();
        fs::write(root.join("keep.gen"), "x").unwrap();
        fs::write(root.join("drop.gen"), "x").unwrap();

        let repo = scan_repository(&root).unwrap();
        let paths: Vec<&str> = repo.files.iter().map(|f| f.path.as_str()).collect();
        // .gitignore (higher precedence) excludes both, then re-includes
        // keep.gen; info/exclude is never consulted for keep.gen.
        assert_eq!(paths, vec![".gitignore", "keep.gen"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn errors_on_missing_root() {
        let missing = std::env::temp_dir().join("strata-scan-test-does-not-exist");
        assert!(scan_repository(&missing).is_err());
    }

    /// Scan `root` driven by the `strata.toml` at `config_dir` (usually
    /// `root` itself), enabling nested-config discovery.
    fn scan_with_config(root: &Path, config_dir: &Path) -> Repository {
        let cfg = crate::config::ProjectConfig::load(&config_dir.join("strata.toml")).unwrap();
        let opts = cfg.scan_options();
        scan_repository_opts(root, &opts).unwrap()
    }

    fn paths(repo: &Repository) -> Vec<&str> {
        repo.files.iter().map(|f| f.path.as_str()).collect()
    }

    #[test]
    fn nested_config_extra_excludes_apply_to_subtree() {
        let root = temp_dir("nested-excludes");
        fs::create_dir_all(root.join("sub/deep")).unwrap();
        fs::write(
            root.join("strata.toml"),
            "schema_version = 1\n[scan]\nextra_excludes = [\"root_only.txt\"]\n",
        )
        .unwrap();
        fs::write(
            root.join("sub/strata.toml"),
            "schema_version = 1\n[scan]\nextra_excludes = [\"deep\"]\n",
        )
        .unwrap();
        fs::write(root.join("keep.rs"), "x").unwrap();
        fs::write(root.join("root_only.txt"), "x").unwrap();
        fs::write(root.join("sub/keep.rs"), "x").unwrap();
        fs::write(root.join("sub/deep/dropped.rs"), "x").unwrap();
        fs::create_dir_all(root.join("other/deep")).unwrap();
        fs::write(root.join("other/deep/kept.rs"), "x").unwrap();

        let repo = scan_with_config(&root, &root);
        assert_eq!(
            paths(&repo),
            vec![
                "keep.rs",
                "other/deep/kept.rs",
                "strata.toml",
                "sub/keep.rs",
                "sub/strata.toml"
            ]
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn nested_config_cannot_reinclude() {
        let root = temp_dir("nested-no-reinclude");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(
            root.join("strata.toml"),
            "schema_version = 1\n[scan]\nextra_excludes = [\"*.log\"]\n",
        )
        .unwrap();
        // A nested `!` whitelist cannot resurrect what the root excluded.
        fs::write(
            root.join("sub/strata.toml"),
            "schema_version = 1\n[scan]\nextra_excludes = [\"!keep.log\"]\n",
        )
        .unwrap();
        fs::write(root.join("sub/keep.log"), "x").unwrap();
        fs::write(root.join("sub/other.log"), "x").unwrap();
        fs::write(root.join("keep.rs"), "x").unwrap();

        let repo = scan_with_config(&root, &root);
        assert_eq!(
            paths(&repo),
            vec!["keep.rs", "strata.toml", "sub/strata.toml"]
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn nested_include_generated_nearest_explicit_wins() {
        let root = temp_dir("nested-include-generated");
        fs::create_dir_all(root.join("sub")).unwrap();
        // Root excludes generated files; the nested config re-includes
        // them for its subtree only.
        fs::write(
            root.join("strata.toml"),
            "schema_version = 1\n[scan]\ninclude_generated = false\n",
        )
        .unwrap();
        fs::write(
            root.join("sub/strata.toml"),
            "schema_version = 1\n[scan]\ninclude_generated = true\n",
        )
        .unwrap();
        fs::write(root.join("gen_root.rs"), "// @generated\nfn a() {}\n").unwrap();
        fs::write(root.join("sub/gen_sub.rs"), "// @generated\nfn b() {}\n").unwrap();
        fs::write(root.join("sub/keep.rs"), "fn c() {}\n").unwrap();

        let repo = scan_with_config(&root, &root);
        assert_eq!(
            paths(&repo),
            vec![
                "strata.toml",
                "sub/gen_sub.rs",
                "sub/keep.rs",
                "sub/strata.toml"
            ]
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn nested_generated_dirs_union() {
        let root = temp_dir("nested-generated-dirs");
        fs::create_dir_all(root.join("sub/out")).unwrap();
        fs::write(
            root.join("strata.toml"),
            "schema_version = 1\n[scan]\ngenerated_dirs = [\"rootgen/**\"]\n",
        )
        .unwrap();
        fs::write(
            root.join("sub/strata.toml"),
            "schema_version = 1\n[scan]\ngenerated_dirs = [\"out/**\"]\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("rootgen")).unwrap();
        fs::write(root.join("rootgen/a.rs"), "fn a() {}\n").unwrap();
        fs::write(root.join("sub/out/b.rs"), "fn b() {}\n").unwrap();
        fs::write(root.join("sub/keep.rs"), "fn c() {}\n").unwrap();

        let repo = scan_with_config(&root, &root);
        // Both files are tagged generated (rootgen via root config,
        // sub/out via nested config); include_generated defaults to true
        // so both remain in the scan.
        let generated: Vec<&str> = repo
            .files
            .iter()
            .filter(|f| f.generated)
            .map(|f| f.path.as_str())
            .collect();
        assert_eq!(generated, vec!["rootgen/a.rs", "sub/out/b.rs"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn malformed_nested_config_warns_and_scan_continues() {
        let root = temp_dir("nested-malformed");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("strata.toml"), "schema_version = 1\n").unwrap();
        fs::write(root.join("sub/strata.toml"), "this is not [ valid toml\n").unwrap();
        fs::write(root.join("sub/keep.rs"), "x").unwrap();

        let repo = scan_with_config(&root, &root);
        assert_eq!(
            paths(&repo),
            vec!["strata.toml", "sub/keep.rs", "sub/strata.toml"]
        );
        assert_eq!(repo.warnings.len(), 1);
        assert!(repo.warnings[0].contains("sub/strata.toml"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn nested_analysis_settings_warn_ignored() {
        let root = temp_dir("nested-analysis");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("strata.toml"), "schema_version = 1\n").unwrap();
        fs::write(
            root.join("sub/strata.toml"),
            "schema_version = 1\n[analysis]\nenabled = [\"versions\"]\n",
        )
        .unwrap();
        fs::write(root.join("sub/keep.rs"), "x").unwrap();

        let repo = scan_with_config(&root, &root);
        assert_eq!(
            paths(&repo),
            vec!["strata.toml", "sub/keep.rs", "sub/strata.toml"]
        );
        assert!(repo
            .warnings
            .iter()
            .any(|w| w.contains("[analysis]") && w.contains("ignored")));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn flat_scan_ignores_nested_configs() {
        let root = temp_dir("nested-flat");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(
            root.join("sub/strata.toml"),
            "schema_version = 1\n[scan]\nextra_excludes = [\"*.log\"]\n",
        )
        .unwrap();
        fs::write(root.join("sub/drop.log"), "x").unwrap();

        // Without a project config driving the scan, nested configs are
        // not discovered.
        let repo = scan_repository(&root).unwrap();
        assert_eq!(paths(&repo), vec!["sub/drop.log", "sub/strata.toml"]);
        fs::remove_dir_all(&root).unwrap();
    }
}
