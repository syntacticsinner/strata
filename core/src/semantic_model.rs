//! Canonical "language semantic model" schema.
//!
//! This is the semantic fabric's *Language semantic model* row
//! (`docs/decisions/no-universal-ir.md`, `docs/architecture/representations.md`):
//! the typed, language-agnostic record of what a file declares — symbols,
//! imports, call sites, and comments — that every frontend lowers its parse
//! into. Frontends keep language-specific detail in their own types; anything
//! two frontends both compute belongs here so cross-language consumers
//! (concepts, diff, fact store, future analyses) never see per-frontend
//! shapes.
//!
//! [`SemanticFile`] is the per-file aggregate: one call to a frontend's
//! `semantic_model()` produces the canonical view of a source file,
//! including derived documentation (`file_doc`, `symbol_docs`) so consumers
//! do not reimplement per-language doc-comment heuristics.
//!
//! # Documented subset
//!
//! - `Import` normalizes `import`/`from`-style declarations across
//!   languages: `module` is the path as written, `names` the imported
//!   members, `level` the leading-dot count for relative imports
//!   (Python), `wildcard` the star/glob form, and `alias` a whole-path
//!   binding rename. Rust `use` trees are expanded to single paths and
//!   lowered as `from <prefix> import <last segment>` — crate-root imports
//!   have an empty `module`. Per-language extras (e.g. Python's dotted
//!   `import a.b` binding rules) stay in the project-resolution layer.
//! - `symbol_docs` attaches the contiguous comment block immediately above
//!   each symbol, matching the heuristic the CLI previously applied.
//!   `file_doc` collects all doc comments in the file; Python additionally
//!   prepends the module docstring (computed by the frontend).
//! - `Symbol::container` carries the syntactic enclosing scope qualifier
//!   (`::`-joined, matching `FunctionCalls::container`) so consumers can
//!   build qualified entity names (`Container::name`) without re-walking
//!   the tree. It is populated only where the frontend identifies the
//!   container syntactically; project-layer resolution may refine it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::scan::Language;

/// A source position: zero-based row/column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub row: usize,
    pub column: usize,
}

/// A half-open source range `[start, end)` in bytes and rows/columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextRange {
    pub start_byte: usize,
    pub end_byte: usize,
    pub start_row: usize,
    pub start_col: usize,
    pub end_row: usize,
    pub end_col: usize,
}

/// Kind of a declared symbol, generalized across languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolKind {
    Function,
    Struct,
    Enum,
    Union,
    Trait,
    Impl,
    Module,
    Class,
    Use,
    Const,
    Static,
    TypeAlias,
    Macro,
    Variable,
    /// Enum/union variant declaration (X12 prerequisite slice —
    /// produced by the Rust frontend for `enum_variant` nodes, by the
    /// C++/Java frontends for `enumerator`/`enum_constant` nodes, and by
    /// the Python frontend for `Enum` member assignments; container
    /// carries the enum's qualified name).
    Variant,
}

impl SymbolKind {
    pub fn name(self) -> &'static str {
        match self {
            SymbolKind::Function => "function",
            SymbolKind::Struct => "struct",
            SymbolKind::Enum => "enum",
            SymbolKind::Union => "union",
            SymbolKind::Trait => "trait",
            SymbolKind::Impl => "impl",
            SymbolKind::Module => "module",
            SymbolKind::Class => "class",
            SymbolKind::Use => "use",
            SymbolKind::Const => "const",
            SymbolKind::Static => "static",
            SymbolKind::TypeAlias => "type",
            SymbolKind::Macro => "macro",
            SymbolKind::Variable => "variable",
            SymbolKind::Variant => "variant",
        }
    }
}

/// A symbol declaration found in a source file (Tier 2 output).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
    pub range: TextRange,
    /// Kind-specific detail (impl self type, use path, etc.).
    pub detail: String,
    /// Enclosing scope qualifier as written (`Class` for a method,
    /// `Class::Inner` for a nested class member, `Type` for an impl
    /// method, `mod` for an inline-module item), `None`/`Some("")` for
    /// file-scope symbols. `::`-joined, matching
    /// [`FunctionCalls::container`]. Populated only where the frontend
    /// can identify the container syntactically; cross-file resolution
    /// stays in the project layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    /// Semantic signature: normalized parameter/return type text for
    /// functions, declared type text for variables/constants/type aliases
    /// when the frontend records it, empty when unknown. Whitespace is
    /// collapsed so it is stable across formatting changes.
    pub signature: String,
    /// Syntactic attributes/decorators/annotations attached to the
    /// declaration, normalized to their written text with whitespace
    /// collapsed (`test`, `cfg(test)`, `derive(Debug, Clone)`,
    /// `pytest.mark.skip`, `org.junit.Test`). Populated only where the
    /// frontend identifies them syntactically; the Rust frontend also
    /// records test-context gates (`#[cfg(test)]`-family attributes)
    /// inherited from enclosing scopes, since the item only exists
    /// under that configuration. Empty for languages without an
    /// attribute syntax.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<String>,
    /// Effective visibility normalized to a canonical vocabulary
    /// (capability X19 first slice), `None` when the language has no
    /// visibility concept for the symbol or the frontend does not
    /// model it. Canonical values:
    ///
    /// - `"public"` — reachable from outside the defining
    ///   module/crate/package (Rust `pub`, Java `public`, Go exported
    ///   (capitalized) names, JS/TS `export`, C/C++ `extern`-linkage
    ///   declarations are *not* recorded — see below).
    /// - `"protected"` — visible to subclasses/implementors (Java,
    ///   C++, TS class members).
    /// - `"package"` — visible within the immediate package/module
    ///   (Java package-private, Go unexported names).
    /// - `"restricted"` — visible within a bounded non-package scope
    ///   (Rust `pub(crate)`/`pub(super)`/`pub(in path)`).
    /// - `"private"` — scoped-private (Rust/Java/C++/TS private
    ///   members, Python `_`-prefixed names, C/C++ `static`
    ///   file-local linkage).
    ///
    /// Deliberately *not* recorded: C/C++ default extern linkage,
    /// Python non-underscore module members, and non-exported JS/TS
    /// declarations — all are importable/linkable/global by default
    /// (or ambiguous between script and module scope), so recording
    /// `"public"`/`"private"` would mislead consumers; treat `None`
    /// as "no visibility signal", not "private".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
}

impl Symbol {
    /// The qualified entity name: `Container::name` when `container` is
    /// set, else `name`. Suitable for [`crate::entity::EntityKey`]
    /// construction — the same `entity_name` convention the project
    /// call-graph layers use.
    pub fn qualified_name(&self) -> String {
        match &self.container {
            Some(c) if !c.is_empty() => format!("{c}::{}", self.name),
            _ => self.name.clone(),
        }
    }
}

/// Whether a normalized [`Symbol::attributes`] entry marks its
/// declaration as test/benchmark code — the shared test-recognition
/// vocabulary used by `deadcode` entry-point roots and `testimpact`
/// coverage roots (capability X16).
///
/// Recognized forms:
///
/// - Bare attribute/annotation names whose final path segment is a
///   test marker: `test` (Rust `#[test]`, `tokio::test`), `bench`,
///   `Test`/`ParameterizedTest`/`RepeatedTest`/`TestFactory` (JUnit
///   annotations, qualified or not).
/// - Rust `cfg(...)` predicates that *require* test context:
///   `cfg(test)` and `cfg(all(..., test, ...))` conjuncts. `cfg(any(...))`
///   and `cfg(not(test))` do not qualify — the item is not test-only.
/// - `cfg_attr(G, a1, ..., an)` applied attributes — each applied
///   segment is checked recursively, so `cfg_attr(feature = "x",
///   cfg(test))` and `cfg_attr(test, tokio::test)` qualify. The gate
///   `G` itself is ignored: applied attributes are treated as active
///   in every stored variant (variant-scoped gate evaluation is not
///   modeled here).
pub fn is_test_marker_attribute(attribute: &str) -> bool {
    let attr = attribute.trim();
    if let Some(applied) = cfg_attr_applied_attributes(attr) {
        return applied.iter().any(|a| is_test_marker_attribute(a));
    }
    if let Some(inner) = attr.strip_prefix("cfg(").and_then(|s| s.strip_suffix(')')) {
        return cfg_predicate_requires_test(inner.trim());
    }
    test_marker_leaf(attr)
}

/// Whether a normalized [`Symbol::attributes`] entry is a *direct*
/// test marker — a test annotation (`#[test]`, `@Test`, ...) or a
/// `cfg_attr`-applied marker — rather than a `cfg(...)` test-context
/// gate. Gates mark test-only *code* (helpers, fixtures, gated
/// modules); only direct markers identify a test when path/name
/// heuristics miss, so `deadcode`/`testimpact` attribute-root scans
/// use this stricter form to avoid listing cfg-gated helpers as
/// tests (audit observation, 2026-12-19 batch audit).
pub fn is_direct_test_marker_attribute(attribute: &str) -> bool {
    let attr = attribute.trim();
    if attr.starts_with("cfg(") {
        return false;
    }
    if let Some(applied) = cfg_attr_applied_attributes(attr) {
        return applied.iter().any(|a| is_direct_test_marker_attribute(a));
    }
    test_marker_leaf(attr)
}

/// The applied-attribute segments of a `cfg_attr(G, a1, ..., an)`
/// attribute — everything after the first top-level comma — or
/// `None` when `attribute` is not a `cfg_attr(...)` form. A bare
/// `cfg_attr(G)` yields an empty list.
fn cfg_attr_applied_attributes(attribute: &str) -> Option<Vec<String>> {
    let attr = attribute.trim();
    let inner = attr
        .strip_prefix("cfg_attr(")
        .and_then(|s| s.strip_suffix(')'))?;
    let mut segments = split_top_level_commas(inner);
    if segments.is_empty() {
        return Some(Vec::new());
    }
    segments.remove(0); // the guard predicate
    Some(segments)
}

/// Whether the attribute's head names a test marker: bare attribute/
/// annotation names whose final path segment is `test`, `bench`, or a
/// JUnit-style test annotation (`Test`/`ParameterizedTest`/...).
fn test_marker_leaf(attr: &str) -> bool {
    let head = attr.split(['(', ' ']).next().unwrap_or(attr);
    let leaf = head.rsplit(['.', ':', '>']).next().unwrap_or(head).trim();
    matches!(
        leaf,
        "test"
            | "Test"
            | "bench"
            | "Benchmark"
            | "ParameterizedTest"
            | "RepeatedTest"
            | "TestFactory"
    )
}

/// Whether a `cfg(...)` predicate inner expression requires test
/// context: exactly `test`, or an `all(...)` conjunction with a
/// (possibly nested-`all`) `test` conjunct. `any(...)`/`not(...)`
/// operands never make the item test-only.
fn cfg_predicate_requires_test(inner: &str) -> bool {
    let inner = inner.trim();
    inner == "test"
        || (inner.starts_with("all(")
            && inner.ends_with(')')
            && cfg_all_requires_test(&inner[4..inner.len() - 1]))
}

/// Whether an `all(...)` argument list contains a conjunct that
/// requires test context — `test` itself or a nested `all(...)` that
/// does. Other conjuncts (`unix`, `feature = "x"`, `any(...)`,
/// `not(test)`) neither require nor forbid test context.
fn cfg_all_requires_test(args: &str) -> bool {
    split_top_level_commas(args).iter().any(|seg| {
        let seg = seg.trim();
        seg == "test"
            || (seg.starts_with("all(")
                && seg.ends_with(')')
                && cfg_all_requires_test(&seg[4..seg.len() - 1]))
    })
}

/// Whether a normalized [`Symbol::attributes`] entry suppresses a
/// Strata finding — the source-level counterpart of `strata.toml`
/// `[[suppress]]` (capability X18 attribute-suppression slice;
/// `docs/decisions/attribute-level-suppressions.md`).
///
/// Recognized forms:
///
/// - Rust `allow(<lints>)`/`expect(<lints>)` — comma-separated lint
///   names; a finding is suppressed when any listed lint names the
///   finding's rule (see [`suppression_lints_for_rule`]). `warn`/
///   `deny`/`forbid` do not suppress.
/// - Java `@SuppressWarnings("...")` — the annotation's string values
///   (single or `{...}` array-initializer form) are matched against
///   the rule's Java suppression vocabulary (case-insensitive).
/// - C/C++ bare attribute names — `[[maybe_unused]]`,
///   `[[gnu::maybe_unused]]`, `__attribute__((unused))` as recorded by
///   `frontends::c::c_attributes`.
///
/// `cfg_attr`-wrapped suppressions and module/impl-level attribute
/// inheritance are not modeled — only attributes recorded directly on
/// the symbol count.
pub fn suppresses_finding(attribute: &str, rule_id: &str) -> bool {
    let attr = attribute.trim();
    if let Some(inner) = attr
        .strip_prefix("allow(")
        .or_else(|| attr.strip_prefix("expect("))
        .and_then(|s| s.strip_suffix(')'))
    {
        let lints = suppression_lints_for_rule(rule_id);
        return split_top_level_commas(inner)
            .iter()
            .any(|lint| lints.contains(&lint.trim()));
    }
    let head = attr.split(['(', ' ']).next().unwrap_or(attr);
    let leaf = head.rsplit(['.', ':', '>']).next().unwrap_or(head).trim();
    if leaf == "SuppressWarnings" {
        if let Some(inner) = attr
            .strip_prefix(head)
            .and_then(|s| s.trim_start().strip_prefix('('))
            .and_then(|s| s.strip_suffix(')'))
        {
            // Java's multi-value form is an array initializer —
            // `{"a", "b"}` — whose commas sit inside braces; unwrap it
            // so each quoted value splits as its own segment.
            let inner = inner
                .trim()
                .strip_prefix('{')
                .and_then(|s| s.strip_suffix('}'))
                .map(str::trim)
                .unwrap_or(inner);
            let values = suppression_values_for_rule(rule_id);
            return split_top_level_commas(inner).iter().any(|value| {
                let value = value.trim().trim_matches('"').trim();
                values.iter().any(|v| value.eq_ignore_ascii_case(v))
            });
        }
    }
    // C/C++ attribute spellings: `[[maybe_unused]]`,
    // `[[gnu::maybe_unused]]`, `__attribute__((unused))` — recorded as
    // bare attribute names by `c_attributes`.
    let head = attr.split(['(', ' ']).next().unwrap_or(attr).trim();
    suppression_bare_attributes_for_rule(rule_id).contains(&head)
}

/// The lint names a `#[allow]`/`#[expect]` argument suppresses for a
/// Strata finding `rule_id` (Rust vocabulary). Extend as new finding
/// rules gain source-level suppression mappings.
fn suppression_lints_for_rule(rule_id: &str) -> &'static [&'static str] {
    match rule_id {
        // `dead_code` is rustc's lint; `unused`/`unused_functions` are
        // the lint groups that contain it.
        "deadcode.unreachable-function" => &["dead_code", "unused", "unused_functions"],
        _ => &[],
    }
}

/// The `@SuppressWarnings` string values that suppress a Strata
/// finding `rule_id` (Java vocabulary, matched case-insensitively).
fn suppression_values_for_rule(rule_id: &str) -> &'static [&'static str] {
    match rule_id {
        "deadcode.unreachable-function" => &["unused"],
        _ => &[],
    }
}

/// Bare C/C++ attribute names that suppress a Strata finding
/// `rule_id` — `[[maybe_unused]]`, `[[gnu::maybe_unused]]`, and
/// `__attribute__((unused))` spellings as recorded by
/// `frontends::c::c_attributes`.
fn suppression_bare_attributes_for_rule(rule_id: &str) -> &'static [&'static str] {
    match rule_id {
        "deadcode.unreachable-function" => {
            &["maybe_unused", "unused", "gnu::maybe_unused", "gnu::unused"]
        }
        _ => &[],
    }
}

/// Split on commas not nested inside parens/brackets/braces or string
/// literals (mirrors the Rust frontend's `split_top_level_commas`).
fn split_top_level_commas(input: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escaped = false;
    let mut start = 0;
    for (i, c) in input.char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(input[start..i].to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(input[start..].to_string());
    parts
}

/// How a call's callee was written at the call site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Callee {
    /// `name(...)`, `a::b::name(...)`, or `a.b.c(...)` — a path or plain
    /// identifier.
    Path(String),
    /// `recv.name(...)` — a field/method call.
    Method { receiver: String, name: String },
}

/// One call expression found inside a function body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallSite {
    pub callee: Callee,
    /// Source range of the whole call expression.
    pub range: TextRange,
}

/// Calls found within one function (free function, method, or nested
/// function).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionCalls {
    /// Function name as written (not qualified by class/impl type).
    pub name: String,
    /// Enclosing scope qualifier as written (`Class` for a method,
    /// `Class::method` for a nested function), `None` for free functions.
    /// Rust leaves this `None`; impl-method qualification is computed by
    /// the call-graph builder instead.
    pub container: Option<String>,
    /// Range of the function definition node.
    pub range: TextRange,
    pub calls: Vec<CallSite>,
}

/// A comment extracted from source (Tier 1 output).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    pub range: TextRange,
    /// Raw comment text including the comment marker(s).
    pub text: String,
}

/// One imported member in an [`Import`]'s `names` list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedName {
    /// Name as written at the import site.
    pub name: String,
    /// Bound name when renamed (`as`), `None` when bound as `name`.
    pub alias: Option<String>,
}

/// A normalized import/include declaration, language-agnostic.
///
/// See the module docs for the cross-language normalization rules. `level`
/// is nonzero only for relative imports (Python leading dots); `alias` is a
/// whole-path binding rename (`import a.b as x`, Go `f "path"`); `names`
/// carries `from`/`use {..}` member imports; `wildcard` marks star/glob
/// forms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Import {
    /// Module/package path as written (`a.b`, `example.com/mod/pkg`,
    /// `crate::x`). Empty for relative imports with no module part
    /// (`from . import x`).
    pub module: String,
    /// Whole-path binding rename, when written.
    pub alias: Option<String>,
    /// Imported member names for `from`-style declarations.
    pub names: Vec<ImportedName>,
    /// Leading-dot count for relative imports (0 = absolute).
    pub level: usize,
    /// Star/glob import (`from a import *`, `use a::*`).
    pub wildcard: bool,
    /// Source range of the declaration (or binding, for multi-name
    /// statements).
    pub range: TextRange,
}

/// The role a name occurrence plays relative to declarations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceKind {
    /// A call target (`name(...)`, `recv.name(...)`, `a::b::name(...)`).
    Call,
    /// An import/include target (module path or `from`-style member
    /// module). Member-level detail stays in [`Import::names`].
    Import,
}

/// A non-declaration name occurrence: a use of a name declared
/// elsewhere. Declarations live in [`SemanticFile::symbols`] and
/// [`SemanticFile::imports`]; references are derived from `calls` and
/// `imports` via [`SemanticFile::references`] so the two views cannot
/// diverge. Resolution to concrete entities is a project-layer concern
/// (see `CallEdge::candidates` for unresolved call targets).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reference {
    /// What kind of occurrence this is.
    pub kind: ReferenceKind,
    /// The referent as written (`io::stdin`, `crate::format`, module
    /// path, ...).
    pub text: String,
    /// Source range of the occurrence (call expression or import
    /// declaration).
    pub range: TextRange,
}

/// Current schema version for serialized [`SemanticFile`] payloads.
///
/// Bump when the serialized shape changes in a way consumers must detect.
/// Payloads written before versioning existed deserialize with
/// `schema_version == 0` (unspecified). Version 2 added `diagnostics`;
/// version 3 added `Diagnostic::rule_id`; version 4 added
/// `SymbolKind::Variant` (Rust enum-variant symbols, X12 prerequisite);
/// version 5 extended variant extraction across languages (X12);
/// version 6 added `Symbol::attributes` (capability X16 test-marker
/// slice); version 7 added `Symbol::visibility` (capability X19
/// first slice).
pub const SEMANTIC_SCHEMA_VERSION: u32 = 7;

/// The canonical per-file semantic model produced by a frontend's
/// `semantic_model()`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticFile {
    /// Schema version of the serialized model; `0` when deserialized from
    /// a payload written before versioning existed.
    #[serde(default)]
    pub schema_version: u32,
    /// Language of the parsed file.
    pub language: Language,
    /// Symbol declarations in source order.
    pub symbols: Vec<Symbol>,
    /// Import declarations in source order.
    pub imports: Vec<Import>,
    /// Call expressions grouped by enclosing function.
    pub calls: Vec<FunctionCalls>,
    /// Comments (doc and non-doc) in source order.
    pub comments: Vec<Comment>,
    /// Documentation text for the file/module entity: doc comments plus,
    /// for Python, the module docstring. Empty when none.
    pub file_doc: String,
    /// Documentation attached to each entry of `symbols`, aligned by
    /// index; `None` when the symbol has no doc block.
    pub symbol_docs: Vec<Option<String>>,
    /// Namespaced, language-specific extension payloads (roadmap
    /// 2A/A4). Keys follow `"<language>.<name>"` (e.g.
    /// `"rust.parse_error"`, `"python.decorators"`); values are opaque
    /// JSON owned by the producing frontend. Consumers must ignore
    /// namespaces they do not recognize. Additive: payloads written
    /// before this field existed deserialize with an empty map.
    #[serde(default)]
    pub extensions: BTreeMap<String, serde_json::Value>,
    /// Structured diagnostics produced while lowering this file
    /// (parse errors, missing tokens, unsupported constructs — see
    /// [`crate::diagnostics`]). Empty for clean parses. Additive:
    /// payloads written before this field existed deserialize empty.
    #[serde(default)]
    pub diagnostics: Vec<crate::diagnostics::Diagnostic>,
}

impl Default for SemanticFile {
    fn default() -> Self {
        SemanticFile {
            schema_version: SEMANTIC_SCHEMA_VERSION,
            language: Language::Unknown,
            symbols: Vec::new(),
            imports: Vec::new(),
            calls: Vec::new(),
            comments: Vec::new(),
            file_doc: String::new(),
            symbol_docs: Vec::new(),
            extensions: BTreeMap::new(),
            diagnostics: Vec::new(),
        }
    }
}

impl SemanticFile {
    /// An empty model for `language`, for files a frontend cannot parse.
    pub fn empty(language: Language) -> Self {
        SemanticFile {
            language,
            ..SemanticFile::default()
        }
    }

    /// All non-declaration name occurrences in the file, in source
    /// order: call targets from [`SemanticFile::calls`] and module
    /// targets from [`SemanticFile::imports`]. This is the
    /// declaration-vs-reference distinction of the semantic contract —
    /// `symbols`/`imports` declare, `references()` uses.
    pub fn references(&self) -> Vec<Reference> {
        let mut out = Vec::new();
        for fc in &self.calls {
            for site in &fc.calls {
                let text = match &site.callee {
                    Callee::Path(p) => p.clone(),
                    Callee::Method { receiver, name } => format!("{receiver}.{name}"),
                };
                out.push(Reference {
                    kind: ReferenceKind::Call,
                    text,
                    range: site.range,
                });
            }
        }
        for import in &self.imports {
            let text = if import.module.is_empty() {
                import
                    .names
                    .iter()
                    .map(|n| n.name.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            } else {
                import.module.clone()
            };
            out.push(Reference {
                kind: ReferenceKind::Import,
                text,
                range: import.range,
            });
        }
        out.sort_by_key(|r| (r.range.start_row, r.range.start_col));
        out
    }
}

/// Strip leading comment markers for readable evidence text.
pub fn strip_comment_markers(text: &str) -> String {
    text.trim()
        .trim_start_matches(['#', '/', '!'])
        .trim()
        .to_string()
}

/// Documentation text for a whole-file entity: every comment accepted by
/// `is_doc`, stripped and joined with newlines.
pub fn file_doc_text(comments: &[Comment], is_doc: impl Fn(&str) -> bool) -> String {
    comments
        .iter()
        .filter(|c| is_doc(&c.text))
        .map(|c| strip_comment_markers(&c.text))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Documentation attached to each symbol: the contiguous block of comments
/// immediately above the symbol's start, stripped and joined. Any comment
/// kind counts (matching the heuristic previously applied by the CLI);
/// language-specific doc filtering applies to `file_doc` instead.
///
/// Returns one entry per symbol, aligned by index; `None` when no doc
/// block is attached.
pub fn attached_docs(symbols: &[Symbol], comments: &[Comment]) -> Vec<Option<String>> {
    symbols
        .iter()
        .map(|sym| attached_doc(sym, comments))
        .collect()
}

/// The contiguous comment block immediately above `sym`, if any.
fn attached_doc(sym: &Symbol, comments: &[Comment]) -> Option<String> {
    let start_row = sym.range.start_row;
    let mut selected: Vec<&Comment> = Vec::new();
    // Walk upward collecting contiguous comment lines directly above.
    let mut expected_end = start_row;
    let mut candidates: Vec<&Comment> = comments
        .iter()
        .filter(|c| c.range.end_row < start_row)
        .collect();
    candidates.sort_by_key(|c| c.range.end_row);
    for c in candidates.iter().rev() {
        // A comment contributes if it ends on the line just above the
        // current block (allowing the symbol's own line as the anchor).
        if c.range.end_row + 1 == expected_end {
            selected.push(c);
            expected_end = c.range.start_row;
        } else if c.range.end_row + 1 > expected_end {
            // Comment ends inside/below the expected window; skip.
            continue;
        } else {
            break;
        }
    }
    if selected.is_empty() {
        return None;
    }
    selected.reverse();
    Some(
        selected
            .iter()
            .map(|c| strip_comment_markers(&c.text))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range() -> TextRange {
        TextRange {
            start_byte: 0,
            end_byte: 0,
            start_row: 0,
            start_col: 0,
            end_row: 0,
            end_col: 0,
        }
    }

    fn comment(end_row: usize, start_row: usize, text: &str) -> Comment {
        Comment {
            range: TextRange {
                start_row,
                end_row,
                ..range()
            },
            text: text.to_string(),
        }
    }

    fn symbol(start_row: usize) -> Symbol {
        Symbol {
            attributes: Vec::new(),
            visibility: None,
            name: "f".to_string(),
            kind: SymbolKind::Function,
            range: TextRange {
                start_row,
                ..range()
            },
            detail: String::new(),
            container: None,
            signature: String::new(),
        }
    }

    #[test]
    fn attached_docs_collects_contiguous_block() {
        let symbols = vec![symbol(5)];
        let comments = vec![
            comment(1, 1, "/// first"),
            comment(2, 2, "/// second"),
            comment(4, 4, "// detached"),
        ];
        // Only the comment ending on row 4 (directly above row 5) attaches;
        // rows 1-2 are separated by a gap.
        let docs = attached_docs(&symbols, &comments);
        assert_eq!(docs, vec![Some("detached".to_string())]);
    }

    #[test]
    fn attached_docs_joins_multi_line_block() {
        let symbols = vec![symbol(4)];
        let comments = vec![
            comment(1, 1, "/// a"),
            comment(2, 2, "/// b"),
            comment(3, 3, "/// c"),
        ];
        let docs = attached_docs(&symbols, &comments);
        assert_eq!(docs, vec![Some("a\nb\nc".to_string())]);
    }

    #[test]
    fn attached_docs_none_without_adjacent_comment() {
        let symbols = vec![symbol(5)];
        let comments = vec![comment(1, 1, "/// far away")];
        assert_eq!(attached_docs(&symbols, &comments), vec![None]);
    }

    #[test]
    fn file_doc_text_filters_and_strips() {
        let comments = vec![
            comment(0, 0, "/// doc one"),
            comment(1, 1, "// plain"),
            comment(2, 2, "//! doc two"),
        ];
        let doc = file_doc_text(&comments, |t| t.starts_with("///") || t.starts_with("//!"));
        assert_eq!(doc, "doc one\ndoc two");
    }

    #[test]
    fn references_derives_calls_and_imports_in_source_order() {
        let mut sf = SemanticFile::empty(Language::Rust);
        sf.imports.push(Import {
            module: "crate::format".to_string(),
            alias: None,
            names: vec![],
            level: 0,
            wildcard: false,
            range: TextRange {
                start_row: 0,
                ..range()
            },
        });
        sf.calls.push(FunctionCalls {
            name: "main".to_string(),
            container: None,
            range: range(),
            calls: vec![
                CallSite {
                    callee: Callee::Path("crate::format::format_name".to_string()),
                    range: TextRange {
                        start_row: 3,
                        ..range()
                    },
                },
                CallSite {
                    callee: Callee::Method {
                        receiver: "stdin".to_string(),
                        name: "lock".to_string(),
                    },
                    range: TextRange {
                        start_row: 1,
                        ..range()
                    },
                },
            ],
        });
        let refs = sf.references();
        assert_eq!(refs.len(), 3);
        assert_eq!(refs[0].kind, ReferenceKind::Import);
        assert_eq!(refs[0].text, "crate::format");
        assert_eq!(refs[1].kind, ReferenceKind::Call);
        assert_eq!(refs[1].text, "stdin.lock");
        assert_eq!(refs[2].text, "crate::format::format_name");
    }

    #[test]
    fn semantic_file_empty_has_language_only() {
        let sf = SemanticFile::empty(Language::Python);
        assert_eq!(sf.language, Language::Python);
        assert!(sf.symbols.is_empty());
        assert!(sf.imports.is_empty());
        assert!(sf.symbol_docs.is_empty());
    }

    #[test]
    fn test_marker_attributes_recognized() {
        for attr in [
            "test",
            "tokio::test",
            "test(flavor = \"multi_thread\")",
            "cfg(test)",
            "cfg(all(test, feature = \"x\"))",
            "cfg(all(unix, all(test, target_os = \"linux\")))",
            "Test",
            "org.junit.jupiter.api.Test",
            "ParameterizedTest(name = \"x\")",
            "bench",
            "cfg_attr(feature = \"x\", cfg(test))",
            "cfg_attr(test, tokio::test)",
            "cfg_attr(all(unix, feature = \"x\"), allow(dead_code), cfg(test))",
        ] {
            assert!(is_test_marker_attribute(attr), "{attr}");
        }
        for attr in [
            "derive(Debug)",
            "cfg(feature = \"test-utils\")",
            "cfg(any(test, feature = \"x\"))",
            "cfg(not(test))",
            "cfg(all(unix, feature = \"test\"))",
            "inline",
            "pytest.mark.skip",
            "fixture",
            "cfg_attr(test, ignore)",
            "cfg_attr(feature = \"x\", allow(dead_code))",
            "cfg_attr(test)",
            "",
        ] {
            assert!(!is_test_marker_attribute(attr), "{attr}");
        }
    }

    #[test]
    fn direct_test_marker_attributes_exclude_cfg_gates() {
        for attr in [
            "test",
            "tokio::test",
            "Test",
            "cfg_attr(test, tokio::test)",
            "cfg_attr(feature = \"x\", test)",
        ] {
            assert!(is_direct_test_marker_attribute(attr), "{attr}");
        }
        for attr in [
            "cfg(test)",
            "cfg(all(test, feature = \"x\"))",
            "cfg_attr(feature = \"x\", cfg(test))",
            "cfg_attr(test, ignore)",
            "derive(Debug)",
            "",
        ] {
            assert!(!is_direct_test_marker_attribute(attr), "{attr}");
        }
    }

    #[test]
    fn suppression_attribute_matching() {
        let dead = "deadcode.unreachable-function";
        for attr in [
            "allow(dead_code)",
            "allow(unused)",
            "allow(dead_code, clippy::all)",
            "expect(dead_code)",
            "expect(unused_functions)",
        ] {
            assert!(suppresses_finding(attr, dead), "{attr}");
        }
        for attr in [
            "warn(dead_code)",
            "deny(dead_code)",
            "allow(clippy::pedantic)",
            "allow(missing_docs)",
            "inline",
            "cfg(test)",
            "",
        ] {
            assert!(!suppresses_finding(attr, dead), "{attr}");
        }
        // Unknown rules have no suppression vocabulary.
        assert!(!suppresses_finding("allow(dead_code)", "other.rule"));
    }

    #[test]
    fn java_suppress_warnings_matching() {
        let dead = "deadcode.unreachable-function";
        for attr in [
            "SuppressWarnings(\"unused\")",
            "SuppressWarnings(\"rawtypes\", \"unused\")",
            "SuppressWarnings({\"rawtypes\", \"unused\"})",
            "SuppressWarnings({\"unused\"})",
            "java.lang.SuppressWarnings(\"unused\")",
            "SuppressWarnings(\"UNUSED\")",
        ] {
            assert!(suppresses_finding(attr, dead), "{attr}");
        }
        for attr in [
            "SuppressWarnings(\"unchecked\")",
            "SuppressWarnings(\"unused-ish\")",
            "Test",
            "",
        ] {
            assert!(!suppresses_finding(attr, dead), "{attr}");
        }
    }

    #[test]
    fn c_cpp_attribute_matching() {
        let dead = "deadcode.unreachable-function";
        for attr in ["maybe_unused", "gnu::maybe_unused", "unused", "gnu::unused"] {
            assert!(suppresses_finding(attr, dead), "{attr}");
        }
        for attr in [
            "format(printf, 1, 2)",
            "deprecated(\"why\")",
            "noreturn",
            "unused_params",
            "",
        ] {
            assert!(!suppresses_finding(attr, dead), "{attr}");
        }
    }
}
