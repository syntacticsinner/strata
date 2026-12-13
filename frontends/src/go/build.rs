//! Go build constraints (`//go:build` and legacy `// +build` lines).
//!
//! Build constraints gate whether a file participates in a build for a
//! given configuration. This module extracts the constraint expressions
//! that apply to a [`GoFile`] and lowers them to the [`Variant`] fact
//! dimension so `strata dataflow` tags Go facts the way Rust `#[cfg]`
//! attributes do.
//!
//! # Constraint encoding
//!
//! `//go:build` expressions use `||`, `&&`, `!`, parentheses, and tag
//! names (letters, digits, `_`, `.` — e.g. `linux`, `amd64`, `go1.21`,
//! custom `-tags` names). Legacy `// +build` lines use space-separated
//! OR options of comma-separated AND terms with `!` negation; multiple
//! `// +build` lines are ANDed. When a `//go:build` line is present it
//! takes precedence and `// +build` lines are ignored (matching
//! `go/build`).
//!
//! Lowering to [`Variant`]:
//!
//! - Positive `GOOS` tags (`linux`, `windows`, ...) constrain
//!   [`Variant::platform`]. `GOARCH` tags, the `unix` pseudo-tag,
//!   `go1.N` release tags, and custom tags constrain
//!   [`Variant::features`] by bare tag name.
//! - `&&` conjoins constraints (flattened). Two different positive
//!   `GOOS` tags in one conjunction are unsatisfiable and lower to the
//!   `go:build:unsatisfiable` feature atom.
//! - `||`, `!`, and unparseable expressions are not expressible as
//!   positive subset constraints, so they lower to opaque feature atoms
//!   (`go:build:any(...)`, `go:build:not(...)`,
//!   `go:build:unparsed(...)`) — conservative: facts only match a
//!   configuration that asserts the same atom.
//!
//! # Filename-implied constraints
//!
//! `go/build` also gates files by name: `name_GOOS.go`,
//! `name_GOARCH.go`, `name_GOOS_GOARCH.go`, and the `_test.go` suffix
//! (test-only files). [`variant`] conjoins these with any comment
//! constraints — `foo_linux.go` gets `platform = linux` even without a
//! `//go:build` line, and `foo_linux_test.go` additionally requires the
//! `go:test` feature atom.
//!
//! # Placement rules (approximated)
//!
//! Per `go/build`, constraints must appear before the `package` clause,
//! preceded only by blank lines and other line comments, and be followed
//! by a blank line. This module requires a comment node before the
//! package clause plus at least one blank source line between the last
//! candidate constraint comment and the package clause; comments inside
//! block comments, `//go:buildsomething` lookalikes, and constraints
//! after the package clause are ignored. Filename-implied constraints
//! (`foo_linux.go`, `_test.go`) are not modeled.

use strata_core::variant::Variant;
use tree_sitter::Node;

use super::GoFile;
use crate::depth::DepthGuard;

/// GOOS values recognized by the Go toolchain. Positive occurrences in
/// a conjunction lower to [`Variant::platform`].
const GOOS: &[&str] = &[
    "aix",
    "android",
    "darwin",
    "dragonfly",
    "freebsd",
    "hurd",
    "illumos",
    "ios",
    "js",
    "linux",
    "netbsd",
    "openbsd",
    "plan9",
    "solaris",
    "wasip1",
    "windows",
    "zos",
];

/// GOARCH values recognized by the Go toolchain. Positive occurrences
/// in a conjunction lower to [`Variant::features`] (there is no arch
/// dimension on `Variant`).
const GOARCH: &[&str] = &[
    "386",
    "amd64",
    "amd64p32",
    "arm",
    "arm64",
    "arm64be",
    "armbe",
    "loong64",
    "mips",
    "mipsle",
    "mips64",
    "mips64le",
    "mips64p32",
    "mips64p32le",
    "ppc",
    "ppc64",
    "ppc64le",
    "riscv",
    "riscv64",
    "s390",
    "s390x",
    "sparc",
    "sparc64",
    "wasm",
];

/// Feature atom marking a constraint that can never be satisfied
/// (e.g. `linux && windows`).
const UNSATISFIABLE: &str = "go:build:unsatisfiable";

/// A parsed build-constraint boolean expression.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Expr {
    /// `a || b || ...`
    Or(Vec<Expr>),
    /// `a && b && ...`
    And(Vec<Expr>),
    /// `!a`
    Not(Box<Expr>),
    /// A single build tag (`linux`, `amd64`, `go1.21`, custom tag).
    Tag(String),
}

impl Expr {
    /// Canonical text for this expression, used inside opaque
    /// `go:build:` atoms. Deterministic for equal expressions.
    fn canonical(&self) -> String {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return String::new();
        }
        match self {
            Expr::Tag(name) => name.clone(),
            Expr::And(parts) => format!("all({})", join_canonical(parts)),
            Expr::Or(parts) => format!("any({})", join_canonical(parts)),
            Expr::Not(inner) => format!("not({})", inner.canonical()),
        }
    }
}

fn join_canonical(parts: &[Expr]) -> String {
    parts
        .iter()
        .map(Expr::canonical)
        .collect::<Vec<_>>()
        .join(",")
}

/// The raw build-constraint expressions gating `file`, in evaluation
/// order. `//go:build` expressions take precedence over `// +build`
/// lines; each returned string is the expression text following the
/// prefix (for `// +build`, the space/comma/`!` form).
///
/// Returns an empty vector when the file has no applicable constraints.
pub fn constraints(file: &GoFile) -> Vec<String> {
    raw_constraints(file)
        .into_iter()
        .map(|(_, expr)| expr)
        .collect()
}

/// `(is_plus_build, expression)` pairs for the file's constraints.
fn raw_constraints(file: &GoFile) -> Vec<(bool, String)> {
    let Some(pkg) = package_clause(file) else {
        return Vec::new();
    };
    let pkg_start = pkg.start_byte();

    // (end_row, text) for each candidate constraint comment before the
    // package clause, in source order.
    let mut go_build = Vec::new();
    let mut plus_build = Vec::new();
    let mut comments = Vec::new();
    collect_comments(file.tree.root_node(), &mut comments);
    comments.sort_by_key(|n| n.start_byte());
    for node in comments {
        if node.start_byte() >= pkg_start {
            continue;
        }
        let text = super::node_text(&node, &file.source);
        if !text.starts_with("//") {
            continue;
        }
        let body = text[2..].trim_start();
        if let Some(expr) = body.strip_prefix("go:build") {
            // `//go:build` must be followed by whitespace or EOL.
            if expr.is_empty() || expr.starts_with(char::is_whitespace) {
                go_build.push((node.end_position().row, expr.trim().to_string()));
            }
        } else if let Some(expr) = plus_build_body(body) {
            plus_build.push((node.end_position().row, expr.to_string()));
        }
    }

    let blank_after = |end_row: usize| -> bool {
        let pkg_row = pkg.start_position().row;
        (end_row + 1..pkg_row).any(|row| {
            file.source
                .lines()
                .nth(row)
                .is_some_and(|line| line.trim().is_empty())
        })
    };

    if go_build.iter().any(|(r, _)| blank_after(*r)) {
        // `//go:build` present and properly placed: it wins; `// +build`
        // lines are ignored.
        go_build
            .into_iter()
            .filter(|(r, _)| blank_after(*r))
            .map(|(_, e)| (false, e))
            .collect()
    } else {
        plus_build
            .into_iter()
            .filter(|(r, _)| blank_after(*r))
            .map(|(_, e)| (true, e))
            .collect()
    }
}

/// The [`Variant`] under which this file's declarations hold, derived
/// from its filename-implied constraints conjoined with its build
/// constraints. Files without either get the agnostic variant.
pub fn variant(file: &GoFile) -> Variant {
    let mut variant = filename_variant(file);
    for (is_plus_build, expr) in raw_constraints(file) {
        let derived = if is_plus_build {
            variant_from_plus_build(&expr)
        } else {
            variant_from_go_build(&expr)
        }
        .unwrap_or_else(|| unparsed_variant(&expr));
        variant = variant.merge(&derived).unwrap_or_else(unsatisfiable);
    }
    variant
}

/// The [`Variant`] implied by the file's name: `_<GOOS>`, `_<GOARCH>`,
/// or `_<GOOS>_<GOARCH>` suffixes before `.go`, plus the `_test.go`
/// test-only marker (`go:test` feature atom). Unrecognized suffixes
/// impose no constraint.
fn filename_variant(file: &GoFile) -> Variant {
    let mut variant = Variant::agnostic();
    let Some(name) = file.path().file_name().and_then(|n| n.to_str()) else {
        return variant;
    };
    let Some(mut stem) = name.strip_suffix(".go") else {
        return variant;
    };
    if let Some(rest) = stem.strip_suffix("_test") {
        variant = variant.with_feature("go:test");
        stem = rest;
    }
    let Some(idx) = stem.rfind('_') else {
        return variant;
    };
    let (head, last) = (&stem[..idx], &stem[idx + 1..]);
    if GOARCH.contains(&last) {
        variant = variant.with_feature(last);
        if let Some(idx2) = head.rfind('_') {
            let goos = &head[idx2 + 1..];
            if GOOS.contains(&goos) {
                variant.platform = Some(goos.to_string());
            }
        }
        return variant;
    }
    if GOOS.contains(&last) {
        variant.platform = Some(last.to_string());
    }
    variant
}

/// A [`Variant`] that never holds, used when conjoining constraints
/// conflicts (e.g. `//go:build windows` in `foo_linux.go`).
pub fn unsatisfiable() -> Variant {
    Variant::agnostic().with_feature(UNSATISFIABLE)
}

fn unparsed_variant(expr: &str) -> Variant {
    Variant::agnostic().with_feature(format!("go:build:unparsed({expr})"))
}

/// Lower a parsed [`Expr`] to a [`Variant`]. See module docs for the
/// encoding.
fn variant_from_expr(expr: &Expr) -> Variant {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return Variant::default();
    }
    match expr {
        Expr::Tag(tag) => {
            if GOOS.contains(&tag.as_str()) {
                Variant::platform(tag.clone())
            } else {
                Variant::agnostic().with_feature(tag.clone())
            }
        }
        Expr::And(parts) => {
            let mut acc = Variant::agnostic();
            for part in parts {
                let v = variant_from_expr(part);
                acc = acc.merge(&v).unwrap_or_else(unsatisfiable);
            }
            acc
        }
        Expr::Or(_) | Expr::Not(_) => {
            Variant::agnostic().with_feature(format!("go:build:{}", expr.canonical()))
        }
    }
}

/// Parse and lower a `//go:build` expression (`linux && amd64`,
/// `linux || windows`, `!cgo`, ...). Returns `None` on malformed input.
pub fn variant_from_go_build(expr: &str) -> Option<Variant> {
    let parsed = GoBuildParser::new(expr).parse_expr()?;
    Some(variant_from_expr(&parsed))
}

/// Parse and lower a legacy `// +build` line body (`linux,amd64
/// !windows` style: space-separated OR options of comma-separated AND
/// terms). Returns `None` on malformed input.
pub fn variant_from_plus_build(expr: &str) -> Option<Variant> {
    let fields: Vec<&str> = expr.split_whitespace().collect();
    if fields.is_empty() {
        return None;
    }
    let mut options = Vec::new();
    for field in fields {
        let mut terms = Vec::new();
        for term in field.split(',') {
            let (negated, tag) = match term.strip_prefix('!') {
                Some(rest) => (true, rest),
                None => (false, term),
            };
            if !is_tag(tag) {
                return None;
            }
            terms.push(if negated {
                Expr::Not(Box::new(Expr::Tag(tag.to_string())))
            } else {
                Expr::Tag(tag.to_string())
            });
        }
        options.push(if terms.len() == 1 {
            terms.pop().unwrap()
        } else {
            Expr::And(terms)
        });
    }
    let line = if options.len() == 1 {
        options.pop().unwrap()
    } else {
        Expr::Or(options)
    };
    Some(variant_from_expr(&line))
}

/// Whether `text` is a valid build tag: letters, digits, `_`, `.`.
fn is_tag(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

/// The `package_clause` node of the file's syntax tree, if present.
fn package_clause<'a>(file: &'a GoFile) -> Option<Node<'a>> {
    let root = file.tree.root_node();
    let mut cursor = root.walk();
    let found = root
        .children(&mut cursor)
        .find(|c| c.kind() == "package_clause");
    found
}

fn collect_comments<'a>(node: Node<'a>, out: &mut Vec<Node<'a>>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if node.kind() == "comment" {
        out.push(node);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_comments(child, out);
    }
}

/// Extract the body of a `// +build` comment (after `//` and optional
/// spaces, the `+build` tag and following whitespace). Returns `None`
/// when the comment is not a `+build` line.
fn plus_build_body(body_after_slashes: &str) -> Option<&str> {
    let rest = body_after_slashes.strip_prefix("+build")?;
    if rest.is_empty() || rest.starts_with(char::is_whitespace) {
        Some(rest.trim())
    } else {
        None
    }
}

/// Recursive-descent parser for `//go:build` expressions.
///
/// Grammar: `or := and ("||" and)*`, `and := unary ("&&" unary)*`,
/// `unary := "!" unary | "(" or ")" | tag`.
struct GoBuildParser<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> GoBuildParser<'a> {
    fn new(input: &'a str) -> Self {
        GoBuildParser { input, pos: 0 }
    }

    fn peek(&self) -> Option<char> {
        self.input.get(self.pos..)?.chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(|c| c.is_whitespace()) {
            self.bump();
        }
    }

    fn eat(&mut self, expected: char) -> bool {
        self.skip_ws();
        if self.peek() == Some(expected) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn eat_str(&mut self, s: &str) -> bool {
        self.skip_ws();
        if self.input[self.pos..].starts_with(s) {
            self.pos += s.len();
            true
        } else {
            false
        }
    }

    fn parse_tag(&mut self) -> Option<String> {
        self.skip_ws();
        let start = self.pos;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        {
            self.bump();
        }
        let tag = &self.input[start..self.pos];
        if is_tag(tag) {
            Some(tag.to_string())
        } else {
            None
        }
    }

    fn parse_expr(&mut self) -> Option<Expr> {
        let expr = self.parse_or()?;
        self.skip_ws();
        if self.pos == self.input.len() {
            Some(expr)
        } else {
            None
        }
    }

    fn parse_or(&mut self) -> Option<Expr> {
        let mut parts = vec![self.parse_and()?];
        while self.eat_str("||") {
            parts.push(self.parse_and()?);
        }
        Some(if parts.len() == 1 {
            parts.pop().unwrap()
        } else {
            Expr::Or(parts)
        })
    }

    fn parse_and(&mut self) -> Option<Expr> {
        let mut parts = vec![self.parse_unary()?];
        while self.eat_str("&&") {
            parts.push(self.parse_unary()?);
        }
        Some(if parts.len() == 1 {
            parts.pop().unwrap()
        } else {
            Expr::And(parts)
        })
    }

    fn parse_unary(&mut self) -> Option<Expr> {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return None;
        }
        self.skip_ws();
        if self.eat('!') {
            return Some(Expr::Not(Box::new(self.parse_unary()?)));
        }
        if self.eat('(') {
            let inner = self.parse_or()?;
            if self.eat(')') {
                return Some(inner);
            }
            return None;
        }
        self.parse_tag().map(Expr::Tag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    fn file(src: &str) -> GoFile {
        GoFile::parse_str(PathBuf::from("t.go"), src.to_string())
    }

    fn file_at(name: &str) -> GoFile {
        GoFile::parse_str(PathBuf::from(name), "package p\n".to_string())
    }

    #[test]
    fn parses_go_build_operators_and_parens() {
        let e = GoBuildParser::new("linux && (amd64 || arm64) && !cgo")
            .parse_expr()
            .unwrap();
        assert_eq!(
            e,
            Expr::And(vec![
                Expr::Tag("linux".into()),
                Expr::Or(vec![Expr::Tag("amd64".into()), Expr::Tag("arm64".into())]),
                Expr::Not(Box::new(Expr::Tag("cgo".into()))),
            ])
        );
        assert!(GoBuildParser::new("linux &&").parse_expr().is_none());
        assert!(GoBuildParser::new("(linux").parse_expr().is_none());
        assert!(GoBuildParser::new("linux windows").parse_expr().is_none());
        assert!(GoBuildParser::new("").parse_expr().is_none());
    }

    #[test]
    fn goos_tags_map_to_platform_others_to_features() {
        let v = variant_from_go_build("linux && amd64 && go1.21 && custom").unwrap();
        assert_eq!(v.platform.as_deref(), Some("linux"));
        assert!(v.features.contains("amd64"));
        assert!(v.features.contains("go1.21"));
        assert!(v.features.contains("custom"));
        assert!(!v.features.contains("linux"));
    }

    #[test]
    fn or_and_not_lower_to_opaque_atoms() {
        let or = variant_from_go_build("linux || windows").unwrap();
        assert!(or.platform.is_none());
        assert_eq!(
            or.features,
            BTreeSet::from(["go:build:any(linux,windows)".to_string()])
        );
        let not = variant_from_go_build("!cgo").unwrap();
        assert_eq!(
            not.features,
            BTreeSet::from(["go:build:not(cgo)".to_string()])
        );
        let mixed = variant_from_go_build("linux && (windows || darwin)").unwrap();
        assert_eq!(mixed.platform.as_deref(), Some("linux"));
        assert!(mixed.features.contains("go:build:any(windows,darwin)"));
    }

    #[test]
    fn conflicting_goos_is_unsatisfiable() {
        let v = variant_from_go_build("linux && windows").unwrap();
        assert_eq!(v.features, BTreeSet::from([UNSATISFIABLE.to_string()]));
    }

    #[test]
    fn plus_build_line_ors_fields_ands_terms() {
        // `linux,amd64 !windows` = (linux AND amd64) OR (NOT windows)
        let v = variant_from_plus_build("linux,amd64 !windows").unwrap();
        assert!(v
            .features
            .contains("go:build:any(all(linux,amd64),not(windows))"));
        // `linux windows` on one line is an OR of two GOOS tags -> opaque.
        let v = variant_from_plus_build("linux windows").unwrap();
        assert_eq!(
            v.features,
            BTreeSet::from(["go:build:any(linux,windows)".to_string()])
        );
        // A single option `linux,amd64` lowers like `linux && amd64`.
        let v = variant_from_plus_build("linux,amd64").unwrap();
        assert_eq!(v.platform.as_deref(), Some("linux"));
        assert!(v.features.contains("amd64"));
        assert!(variant_from_plus_build("").is_none());
        assert!(variant_from_plus_build("linux && amd64").is_none());
    }

    #[test]
    fn filename_implied_constraints() {
        let v = variant(&file_at("foo_linux.go"));
        assert_eq!(v.platform.as_deref(), Some("linux"));
        assert!(!v.is_agnostic());

        let v = variant(&file_at("foo_amd64.go"));
        assert!(v.platform.is_none());
        assert!(v.features.contains("amd64"));

        let v = variant(&file_at("foo_linux_amd64.go"));
        assert_eq!(v.platform.as_deref(), Some("linux"));
        assert!(v.features.contains("amd64"));

        let v = variant(&file_at("foo_linux_test.go"));
        assert_eq!(v.platform.as_deref(), Some("linux"));
        assert!(v.features.contains("go:test"));

        // Unrecognized suffixes and plain names stay agnostic.
        assert!(variant(&file_at("foo.go")).is_agnostic());
        assert!(variant(&file_at("my_file.go")).is_agnostic());
        assert!(variant(&file_at("latest.go")).is_agnostic());

        // Filename and comment constraints conjoin; conflicts are
        // unsatisfiable.
        let f = GoFile::parse_str(
            PathBuf::from("foo_linux.go"),
            "//go:build windows\n\npackage p\n".to_string(),
        );
        assert!(variant(&f).features.contains("go:build:unsatisfiable"));
    }

    #[test]
    fn detects_go_build_before_package_clause() {
        let f = file("//go:build linux && amd64\n\npackage main\n\nfunc main() {}\n");
        assert_eq!(constraints(&f), vec!["linux && amd64"]);
        let v = variant(&f);
        assert_eq!(v.platform.as_deref(), Some("linux"));
        assert!(v.features.contains("amd64"));
    }

    #[test]
    fn plus_build_used_only_without_go_build() {
        let f = file("// +build linux,amd64\n// +build !windows\n\npackage p\n");
        let cs = constraints(&f);
        assert_eq!(cs, vec!["linux,amd64".to_string(), "!windows".to_string()]);
        let v = variant(&f);
        assert_eq!(v.platform.as_deref(), Some("linux"));
        assert!(v.features.contains("amd64"));
        assert!(v.features.contains("go:build:not(windows)"));

        // //go:build takes precedence.
        let f = file("//go:build darwin\n// +build linux\n\npackage p\n");
        assert_eq!(constraints(&f), vec!["darwin"]);
        assert_eq!(variant(&f).platform.as_deref(), Some("darwin"));
    }

    #[test]
    fn ignores_misplaced_or_malformed_constraints() {
        // After the package clause: not a constraint.
        let f = file("package p\n\n//go:build linux\n");
        assert!(constraints(&f).is_empty());
        // No blank line before package clause.
        let f = file("//go:build linux\npackage p\n");
        assert!(constraints(&f).is_empty());
        // Block comments and lookalike prefixes do not count.
        let f = file("/* //go:build linux */\n\n//go:buildsomething linux\n\npackage p\n");
        assert!(constraints(&f).is_empty());
        // License comments before the constraint are fine.
        let f = file("// Copyright 2026\n\n//go:build linux\n\npackage p\n");
        assert_eq!(constraints(&f), vec!["linux"]);
        // Unparseable expression lowers to an opaque unparsed atom.
        let f = file("//go:build linux &&\n\npackage p\n");
        let v = variant(&f);
        assert!(v
            .features
            .iter()
            .any(|a| a.starts_with("go:build:unparsed(")));
    }
}
