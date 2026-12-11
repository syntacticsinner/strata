//! Gradle `build.gradle`/`build.gradle.kts` build-model parsing
//! (roadmap item 2.4).
//!
//! Parses the documented subset of a Gradle Groovy-Kotlin DSL build
//! script into a [`GradleModel`]: the `plugins {}` block (and
//! `apply plugin:` / Kotlin `alias(...)` forms), `group`/`version`
//! assignments, the `dependencies {}` block (string and map
//! notations, nested `constraints`/`platforms` recorded but their
//! contents classified the same way), `repositories {}` entries,
//! the `java {}` toolchain/source-compatibility fields, `sourceSets`
//! source directories, and declared task names.
//!
//! # Documented subset and approximations
//!
//! - Line-oriented scanning with brace tracking and string/comment
//!   awareness; it is **not** a Groovy parser. Constructs outside the
//!   modeled forms (custom DSL methods, `ext` blocks, `afterEvaluate`,
//!   Kotlin scope functions other than the modeled blocks) are
//!   ignored rather than errors.
//! - Dependency notations: `'group:name:version[:classifier][@ext]'`
//!   strings (single or double quotes, parentheses optional) and the
//!   map form `conf group: 'g', name: 'n', version: 'v'` (plus
//!   `classifier`, `ext`, `transitive`, `because` keys). Version
//!   catalogs (`libs.foo.bar`) and `platform(...)`/`enforcedPlatform(...)`
//!   wrappers record the wrapper text as the notation with empty
//!   coordinates.
//! - `dependencies` entries inside nested sub-blocks (`constraints`,
//!   `testFixtures`, custom configurations blocks) are recorded with
//!   their configuration name; there is no constraint-vs-dependency
//!   distinction.
//! - `plugins {}` entries: `id 'x'` / `id("x")` with optional
//!   `version 'v'` / `apply false`. Kotlin DSL `alias(libs.plugins.x)`
//!   records the catalog reference verbatim.
//! - `java {}`: `toolchain.languageVersion`, `sourceCompatibility`,
//!   and `targetCompatibility` values (numbers or strings).
//! - `sourceSets`: one level of `sourceSets { <name> { <kind> {
//!   srcDirs 'dir' } } }` nesting; `srcDirs` values are recorded
//!   verbatim (multiple dirs comma-separated).
//! - Tasks: `task name {`, `task name(type: ...)`, `tasks.register('n')`,
//!   `tasks.create('n')` names only — configuration closures are not
//!   interpreted.
//! - `settings.gradle` (`include`, `rootProject.name`) is a different
//!   file and is not parsed by this module; pass `build.gradle` or
//!   `build.gradle.kts`.
//! - `.gradle.kts` files are accepted; Kotlin-only syntax outside the
//!   shared forms may be skipped silently.

use serde::Serialize;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A plugin applied via `plugins {}` or `apply plugin:`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GradlePlugin {
    /// Plugin id (`java`, `application`, `org.jetbrains.kotlin.jvm`,
    /// or a `libs.plugins.*` catalog reference verbatim).
    pub id: String,
    pub version: Option<String>,
    /// `apply false` — plugin is on the classpath but not applied.
    pub apply: bool,
    /// Whether it came from `apply plugin: 'x'` rather than `plugins {}`.
    pub legacy_apply: bool,
}

/// Coarse classification of a dependency's configuration name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum GradleDepKind {
    /// `api`, `implementation`, `compile`, `runtime`, `compileOnlyApi`?
    /// No — compileOnly maps to Other. Normal compile/runtime deps.
    Normal,
    /// `testImplementation`, `testCompile`, `testRuntime`, etc.
    Test,
    /// `annotationProcessor`, `kapt`, `ksp` and buildscript classpath.
    Build,
    /// Anything else (`compileOnly`, `runtimeOnly`, custom
    /// configurations, constraints) — the configuration name is kept
    /// verbatim on the dependency.
    Other,
}

impl GradleDepKind {
    pub fn name(self) -> &'static str {
        match self {
            GradleDepKind::Normal => "normal",
            GradleDepKind::Test => "test",
            GradleDepKind::Build => "build",
            GradleDepKind::Other => "other",
        }
    }
}

/// How a [`GradleDependency`] was notated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum GradleNotation {
    /// `'group:name:version'` string form.
    String,
    /// `group: 'g', name: 'n', version: 'v'` map form.
    Map,
    /// `libs.*` catalog reference or `platform(...)` wrapper —
    /// coordinates not statically known.
    Opaque,
}

/// A single dependency entry from `dependencies {}`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GradleDependency {
    /// Configuration name verbatim (`implementation`, `testApi`, ...).
    pub configuration: String,
    pub kind: GradleDepKind,
    pub group: String,
    pub name: String,
    pub version: Option<String>,
    pub classifier: Option<String>,
    /// `ext`/`type` attribute (`jar`, `aar`, `test-fixtures`, ...).
    pub ext: Option<String>,
    /// `transitive = false` / `transitive: false`, when present.
    pub transitive: Option<bool>,
    /// The full notation text, verbatim.
    pub notation: String,
    pub notation_kind: GradleNotation,
}

/// A `sourceSets` entry: name + kind (`java`, `resources`, `groovy`,
/// `kotlin`) + recorded source directories.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GradleSourceDir {
    pub source_set: String,
    /// `java`, `resources`, `groovy`, `kotlin`, or the literal block
    /// name when unrecognized.
    pub kind: String,
    /// `srcDirs` values, verbatim.
    pub dirs: Vec<String>,
}

/// Parsed Gradle build script.
#[derive(Debug, Clone, Default, Serialize)]
pub struct GradleModel {
    /// The script file that was parsed.
    pub manifest: PathBuf,
    /// True for `.gradle.kts` inputs.
    pub kotlin_dsl: bool,
    pub group: Option<String>,
    pub version: Option<String>,
    /// `archivesBaseName` / `base.archivesName` assignment, when present.
    pub archives_name: Option<String>,
    /// `java { toolchain.languageVersion }` or
    /// `sourceCompatibility`/`targetCompatibility`, rendered.
    pub java_version: Option<String>,
    pub plugins: Vec<GradlePlugin>,
    /// `apply plugin: 'x'` entries (also mirrored into `plugins` with
    /// `legacy_apply: true`).
    pub apply_plugins: Vec<String>,
    /// Repository descriptions (`mavenCentral`, `google`, `maven { url
    /// '...' }` → the URL or name).
    pub repositories: Vec<String>,
    pub dependencies: Vec<GradleDependency>,
    pub source_dirs: Vec<GradleSourceDir>,
    /// Declared task names (`task foo`, `tasks.register('foo')`).
    pub tasks: Vec<String>,
}

impl GradleModel {
    /// Dependencies of one kind.
    pub fn dependencies_of(&self, kind: GradleDepKind) -> impl Iterator<Item = &GradleDependency> {
        self.dependencies.iter().filter(move |d| d.kind == kind)
    }
}

/// Parse a `build.gradle` or `build.gradle.kts` file.
pub fn parse_gradle(path: &Path) -> io::Result<GradleModel> {
    let text = fs::read_to_string(path)?;
    let kotlin_dsl = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with(".kts"));
    Ok(build_model(path, kotlin_dsl, &text))
}

// ---------------------------------------------------------------------------
// Scanning
// ---------------------------------------------------------------------------

/// Strip `//` line comments and `/* */` block comments while
/// respecting single/double-quoted strings.
fn strip_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                out.push(c);
                if c == '\\' {
                    if let Some(n) = chars.next() {
                        out.push(n);
                    }
                } else if c == q {
                    quote = None;
                }
            }
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    out.push(c);
                }
                '/' if chars.peek() == Some(&'/') => {
                    chars.next();
                    for c2 in chars.by_ref() {
                        if c2 == '\n' {
                            out.push('\n');
                            break;
                        }
                    }
                }
                '/' if chars.peek() == Some(&'*') => {
                    chars.next();
                    let mut prev = '\0';
                    for c2 in chars.by_ref() {
                        if prev == '*' && c2 == '/' {
                            break;
                        }
                        prev = c2;
                        if c2 == '\n' {
                            out.push('\n');
                        }
                    }
                }
                _ => out.push(c),
            },
        }
    }
    out
}

/// Find the `}` matching the `{` at byte offset `open` (which must
/// point at `{`), respecting strings and comments (already stripped).
fn match_brace(src: &str, open: usize) -> Option<usize> {
    let bytes = src.as_bytes();
    let mut depth = 0i32;
    let mut quote: Option<u8> = None;
    let mut i = open;
    while i < bytes.len() {
        let c = bytes[i];
        match quote {
            Some(q) => {
                if c == b'\\' {
                    i += 1;
                } else if c == q {
                    quote = None;
                }
            }
            None => match c {
                b'\'' | b'"' => quote = Some(c),
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            },
        }
        i += 1;
    }
    None
}

/// Extract top-level `name { ... }` / `name(...) { ... }` blocks with
/// their inner text. Only blocks whose header appears at paren/brace
/// depth 0 of `src` are returned.
fn top_blocks(src: &str, names: &[&str]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let c = bytes[i];
        match quote {
            Some(q) => {
                if c == b'\\' {
                    i += 1;
                } else if c == q {
                    quote = None;
                }
            }
            None => match c {
                b'\'' | b'"' => quote = Some(c),
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth -= 1,
                b'{' if depth == 0 => {
                    // Look back for the header name on this line.
                    let line_start = src[..i].rfind('\n').map(|p| p + 1).unwrap_or(0);
                    let header = src[line_start..i].trim();
                    let name = header_name(header);
                    let mut consumed = false;
                    if names.contains(&name) {
                        if let Some(close) = match_brace(src, i) {
                            out.push((name.to_string(), src[i + 1..close].to_string()));
                            i = close;
                            consumed = true;
                        }
                    }
                    if !consumed {
                        depth += 1;
                    }
                }
                b'}' => depth -= 1,
                _ => {}
            },
        }
        i += 1;
    }
    out
}

/// The construct name in a block header line: `plugins`, `java`,
/// `tasks.register('x') {` → `tasks`, etc. Returns the leading
/// identifier or dotted path's first segment.
fn header_name(header: &str) -> &str {
    let h = header.trim_end_matches('{').trim();
    // Strip leading modifiers/keywords noise; take up to first
    // whitespace, `(`, `=`, `:` or `.`-path's last meaningful token.
    let token = h
        .split(|c: char| c.is_whitespace() || c == '(' || c == '=' || c == ':')
        .next()
        .unwrap_or("");
    // `tasks.register` → `tasks`; `sourceSets` stays.
    token.split('.').next().unwrap_or(token)
}

/// Split a block body into top-level statements: segments separated
/// by newlines at brace/paren depth 0 (a segment may span lines when
/// brackets are open).
fn statements(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut cur = String::new();
    for c in body.chars() {
        match quote {
            Some(q) => {
                cur.push(c);
                if c == q {
                    quote = None;
                }
            }
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    cur.push(c);
                }
                '(' | '[' | '{' => {
                    depth += 1;
                    cur.push(c);
                }
                ')' | ']' | '}' => {
                    depth -= 1;
                    cur.push(c);
                }
                '\n' if depth <= 0 => {
                    let t = cur.trim();
                    if !t.is_empty() {
                        out.push(t.to_string());
                    }
                    cur.clear();
                }
                _ => cur.push(c),
            },
        }
    }
    let t = cur.trim();
    if !t.is_empty() {
        out.push(t.to_string());
    }
    out
}

/// Extract the first quoted string in `text`.
fn first_string(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'\'' || c == b'"' {
            let quote = c;
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() {
                if bytes[j] == b'\\' {
                    j += 1;
                } else if bytes[j] == quote {
                    return Some(text[start..j].to_string());
                }
                j += 1;
            }
            return None;
        }
        i += 1;
    }
    None
}

/// Extract all quoted strings in `text`.
fn all_strings(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'\'' || c == b'"' {
            let quote = c;
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() {
                if bytes[j] == b'\\' {
                    j += 1;
                } else if bytes[j] == quote {
                    out.push(text[start..j].to_string());
                    i = j;
                    break;
                }
                j += 1;
            }
        }
        i += 1;
    }
    out
}

/// Classify a configuration name into a [`GradleDepKind`].
fn dep_kind(configuration: &str) -> GradleDepKind {
    let c = configuration.to_lowercase();
    if c.contains("test") {
        GradleDepKind::Test
    } else if c.contains("annotationprocessor")
        || c == "kapt"
        || c == "ksp"
        || c.contains("buildscript")
    {
        GradleDepKind::Build
    } else if matches!(
        c.as_str(),
        "api" | "implementation" | "compile" | "runtime" | "compileonlyapi" | "default"
    ) {
        GradleDepKind::Normal
    } else {
        GradleDepKind::Other
    }
}

/// `(group, name, version, classifier, ext)` parsed from a GAV string.
type GavParts = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// Parse a `'group:name:version[:classifier][@ext]'` coordinate
/// string.
fn parse_gav(spec: &str) -> Option<GavParts> {
    let (coords, ext) = match spec.split_once('@') {
        Some((c, e)) => (c, Some(e.to_string())),
        None => (spec, None),
    };
    let parts: Vec<&str> = coords.split(':').collect();
    if parts.len() < 2 || parts[0].is_empty() || parts[1].is_empty() {
        return None;
    }
    let group = parts[0].to_string();
    let name = parts[1].to_string();
    let version = parts
        .get(2)
        .filter(|v| !v.is_empty())
        .map(|v| v.to_string());
    let classifier = parts
        .get(3)
        .filter(|v| !v.is_empty())
        .map(|v| v.to_string());
    Some((group, name, version, classifier, ext))
}

/// Parse one dependency statement (`implementation 'g:a:v'`,
/// `testImplementation("g:a:v")`, `implementation group: 'g', ...`).
fn parse_dependency_stmt(stmt: &str) -> Option<GradleDependency> {
    let stmt = stmt.trim().trim_end_matches(';').trim();
    if stmt.is_empty() {
        return None;
    }
    // Configuration name: leading identifier before whitespace or '('.
    let conf_end = stmt
        .find(|c: char| c.is_whitespace() || c == '(')
        .unwrap_or(stmt.len());
    let configuration = stmt[..conf_end].trim().to_string();
    if configuration.is_empty()
        || configuration.starts_with("//")
        || !configuration
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-' || c == '.')
    {
        return None;
    }
    let rest = stmt[conf_end..].trim();
    let rest = rest
        .strip_prefix('(')
        .and_then(|r| r.strip_suffix(')'))
        .unwrap_or(rest)
        .trim();

    // Map form: `group: 'g', name: 'n', version: 'v'`.
    if rest.contains("group:") || rest.contains("name:") {
        let mut group = None;
        let mut name = None;
        let mut version = None;
        let mut classifier = None;
        let mut ext = None;
        let mut transitive = None;
        // Split on commas outside quotes/parens.
        for part in split_top_commas(rest) {
            if let Some((k, v)) = part.split_once(':') {
                let key = k.trim();
                let val = first_string(v).or_else(|| {
                    let t = v.trim();
                    let bare = t == "true"
                        || t == "false"
                        || (t
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_alphanumeric() || c == '_')
                            && !t.contains(' '));
                    bare.then(|| t.to_string())
                });
                match key {
                    "group" => group = val,
                    "name" => name = val,
                    "version" => version = val,
                    "classifier" => classifier = val,
                    "ext" | "type" => ext = val,
                    "transitive" => transitive = val.map(|v| v == "true"),
                    _ => {}
                }
            }
        }
        return Some(GradleDependency {
            kind: dep_kind(&configuration),
            configuration,
            group: group.unwrap_or_default(),
            name: name.unwrap_or_default(),
            version,
            classifier,
            ext,
            transitive,
            notation: stmt.to_string(),
            notation_kind: GradleNotation::Map,
        });
    }

    // `platform(...)` / `enforcedPlatform(...)` / `libs.*` opaque forms.
    if rest.contains("platform(") || rest.contains("enforcedPlatform(") || rest.contains("libs.") {
        return Some(GradleDependency {
            kind: dep_kind(&configuration),
            configuration,
            group: String::new(),
            name: String::new(),
            version: None,
            classifier: None,
            ext: None,
            transitive: None,
            notation: stmt.to_string(),
            notation_kind: GradleNotation::Opaque,
        });
    }

    // String notation: first quoted string is the spec.
    if let Some(spec) = first_string(rest) {
        if let Some((group, name, version, classifier, ext)) = parse_gav(&spec) {
            return Some(GradleDependency {
                kind: dep_kind(&configuration),
                configuration,
                group,
                name,
                version,
                classifier,
                ext,
                transitive: None,
                notation: stmt.to_string(),
                notation_kind: GradleNotation::String,
            });
        }
    }
    None
}

/// Split `text` on commas at paren/bracket depth 0 outside quotes.
fn split_top_commas(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut cur = String::new();
    for c in text.chars() {
        match quote {
            Some(q) => {
                cur.push(c);
                if c == q {
                    quote = None;
                }
            }
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    cur.push(c);
                }
                '(' | '[' | '{' => {
                    depth += 1;
                    cur.push(c);
                }
                ')' | ']' | '}' => {
                    depth -= 1;
                    cur.push(c);
                }
                ',' if depth <= 0 => {
                    out.push(cur.trim().to_string());
                    cur.clear();
                }
                _ => cur.push(c),
            },
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

fn build_model(path: &Path, kotlin_dsl: bool, src: &str) -> GradleModel {
    let src = strip_comments(src);
    let mut model = GradleModel {
        manifest: path.to_path_buf(),
        kotlin_dsl,
        ..Default::default()
    };

    // Top-level scalar assignments: `group = 'x'`, `version = 'x'`,
    // `archivesBaseName = 'x'`. Only outside any block (depth 0).
    for stmt in top_level_statements(&src) {
        if let Some((lhs, rhs)) = stmt.split_once('=') {
            let key = lhs.trim();
            if let Some(val) = first_string(rhs) {
                match key {
                    "group" => model.group = Some(val),
                    "version" => model.version = Some(val),
                    "archivesBaseName" | "archivesName" | "base.archivesName" => {
                        model.archives_name = Some(val)
                    }
                    _ => {}
                }
            }
        }
    }

    // `apply plugin: 'x'` lines anywhere at depth 0.
    for stmt in top_level_statements(&src) {
        if let Some(rest) = stmt.strip_prefix("apply") {
            if rest.trim_start().starts_with("plugin") {
                if let Some(id) = first_string(rest) {
                    model.apply_plugins.push(id.clone());
                    model.plugins.push(GradlePlugin {
                        id,
                        version: None,
                        apply: true,
                        legacy_apply: true,
                    });
                }
            }
        }
    }

    // Named top-level blocks.
    for (kind, body) in top_blocks(
        &src,
        &[
            "plugins",
            "dependencies",
            "repositories",
            "java",
            "sourceSets",
            "buildscript",
        ],
    ) {
        match kind.as_str() {
            "plugins" => parse_plugins_block(&body, &mut model),
            "dependencies" => parse_dependencies_block(&body, &mut model),
            "repositories" => parse_repositories_block(&body, &mut model),
            "java" => parse_java_block(&body, &mut model),
            "sourceSets" => parse_source_sets(&body, &mut model),
            "buildscript" => {
                // `buildscript { dependencies { classpath 'g:a:v' } }`
                for (_, sub) in top_blocks(&body, &["dependencies"]) {
                    parse_dependencies_block(&sub, &mut model);
                }
            }
            _ => {}
        }
    }

    // Task declarations at depth 0.
    for stmt in top_level_statements(&src) {
        let s = stmt.trim();
        if let Some(rest) = s.strip_prefix("task ") {
            // `task foo {` / `task foo(type: X)` / `task('foo')`
            let name = rest
                .split(|c: char| c.is_whitespace() || c == '(' || c == '{')
                .next()
                .unwrap_or("")
                .trim_matches(|c| c == '\'' || c == '"')
                .to_string();
            if !name.is_empty() && name != "(" {
                model.tasks.push(name);
            }
        } else if let Some(rest) = s.strip_prefix("tasks.") {
            if rest.starts_with("register")
                || rest.starts_with("create")
                || rest.starts_with("named")
            {
                if let Some(name) = first_string(rest) {
                    model.tasks.push(name);
                }
            }
        }
    }

    model.tasks.sort();
    model.tasks.dedup();
    model
}

/// Statements at brace/paren depth 0 of the whole script (used for
/// scalar assignments, `apply plugin:`, and task declarations).
fn top_level_statements(src: &str) -> Vec<String> {
    // Reuse `statements` on the whole source: it splits on newlines at
    // depth <= 0, which for top-level code is exactly depth 0. Block
    // bodies contribute their inner lines too — acceptable since the
    // consumers match specific prefixes (`task `, `apply `, `group =`).
    statements(src)
}

fn parse_plugins_block(body: &str, model: &mut GradleModel) {
    for stmt in statements(body) {
        let s = stmt.trim().trim_end_matches(';').trim();
        if s.is_empty() {
            continue;
        }
        // `id 'java'` / `id("java")` / `id 'java' version '1.8'` /
        // `id 'java' apply false` / Kotlin `alias(libs.plugins.x)`.
        if let Some(rest) = s.strip_prefix("id") {
            let rest = rest.trim_start();
            let rest = rest
                .strip_prefix('(')
                .and_then(|r| r.strip_suffix(')'))
                .unwrap_or(rest)
                .trim();
            if let Some(id) = first_string(rest) {
                let version = all_strings(rest).get(1).cloned();
                let apply = !rest.contains("apply false") && !rest.contains("apply: false");
                model.plugins.push(GradlePlugin {
                    id,
                    version,
                    apply,
                    legacy_apply: false,
                });
                continue;
            }
        }
        if let Some(rest) = s.strip_prefix("alias") {
            // `alias(libs.plugins.x)` — catalog reference, usually
            // unquoted in Kotlin DSL.
            let inner = rest
                .trim()
                .trim_start_matches('(')
                .trim_end_matches(')')
                .trim();
            let id = inner
                .split(|c: char| c.is_whitespace() || c == ')')
                .next()
                .unwrap_or("")
                .trim_matches(|c| c == '\'' || c == '"');
            if !id.is_empty() {
                model.plugins.push(GradlePlugin {
                    id: id.to_string(),
                    version: None,
                    apply: true,
                    legacy_apply: false,
                });
            }
            continue;
        }
        // Kotlin DSL bare plugin: `java`, `application`, `alias = ...`?
        // A bare identifier line inside plugins{} in .kts is a plugin.
        if model.kotlin_dsl
            && !s.contains('=')
            && s.chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '-' || c == '.')
        {
            model.plugins.push(GradlePlugin {
                id: s.to_string(),
                version: None,
                apply: true,
                legacy_apply: false,
            });
        }
    }
}

fn parse_dependencies_block(body: &str, model: &mut GradleModel) {
    // Dependencies are direct children of the block; nested
    // sub-blocks (constraints { }, platforms) get scanned one level
    // deep with their entries recorded under the same configuration
    // parsing (the nested conf name still applies).
    for stmt in statements(body) {
        let s = stmt.trim();
        if s.is_empty() {
            continue;
        }
        // A nested block header like `constraints {` won't appear in
        // `statements` output as a unit (the brace content is inline
        // at depth>0 and stays attached to following lines only if
        // unbalanced) — `statements` splits at depth<=0 newlines, so
        // `constraints {` alone on a line yields a segment ending in
        // `{`? No: `{` increments depth so the newline inside isn't a
        // split point; the whole `constraints { ... }` becomes one
        // segment. Detect and recurse.
        if s.ends_with('{') || s.contains("{") {
            if let Some(open) = s.find('{') {
                let header = s[..open].trim();
                if !header.is_empty()
                    && header
                        .chars()
                        .all(|c| c.is_alphanumeric() || c == '_' || c == '-' || c == '.')
                {
                    // Recurse into the nested block text if braces
                    // balance within the segment.
                    if let Some(close) = match_brace(s, open) {
                        let inner = &s[open + 1..close];
                        // Nested entries keep their own configuration
                        // names; constraints entries are still deps.
                        for sub in statements(inner) {
                            if let Some(dep) = parse_dependency_stmt(&sub) {
                                model.dependencies.push(dep);
                            }
                        }
                        continue;
                    }
                }
            }
        }
        if let Some(dep) = parse_dependency_stmt(s) {
            model.dependencies.push(dep);
        }
    }
}

fn parse_repositories_block(body: &str, model: &mut GradleModel) {
    for stmt in statements(body) {
        let s = stmt.trim();
        if s.is_empty() {
            continue;
        }
        if s.starts_with("mavenCentral") {
            model.repositories.push("mavenCentral".to_string());
        } else if s.starts_with("google") {
            model.repositories.push("google".to_string());
        } else if s.starts_with("gradlePluginPortal") {
            model.repositories.push("gradlePluginPortal".to_string());
        } else if s.starts_with("ivy") {
            model.repositories.push("ivy".to_string());
        } else if s.starts_with("maven") || s.starts_with("maven {") {
            // `maven { url '...' }` or `maven(url: '...')` — may span
            // the whole segment including braces.
            if let Some(open) = s.find('{') {
                if let Some(close) = match_brace(s, open) {
                    let inner = &s[open + 1..close];
                    let url = inner
                        .split("url")
                        .nth(1)
                        .and_then(first_string)
                        .or_else(|| first_string(inner));
                    model
                        .repositories
                        .push(url.unwrap_or_else(|| "maven".to_string()));
                    continue;
                }
            }
            if let Some(url) = first_string(s) {
                model.repositories.push(url);
            } else {
                model.repositories.push("maven".to_string());
            }
        } else if let Some(name) = first_string(s) {
            model.repositories.push(name);
        }
    }
}

fn parse_java_block(body: &str, model: &mut GradleModel) {
    for stmt in statements(body) {
        let s = stmt.trim();
        if s.is_empty() {
            continue;
        }
        // `toolchain { languageVersion = JavaLanguageVersion.of(17) }`
        // arrives as one segment (braces keep it together).
        if s.starts_with("toolchain") {
            if let Some(open) = s.find('{') {
                if let Some(close) = match_brace(s, open) {
                    let inner = &s[open + 1..close];
                    for sub in statements(inner) {
                        if let Some((lhs, rhs)) = sub.split_once('=') {
                            if lhs.trim() == "languageVersion" {
                                // `JavaLanguageVersion.of(17)` or `17`
                                let t = rhs.trim();
                                let v = match t.find('(') {
                                    Some(open) => {
                                        t[open + 1..].trim_end_matches(')').trim().to_string()
                                    }
                                    None => t.trim_matches(|c| c == '\'' || c == '"').to_string(),
                                };
                                if !v.is_empty() {
                                    model.java_version = Some(v);
                                }
                            }
                        }
                    }
                }
            }
            continue;
        }
        if let Some((lhs, rhs)) = s.split_once('=') {
            let key = lhs.trim();
            if matches!(key, "sourceCompatibility" | "targetCompatibility") {
                if let Some(v) = first_string(rhs).or_else(|| {
                    let t = rhs.trim().trim_end_matches(';').trim();
                    if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || c == '.') {
                        Some(t.to_string())
                    } else {
                        None
                    }
                }) {
                    model.java_version = Some(v);
                }
            }
        }
    }
}

fn parse_source_sets(body: &str, model: &mut GradleModel) {
    // `sourceSets { main { java { srcDirs 'a', 'b' } } }` — nested
    // two levels. Split top-level segments: each `<name> { ... }`.
    let mut i = 0usize;
    let bytes = body.as_bytes();
    let mut quote: Option<u8> = None;
    // Find `<name> {` headers at depth 0.
    let mut depth = 0i32;
    while i < bytes.len() {
        let c = bytes[i];
        match quote {
            Some(q) => {
                if c == b'\\' {
                    i += 1;
                } else if c == q {
                    quote = None;
                }
            }
            None => match c {
                b'\'' | b'"' => quote = Some(c),
                b'{' if depth == 0 => {
                    let line_start = body[..i].rfind('\n').map(|p| p + 1).unwrap_or(0);
                    // Header may start earlier on the same segment;
                    // take text since last newline or '{'/'}'.
                    let seg_start = body[..i]
                        .rfind(['\n', '{', '}'])
                        .map(|p| p + 1)
                        .unwrap_or(line_start);
                    let header = body[seg_start..i].trim();
                    let name = header
                        .split(|c: char| c.is_whitespace() || c == '(' || c == '=')
                        .next()
                        .unwrap_or("")
                        .to_string();
                    if let Some(close) = match_brace(body, i) {
                        if !name.is_empty() {
                            parse_source_set_body(&name, &body[i + 1..close], model);
                        }
                        i = close;
                    }
                    depth += 1;
                }
                b'}' => depth -= 1,
                _ => {}
            },
        }
        i += 1;
    }
}

/// Parse one source set's body: `<kind> { srcDirs 'a', 'b' }` blocks.
fn parse_source_set_body(name: &str, body: &str, model: &mut GradleModel) {
    for stmt in statements(body) {
        let s = stmt.trim();
        if s.is_empty() {
            continue;
        }
        // `<kind> { ... }` segment.
        if let Some(open) = s.find('{') {
            let kind = s[..open]
                .trim()
                .split(|c: char| c.is_whitespace() || c == '(')
                .next()
                .unwrap_or("")
                .to_string();
            if let Some(close) = match_brace(s, open) {
                let inner = &s[open + 1..close];
                let mut dirs = Vec::new();
                for sub in statements(inner) {
                    if let Some(rest) = sub.strip_prefix("srcDirs") {
                        dirs.extend(all_strings(rest));
                    } else if sub.contains("srcDir") {
                        // `srcDir 'x'` singular or `srcDirs = [...]`
                        dirs.extend(all_strings(&sub));
                    }
                }
                if !dirs.is_empty() && !kind.is_empty() {
                    model.source_dirs.push(GradleSourceDir {
                        source_set: name.to_string(),
                        kind,
                        dirs,
                    });
                }
                continue;
            }
        }
        // Bare `srcDirs 'x'` directly under the source set.
        if s.starts_with("srcDirs") || s.starts_with("srcDir") {
            let dirs: Vec<String> = all_strings(s);
            if !dirs.is_empty() {
                model.source_dirs.push(GradleSourceDir {
                    source_set: name.to_string(),
                    kind: "resources".to_string(),
                    dirs,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD_GRADLE: &str = r#"plugins {
    id 'java'
    id 'application' version '8.5'
    id("org.jetbrains.kotlin.jvm") version "1.9.0" apply false
}

group = 'com.example'
version = '1.2.3'
archivesBaseName = 'demo'

repositories {
    mavenCentral()
    google()
    maven { url 'https://repo.example.com/maven2' }
}

dependencies {
    implementation 'com.google.guava:guava:33.0.0-jre'
    api("org.apache.commons:commons-lang3:3.14.0")
    testImplementation 'junit:junit:4.13.2'
    testRuntimeOnly 'org.hamcrest:hamcrest-core:1.3'
    compileOnly 'org.projectlombok:lombok:1.18.30'
    annotationProcessor 'org.projectlombok:lombok:1.18.30'
    implementation platform('org.junit:junit-bom:5.10.0')
    implementation libs.netty.core
    constraints {
        implementation 'com.example:lib:1.0'
    }
    implementation group: 'org.x', name: 'y', version: '2.0', classifier: 'tests', ext: 'jar', transitive: false
}

java {
    toolchain {
        languageVersion = JavaLanguageVersion.of(17)
    }
}

sourceSets {
    main {
        java {
            srcDirs 'src/main/java', 'src/main/generated'
        }
    }
}

task buildDocs {
    // comment
}
tasks.register('shadowJar')
apply plugin: 'jacoco'
"#;

    #[test]
    fn parses_plugins_and_scalars() {
        let m = parse_gradle_str("build.gradle", BUILD_GRADLE);
        assert_eq!(m.group.as_deref(), Some("com.example"));
        assert_eq!(m.version.as_deref(), Some("1.2.3"));
        assert_eq!(m.archives_name.as_deref(), Some("demo"));
        let java = m.plugins.iter().find(|p| p.id == "java").unwrap();
        assert_eq!(java.version, None);
        assert!(java.apply);
        let app = m.plugins.iter().find(|p| p.id == "application").unwrap();
        assert_eq!(app.version.as_deref(), Some("8.5"));
        let kotlin = m
            .plugins
            .iter()
            .find(|p| p.id == "org.jetbrains.kotlin.jvm")
            .unwrap();
        assert!(!kotlin.apply);
        assert!(m.apply_plugins.contains(&"jacoco".to_string()));
    }

    #[test]
    fn parses_dependencies() {
        let m = parse_gradle_str("build.gradle", BUILD_GRADLE);
        let guava = m.dependencies.iter().find(|d| d.name == "guava").unwrap();
        assert_eq!(guava.group, "com.google.guava");
        assert_eq!(guava.version.as_deref(), Some("33.0.0-jre"));
        assert_eq!(guava.configuration, "implementation");
        assert_eq!(guava.kind, GradleDepKind::Normal);
        let junit = m.dependencies.iter().find(|d| d.name == "junit").unwrap();
        assert_eq!(junit.kind, GradleDepKind::Test);
        let lombok = m
            .dependencies
            .iter()
            .find(|d| d.name == "lombok" && d.configuration == "annotationProcessor")
            .unwrap();
        assert_eq!(lombok.kind, GradleDepKind::Build);
        // platform(...) is opaque.
        assert!(m
            .dependencies
            .iter()
            .any(|d| d.notation_kind == GradleNotation::Opaque));
        // libs.* catalog ref is opaque.
        assert!(m
            .dependencies
            .iter()
            .any(|d| d.notation.contains("libs.netty.core")));
        // constraints nested block recorded.
        assert!(m
            .dependencies
            .iter()
            .any(|d| d.group == "com.example" && d.name == "lib"));
        // map notation.
        let map = m
            .dependencies
            .iter()
            .find(|d| d.notation_kind == GradleNotation::Map)
            .unwrap();
        assert_eq!(map.group, "org.x");
        assert_eq!(map.classifier.as_deref(), Some("tests"));
        assert_eq!(map.ext.as_deref(), Some("jar"));
        assert_eq!(map.transitive, Some(false));
    }

    #[test]
    fn parses_repos_java_sourcesets_tasks() {
        let m = parse_gradle_str("build.gradle", BUILD_GRADLE);
        assert!(m.repositories.contains(&"mavenCentral".to_string()));
        assert!(m
            .repositories
            .iter()
            .any(|r| r.contains("repo.example.com")));
        assert_eq!(m.java_version.as_deref(), Some("17"));
        assert!(m
            .source_dirs
            .iter()
            .any(|s| s.source_set == "main" && s.dirs.len() == 2));
        assert!(m.tasks.contains(&"buildDocs".to_string()));
        assert!(m.tasks.contains(&"shadowJar".to_string()));
    }

    #[test]
    fn kotlin_dsl_minimal() {
        let src = "plugins {\n    java\n    alias(libs.plugins.application)\n}\ndependencies {\n    implementation(\"g:a:1.0\")\n}\n";
        let m = parse_gradle_str("build.gradle.kts", src);
        assert!(m.kotlin_dsl);
        assert!(m.plugins.iter().any(|p| p.id == "java"));
        assert!(m.plugins.iter().any(|p| p.id == "libs.plugins.application"));
        assert!(m.dependencies.iter().any(|d| d.name == "a"));
    }

    fn parse_gradle_str(name: &str, src: &str) -> GradleModel {
        build_model(Path::new(name), name.ends_with(".kts"), src)
    }
}
