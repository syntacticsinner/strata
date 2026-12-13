//! Workaround/suppression archaeology (capability catalog X18,
//! dreaming item S4): classify stored `comment` facts by the
//! workaround and suppression markers they carry.
//!
//! The first slice is deliberately lexical: markers are matched
//! case-insensitively on alphanumeric boundaries inside raw comment
//! text. Git age, issue linkage, and attribute-level suppressions
//! (`#[allow]`, `#[expect]` — not comments) are deferred to LT6
//! temporal identity and a future attribute-fact family.

use serde::Serialize;

use crate::fact_store::Fact;

/// Marker families recognized in comment text, in match-priority
/// order. Each hit records every family the text matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkerKind {
    /// `TODO` — acknowledged missing work.
    Todo,
    /// `FIXME` — known defect awaiting repair.
    Fixme,
    /// `HACK` — workaround-shaped code admitted in prose.
    Hack,
    /// `XXX` — conventional "needs attention" marker.
    Xxx,
    /// Linter/typechecker suppression directives carried in comments
    /// (`nolint`, `noqa`, `eslint-disable`, `@ts-ignore`,
    /// `@SuppressWarnings`, `NOSONAR`, `pylint: disable`, ...).
    Suppression,
}

impl MarkerKind {
    /// Stable lowercase label used in `--kind` filters and output.
    pub fn label(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Fixme => "fixme",
            Self::Hack => "hack",
            Self::Xxx => "xxx",
            Self::Suppression => "suppression",
        }
    }

    /// Parse a `--kind` filter value.
    pub fn parse(label: &str) -> Option<Self> {
        match label {
            "todo" => Some(Self::Todo),
            "fixme" => Some(Self::Fixme),
            "hack" => Some(Self::Hack),
            "xxx" => Some(Self::Xxx),
            "suppression" | "suppress" => Some(Self::Suppression),
            _ => None,
        }
    }
}

/// Needles per [`MarkerKind`], matched case-insensitively on
/// alphanumeric boundaries (so `todo` hits `TODO:` but not
/// `todoist`). Multi-word forms are listed with their interior
/// separators normalized to single spaces before matching.
const MARKERS: &[(MarkerKind, &[&str])] = &[
    (MarkerKind::Todo, &["todo"]),
    (MarkerKind::Fixme, &["fixme"]),
    (MarkerKind::Hack, &["hack"]),
    (MarkerKind::Xxx, &["xxx"]),
    (
        MarkerKind::Suppression,
        &[
            "nolint",
            "noqa",
            "eslint-disable",
            "eslint-enable",
            "ts-ignore",
            "ts-expect-error",
            "ts-nocheck",
            "suppresswarnings",
            "nosonar",
            "noinspection",
            "pylint: disable",
            "pylint:disable",
            "checkstyle",
            "findbugs: suppress",
            "fb warnings",
            "@suppressfbwarnings",
            "clang-format off",
            "fmt: off",
            "gofmt: off",
            "rustfmt::skip",
            "rustfmt: skip",
            "prettier-ignore",
            "biome-ignore",
            "deny(warnings)",
        ],
    ),
];

/// One workaround/suppression marker occurrence in a comment fact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Workaround {
    /// Marker family this hit belongs to.
    pub kind: MarkerKind,
    /// Repo-relative path of the file containing the comment.
    pub file_path: String,
    /// Zero-based comment start position.
    pub row: usize,
    pub col: usize,
    /// Qualified name of the attributed symbol, when any.
    pub entity: Option<String>,
    /// Raw comment text (truncated for display by callers).
    pub text: String,
}

/// Whether `needle` occurs in `haystack` on alphanumeric boundaries.
/// Both are expected lowercase; the haystack is scanned for the
/// needle and the characters immediately before/after must not be
/// alphanumeric (underscores count as word characters, matching
/// linter-marker conventions like `eslint_disable`).
fn contains_marker(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    let n = needle.len();
    if n == 0 || bytes.len() < n {
        return false;
    }
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut start = 0;
    while start + n <= bytes.len() {
        if &bytes[start..start + n] == needle.as_bytes() {
            let before_ok = start == 0 || !word(bytes[start - 1]);
            let after = start + n;
            let after_ok = after == bytes.len() || !word(bytes[after]);
            if before_ok && after_ok {
                return true;
            }
        }
        start += 1;
    }
    false
}

/// Classify one comment's text into matching marker kinds. Matching
/// is case-insensitive; `-`/`:`/`@` inside needles are matched
/// literally after the text is lowercased (needles never span
/// arbitrary whitespace).
fn classify_text(text: &str) -> Vec<MarkerKind> {
    let lower = text.to_lowercase();
    // Normalize runs of whitespace so multi-word needles like
    // "pylint: disable" match across line breaks inside block
    // comments; single spaces inside needles then compare exactly.
    let normalized: String = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    MARKERS
        .iter()
        .filter(|(_, needles)| {
            needles
                .iter()
                .any(|needle| contains_marker(&normalized, needle))
        })
        .map(|(kind, _)| *kind)
        .collect()
}

/// Extract [`Workaround`] hits from stored facts: every `comment`
/// fact whose text matches at least one marker family yields one
/// hit per family. Non-comment facts are ignored.
pub fn scan(facts: impl IntoIterator<Item = Fact>) -> Vec<Workaround> {
    let mut hits = Vec::new();
    for fact in facts {
        let Fact::Comment {
            file_path,
            row,
            col,
            text,
            entity,
            ..
        } = fact
        else {
            continue;
        };
        for kind in classify_text(&text) {
            hits.push(Workaround {
                kind,
                file_path: file_path.clone(),
                row,
                col,
                entity: entity.clone(),
                text: text.clone(),
            });
        }
    }
    hits.sort_by(|a, b| {
        (&a.file_path, a.row, a.col, a.kind.label()).cmp(&(
            &b.file_path,
            b.row,
            b.col,
            b.kind.label(),
        ))
    });
    hits
}

/// Marker-kind labels accepted by `--kind` filters, for help text.
pub const KIND_LABELS: &[&str] = &["todo", "fixme", "hack", "xxx", "suppression"];

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(text: &str) -> Fact {
        Fact::Comment {
            file_path: "a.py".into(),
            row: 3,
            col: 0,
            text: text.into(),
            entity: Some("f".into()),
            provenance: Default::default(),
        }
    }

    #[test]
    fn classifies_todo_and_fixme() {
        assert_eq!(
            classify_text("// TODO: handle empty input"),
            vec![MarkerKind::Todo]
        );
        assert_eq!(
            classify_text("# FIXME(this breaks on py2)"),
            vec![MarkerKind::Fixme]
        );
        assert_eq!(
            classify_text("/* HACK: retry loop */"),
            vec![MarkerKind::Hack]
        );
        assert_eq!(classify_text("// XXX review"), vec![MarkerKind::Xxx]);
    }

    #[test]
    fn classifies_suppression_directives() {
        for text in [
            "//nolint:all",
            "# noqa: E501",
            "// eslint-disable-next-line no-console",
            "// @ts-ignore",
            "// prettier-ignore",
            "/* NOSONAR */",
            "# pylint: disable=missing-docstring",
            "// rustfmt::skip",
        ] {
            assert_eq!(classify_text(text), vec![MarkerKind::Suppression], "{text}");
        }
    }

    #[test]
    fn word_boundaries_reject_embedded_markers() {
        assert!(classify_text("// method todoist integration").is_empty());
        assert!(classify_text("// the fixmentor refused").is_empty());
        // `todo` at end-of-token before punctuation still hits.
        assert_eq!(classify_text("// todo."), vec![MarkerKind::Todo]);
        // Underscore is a word char: `my_todo` does not hit.
        assert!(classify_text("// my_todo_list").is_empty());
    }

    #[test]
    fn scan_emits_one_hit_per_kind() {
        let facts = vec![
            comment("// TODO: later"),
            comment("/* plain comment */"),
            Fact::File {
                path: "a.py".into(),
                language: "python".into(),
                provenance: Default::default(),
            },
        ];
        let hits = scan(facts);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, MarkerKind::Todo);
        assert_eq!(hits[0].entity.as_deref(), Some("f"));
    }
}
