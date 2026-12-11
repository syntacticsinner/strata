//! Language capability knowledge base (audit finding F3,
//! `docs/audits/2026-12-06-scaling-architecture-review.md`).
//!
//! [`versions`] detects *what* a repository declares; this module
//! answers "is feature X available under that declaration" without
//! per-version code paths. The KB is deliberately small and
//! conservative — entries are added only for well-known, stable
//! version gates. Availability is evaluated against a declared version
//! *requirement string* (as produced by [`versions::detect_versions`],
//! e.g. `">=3.9"`, `"1.21"`, `"1.80.0"`):
//!
//! - A concrete version is compared directly against `since`.
//! - A range/requirement compares its bounds: guaranteed-available
//!   only when every version in the range is `>= since`; guaranteed-
//!   unavailable when every version is `< since`; otherwise `Unknown`.
//! - Bare minimum-style declarations (`rust-version`, `go` directive)
//!   are treated as pins — they may under-report `Unknown` for newer
//!   actual toolchains. That is the documented conservative posture.
//!
//! Consumers must treat `Unknown` as "not proven", never as absent.

use crate::versions::LanguageVersion;

/// One gated language feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LanguageFeature {
    /// Language name matching [`LanguageVersion::name`] (`rust`,
    /// `python`, `go`, `cmake`, `node`, `java`, `typescript`, `c`,
    /// `cpp`). C/C++ `since` values are standard publication years
    /// (the form [`crate::versions`] normalizes declarations to).
    pub language: &'static str,
    /// Stable feature identifier (kebab-case).
    pub feature: &'static str,
    /// Minimum version providing the feature (`"1.65"`, `"3.10"`).
    pub since: &'static str,
    /// Short human description of what the feature is.
    pub note: &'static str,
}

/// The capability knowledge base. Additive only — consumers must
/// tolerate unknown feature names.
pub const FEATURES: &[LanguageFeature] = &[
    // Rust (versions are rustc releases; `edition` declarations are
    // not comparable and simply yield Unknown for every feature).
    LanguageFeature {
        language: "rust",
        feature: "async-fn",
        since: "1.39",
        note: "async functions and the basics of async/await",
    },
    LanguageFeature {
        language: "rust",
        feature: "format-args-capture",
        since: "1.58",
        note: "captured identifiers in format strings ({x})",
    },
    LanguageFeature {
        language: "rust",
        feature: "let-else",
        since: "1.65",
        note: "let ... else diverging else blocks",
    },
    LanguageFeature {
        language: "rust",
        feature: "generic-associated-types",
        since: "1.65",
        note: "associated types with their own generics (GATs)",
    },
    LanguageFeature {
        language: "rust",
        feature: "c-string-literals",
        since: "1.77",
        note: "c\"...\" C-string literals",
    },
    LanguageFeature {
        language: "rust",
        feature: "gen-blocks",
        since: "1.88",
        note: "gen blocks / gen fn (experimental, stabilized 2024 edition track)",
    },
    // Python (CPython feature versions).
    LanguageFeature {
        language: "python",
        feature: "dataclasses",
        since: "3.7",
        note: "dataclasses module",
    },
    LanguageFeature {
        language: "python",
        feature: "walrus-operator",
        since: "3.8",
        note: ":= assignment expressions",
    },
    LanguageFeature {
        language: "python",
        feature: "positional-only-params",
        since: "3.8",
        note: "/ positional-only parameter marker",
    },
    LanguageFeature {
        language: "python",
        feature: "match-statement",
        since: "3.10",
        note: "match statement and | union types in annotations",
    },
    LanguageFeature {
        language: "python",
        feature: "exception-groups",
        since: "3.11",
        note: "except* and ExceptionGroup",
    },
    LanguageFeature {
        language: "python",
        feature: "tomllib",
        since: "3.11",
        note: "tomllib TOML parser in stdlib",
    },
    LanguageFeature {
        language: "python",
        feature: "type-statement",
        since: "3.12",
        note: "type X = ... type alias statement",
    },
    // Go (language versions from go.mod `go` directive).
    LanguageFeature {
        language: "go",
        feature: "generics",
        since: "1.18",
        note: "type parameters and the any constraint",
    },
    LanguageFeature {
        language: "go",
        feature: "errors-join",
        since: "1.20",
        note: "errors.Join multi-error wrapping",
    },
    LanguageFeature {
        language: "go",
        feature: "min-max-builtins",
        since: "1.21",
        note: "min/max builtins and clear()",
    },
    LanguageFeature {
        language: "go",
        feature: "loopvar-per-iteration",
        since: "1.22",
        note: "loop variables are per-iteration (semantics change)",
    },
    LanguageFeature {
        language: "go",
        feature: "range-over-int",
        since: "1.22",
        note: "for i := range n integer iteration",
    },
    // CMake (cmake_minimum_required VERSION).
    LanguageFeature {
        language: "cmake",
        feature: "fetchcontent",
        since: "3.11",
        note: "FetchContent dependency population",
    },
    LanguageFeature {
        language: "cmake",
        feature: "cmake-path",
        since: "3.20",
        note: "cmake_path command",
    },
    LanguageFeature {
        language: "cmake",
        feature: "file-set",
        since: "3.23",
        note: "FILE_SET target sources",
    },
    LanguageFeature {
        language: "cmake",
        feature: "block-command",
        since: "3.25",
        note: "block()/endblock() command",
    },
    // Node.js (.nvmrc/.node-version pins).
    LanguageFeature {
        language: "node",
        feature: "global-fetch",
        since: "18",
        note: "stable global fetch()",
    },
    LanguageFeature {
        language: "node",
        feature: "structured-clone",
        since: "17",
        note: "global structuredClone()",
    },
    LanguageFeature {
        language: "node",
        feature: "top-level-await",
        since: "14.8",
        note: "top-level await in ES modules",
    },
    // Java (JDK versions; declarations normalized from `1.8` -> `8`).
    LanguageFeature {
        language: "java",
        feature: "records",
        since: "16",
        note: "record classes",
    },
    LanguageFeature {
        language: "java",
        feature: "sealed-classes",
        since: "17",
        note: "sealed classes and interfaces",
    },
    LanguageFeature {
        language: "java",
        feature: "pattern-matching-switch",
        since: "21",
        note: "pattern matching for switch (final in JDK 21)",
    },
    LanguageFeature {
        language: "java",
        feature: "virtual-threads",
        since: "21",
        note: "virtual threads (Project Loom, final in JDK 21)",
    },
    LanguageFeature {
        language: "java",
        feature: "unnamed-variables",
        since: "22",
        note: "unnamed variables and patterns (_)",
    },
    // TypeScript (compiler versions from package.json dependencies).
    LanguageFeature {
        language: "typescript",
        feature: "satisfies-operator",
        since: "4.9",
        note: "satisfies type operator",
    },
    LanguageFeature {
        language: "typescript",
        feature: "const-type-parameters",
        since: "5.0",
        note: "const modifier on type parameters",
    },
    LanguageFeature {
        language: "typescript",
        feature: "using-declarations",
        since: "5.2",
        note: "using declarations for explicit resource management",
    },
    // C (since = standard publication year).
    LanguageFeature {
        language: "c",
        feature: "generic-selections",
        since: "2011",
        note: "_Generic selection expressions",
    },
    LanguageFeature {
        language: "c",
        feature: "static-assert",
        since: "2011",
        note: "_Static_assert",
    },
    LanguageFeature {
        language: "c",
        feature: "alignas-alignof",
        since: "2011",
        note: "alignas/alignof/_Alignas/_Alignof",
    },
    LanguageFeature {
        language: "c",
        feature: "nullptr",
        since: "2023",
        note: "nullptr keyword",
    },
    LanguageFeature {
        language: "c",
        feature: "constexpr",
        since: "2023",
        note: "constexpr specifier (C23)",
    },
    // C++ (since = standard publication year).
    LanguageFeature {
        language: "cpp",
        feature: "lambda-expressions",
        since: "2011",
        note: "lambda expressions",
    },
    LanguageFeature {
        language: "cpp",
        feature: "range-based-for",
        since: "2011",
        note: "range-based for loops",
    },
    LanguageFeature {
        language: "cpp",
        feature: "nullptr",
        since: "2011",
        note: "nullptr keyword",
    },
    LanguageFeature {
        language: "cpp",
        feature: "structured-bindings",
        since: "2017",
        note: "structured bindings",
    },
    LanguageFeature {
        language: "cpp",
        feature: "if-constexpr",
        since: "2017",
        note: "if constexpr / fold-friendly constexpr control flow",
    },
    LanguageFeature {
        language: "cpp",
        feature: "fold-expressions",
        since: "2017",
        note: "fold expressions",
    },
    LanguageFeature {
        language: "cpp",
        feature: "concepts",
        since: "2020",
        note: "concepts and requires-clauses",
    },
    LanguageFeature {
        language: "cpp",
        feature: "three-way-comparison",
        since: "2020",
        note: "operator<=> (spaceship)",
    },
];

/// Availability verdict for a feature under a declared version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    /// Every version the declaration permits provides the feature.
    Available,
    /// No version the declaration permits provides the feature.
    Unavailable,
    /// The declaration does not determine availability (ranges,
    /// unparseable strings, non-version declarations like editions).
    Unknown,
}

impl Availability {
    /// Lowercase wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Availability::Available => "available",
            Availability::Unavailable => "unavailable",
            Availability::Unknown => "unknown",
        }
    }
}

/// Iterate KB entries for `language`.
pub fn for_language(language: &str) -> impl Iterator<Item = &'static LanguageFeature> + use<'_> {
    FEATURES.iter().filter(move |f| f.language == language)
}

/// Look up one feature by (language, feature) id.
pub fn find(language: &str, feature: &str) -> Option<&'static LanguageFeature> {
    FEATURES
        .iter()
        .find(|f| f.language == language && f.feature == feature)
}

/// Parse a dotted numeric version (`"3.11.4"`, `"1.21"`) into
/// comparable components. Returns `None` for non-version strings.
fn parse_version(s: &str) -> Option<Vec<u64>> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    // Strip common prefixes ("go1.21.3", "v1.2.3", "python3.11").
    let s = s
        .trim_start_matches(|c: char| c.is_ascii_alphabetic())
        .trim_start_matches(['v', 'V'])
        .trim_start_matches(|c: char| c.is_ascii_alphabetic());
    let mut parts = Vec::new();
    for piece in s.split('.') {
        // Take the leading digit run of each component ("11rc1" -> 11).
        let digits: String = piece.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            return None;
        }
        parts.push(digits.parse::<u64>().ok()?);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts)
    }
}

/// Compare two parsed versions: `Ordering` of `a` vs `b`.
fn cmp_versions(a: &[u64], b: &[u64]) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        match x.cmp(&y) {
            Ordering::Equal => {}
            ord => return ord,
        }
    }
    Ordering::Equal
}

/// Evaluate `declared` (a version requirement string) against `since`.
///
/// Handles the shapes [`versions::detect_versions`] emits: bare pins
/// (`"3.11.4"`, `"1.21"`, `"20"`), minimums/ranges (`">=3.9"`,
/// `"^1.2"`, `"~1.2"`, `"<3.0"`), and toolchain prefixes (`"go1.21.3"`).
/// Anything unrecognized yields [`Availability::Unknown`].
pub fn availability(declared: &str, since: &str) -> Availability {
    let Some(since_v) = parse_version(since) else {
        return Availability::Unknown;
    };
    let declared = declared.trim();

    // Year-like declarations (Rust editions 2015/2018/2021/2024) are
    // not comparable to language versions — report Unknown rather
    // than comparing 2021 > 1.65 numerically.
    if let Some(v) = parse_version(declared) {
        if v.len() == 1 && v[0] >= 1000 {
            return Availability::Unknown;
        }
    }

    // Extract comparator + version from the front of the string.
    let (op, rest) = split_comparator(declared);
    let Some(ver_v) = parse_version(rest) else {
        return Availability::Unknown;
    };

    match op {
        // Bare version: treated as a pin (documented approximation).
        "" => {
            if cmp_versions(&ver_v, &since_v).is_ge() {
                Availability::Available
            } else {
                Availability::Unavailable
            }
        }
        // Minimum bounds: available iff the floor already reaches `since`.
        ">=" | ">" | "^" | "~" | "=" => {
            // For ">" the floor is exclusive; treat conservatively as
            // the stated bound (a declared ">1.2" may still be 1.2.x).
            if cmp_versions(&ver_v, &since_v).is_ge() {
                Availability::Available
            } else {
                // e.g. ">=3.9" vs since 3.10: range extends past `since`
                // but doesn't guarantee it -> Unknown.
                Availability::Unknown
            }
        }
        // Upper bounds: every permitted version is below the bound.
        // `<B` excludes B itself, so B <= since still rules out the
        // feature; `<=B` permits B, so only B < since is conclusive.
        "<=" | "<" | "!=" => {
            let conclusive = if op == "<" {
                cmp_versions(&ver_v, &since_v).is_le()
            } else if op == "<=" {
                cmp_versions(&ver_v, &since_v).is_lt()
            } else {
                false
            };
            if conclusive {
                Availability::Unavailable
            } else {
                Availability::Unknown
            }
        }
        _ => Availability::Unknown,
    }
}

/// Split a leading comparator off a version requirement.
fn split_comparator(s: &str) -> (&'static str, &str) {
    for op in [">=", "<=", "!=", "^", "~", ">", "<", "="] {
        if let Some(rest) = s.strip_prefix(op) {
            return (op, rest.trim_start());
        }
    }
    ("", s)
}

/// Evaluate a feature against a detected [`LanguageVersion`].
pub fn evaluate(feature: &LanguageFeature, declared: &LanguageVersion) -> Availability {
    availability(&declared.version, feature.since)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_compares_versions() {
        assert_eq!(parse_version("3.11.4"), Some(vec![3, 11, 4]));
        assert_eq!(parse_version("1.21"), Some(vec![1, 21]));
        assert_eq!(parse_version("go1.21.3"), Some(vec![1, 21, 3]));
        assert_eq!(parse_version("v20.1.0"), Some(vec![20, 1, 0]));
        assert_eq!(parse_version("2021"), Some(vec![2021]));
        assert_eq!(parse_version(""), None);
        assert_eq!(parse_version("abc"), None);
    }

    #[test]
    fn bare_versions_compare_as_pins() {
        assert_eq!(availability("3.11", "3.10"), Availability::Available);
        assert_eq!(availability("3.9", "3.10"), Availability::Unavailable);
        assert_eq!(availability("1.21", "1.18"), Availability::Available);
        assert_eq!(availability("20", "18"), Availability::Available);
    }

    #[test]
    fn ranges_are_conservative() {
        // >=3.9 permits both sides of since=3.10 -> Unknown.
        assert_eq!(availability(">=3.9", "3.10"), Availability::Unknown);
        // >=3.11 guarantees since=3.10 -> Available.
        assert_eq!(availability(">=3.11", "3.10"), Availability::Available);
        // <3.10 excludes since -> Unavailable.
        assert_eq!(availability("<3.10", "3.10"), Availability::Unavailable);
        assert_eq!(availability("<3.9", "3.10"), Availability::Unavailable);
        // Edition years are not comparable to rustc versions.
        assert_eq!(availability("2021", "1.65"), Availability::Unknown);
    }

    #[test]
    fn toolchain_prefixes_parse() {
        assert_eq!(availability("go1.21.3", "1.18"), Availability::Available);
        assert_eq!(availability("go1.17.0", "1.18"), Availability::Unavailable);
    }

    #[test]
    fn kb_lookup_and_language_filter() {
        let f = find("python", "match-statement").unwrap();
        assert_eq!(f.since, "3.10");
        assert!(for_language("rust").any(|f| f.feature == "let-else"));
        assert!(!for_language("rust").any(|f| f.language == "python"));
        assert!(find("c", "anything").is_none());
    }
}
