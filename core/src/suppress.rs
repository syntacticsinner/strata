//! Finding suppressions (capability catalog X28 —
//! `docs/decisions/finding-suppressions.md`): project-configured
//! `[[suppress]]` rules that partition findings out of report
//! surfaces and CI-gate "new finding" computations.
//!
//! Suppression is strictly a *view-layer* filter: facts stay in the
//! store untouched, so `strata explain`/`dossier`/`export` still see
//! everything. Matching is conjunctive over the populated fields —
//! `finding` (required rule name: a finding fact-family type, or
//! `"diagnostic"` for the diagnostic family), `kind` (optional
//! diagnostic-kind narrowing), `rule_id` (optional exact match on a
//! diagnostic's stable rule id — `F401`, `E0106`,
//! `rust.parse.unexpected-token`, ...), `entity` (optional
//! case-insensitive substring on the finding's entity text), `path`
//! (optional glob on the finding's recorded source path), and `until`
//! (optional expiry date; expired rules never match).

use jiff::civil::Date;

/// One parsed `[[suppress]]` rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suppression {
    /// Rule name: a finding fact-family type (`dead_store`,
    /// `tainted_use`, ...) or `"diagnostic"`.
    pub finding: String,
    /// Optional diagnostic-kind narrowing — only meaningful with
    /// `finding = "diagnostic"`.
    pub kind: Option<String>,
    /// Optional exact-match diagnostic rule id (`F401`, `E0106`,
    /// `no-unused-vars`, `rust.parse.unexpected-token`, ...) — only
    /// meaningful with `finding = "diagnostic"`.
    pub rule_id: Option<String>,
    /// Optional case-insensitive substring matched against the
    /// finding's entity text (function name / subject context).
    pub entity: Option<String>,
    /// Optional glob matched against the finding's recorded source
    /// path (fact provenance `source`, relativized to the config
    /// root when absolute). `*`/`?` do not cross `/`; `**` does.
    /// A pattern without `/` matches the file's basename; a pattern
    /// with `/` matches the whole path from its start (leading `/`
    /// or `./` ignored — write `**/`-prefixed patterns to match
    /// suffixes).
    pub path: Option<String>,
    /// Optional expiry date; the rule stops matching the day after.
    pub until: Option<Date>,
    /// Optional free-text rationale (issue link, owner, ...).
    pub note: Option<String>,
}

/// Fields a [`Suppression`] rule matches against for one finding.
#[derive(Debug, Default)]
pub struct MatchFields {
    /// Fact-family name (`dead_store`, ...) or `"diagnostic"`.
    pub rule: String,
    /// Diagnostic kind when `rule == "diagnostic"`.
    pub diag_kind: Option<String>,
    /// Diagnostic rule id when `rule == "diagnostic"`.
    pub rule_id: Option<String>,
    /// Display string for the finding's entity (function, subject,
    /// qualifier).
    pub entity_text: String,
    /// The finding's recorded source path (provenance `source`),
    /// relativized to the config root when possible.
    pub path: Option<String>,
}

impl Suppression {
    /// Whether the rule is expired as of `today` (local date).
    pub fn expired(&self, today: Date) -> bool {
        self.until.is_some_and(|u| today > u)
    }

    /// Conjunctive match over the populated fields of `m`.
    pub fn matches(&self, m: &MatchFields, today: Date) -> bool {
        if self.expired(today) || self.finding != m.rule {
            return false;
        }
        if let Some(kind) = &self.kind {
            if m.diag_kind.as_deref() != Some(kind.as_str()) {
                return false;
            }
        }
        if let Some(rule_id) = &self.rule_id {
            if m.rule_id.as_deref() != Some(rule_id.as_str()) {
                return false;
            }
        }
        if let Some(entity) = &self.entity {
            if !m
                .entity_text
                .to_lowercase()
                .contains(&entity.to_lowercase())
            {
                return false;
            }
        }
        if let Some(pattern) = &self.path {
            match m.path.as_deref() {
                Some(p) if path_glob_match(pattern, p) => {}
                _ => return false,
            }
        }
        true
    }
}

/// Match `pattern` against `path` with the glob syntax documented on
/// [`Suppression::path`]. Both sides are normalized (`\` → `/`,
/// leading `./` and `/` stripped) before matching.
pub fn path_glob_match(pattern: &str, path: &str) -> bool {
    let normalize = |s: &str| {
        s.replace('\\', "/")
            .trim_start_matches("./")
            .trim_start_matches('/')
            .to_string()
    };
    let pattern = normalize(pattern);
    let path = normalize(path);
    if pattern.is_empty() || path.is_empty() {
        return false;
    }
    if !pattern.contains('/') {
        let base = path.rsplit('/').next().unwrap_or(path.as_str());
        return glob_match(&pattern, base);
    }
    glob_match(&pattern, &path)
}

/// Recursive glob matcher over `*` (any run of non-`/` chars), `?`
/// (one non-`/` char), and `**` (any run including `/`; a `**/`
/// prefix also matches zero directories).
fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    glob_at(&p, &t)
}

fn glob_at(p: &[char], t: &[char]) -> bool {
    match p.first() {
        None => t.is_empty(),
        Some('*') => {
            let mut stars = 0;
            while stars < p.len() && p[stars] == '*' {
                stars += 1;
            }
            let rest = &p[stars..];
            if stars >= 2 {
                // `**` crosses `/`. A `**/` also matches zero
                // directories, so try the remainder after the slash
                // at the current position first.
                if rest.first() == Some(&'/') && glob_at(&rest[1..], t) {
                    return true;
                }
                (0..=t.len()).any(|k| glob_at(rest, &t[k..]))
            } else {
                // `*` stops at `/`: try every prefix length up to the
                // next separator.
                let mut k = 0;
                loop {
                    if glob_at(rest, &t[k..]) {
                        return true;
                    }
                    if k >= t.len() || t[k] == '/' {
                        return false;
                    }
                    k += 1;
                }
            }
        }
        Some('?') => !t.is_empty() && t[0] != '/' && glob_at(&p[1..], &t[1..]),
        Some(&c) => !t.is_empty() && t[0] == c && glob_at(&p[1..], &t[1..]),
    }
}

/// Local date used for `until` expiry when the caller does not inject
/// one (production paths); tests pass an explicit `Date`.
pub fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

/// Partition `items` into `(active, suppressed)` by the first
/// matching suppression rule. `key` extracts the [`MatchFields`] per
/// item; evaluation order follows `suppressions` order but any match
/// suppresses. Stable partition — relative order is preserved within
/// each side.
pub fn partition_suppressed<'a, T>(
    items: &'a [T],
    suppressions: &[Suppression],
    today: Date,
    key: impl Fn(&'a T) -> MatchFields,
) -> (Vec<&'a T>, Vec<&'a T>) {
    let mut active = Vec::new();
    let mut suppressed = Vec::new();
    for item in items {
        let fields = key(item);
        let hit = suppressions.iter().any(|s| s.matches(&fields, today));
        if hit {
            suppressed.push(item);
        } else {
            active.push(item);
        }
    }
    (active, suppressed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(finding: &str) -> Suppression {
        Suppression {
            finding: finding.into(),
            kind: None,
            rule_id: None,
            entity: None,
            path: None,
            until: None,
            note: None,
        }
    }

    fn fields(rule: &str, entity: &str) -> MatchFields {
        MatchFields {
            rule: rule.into(),
            diag_kind: None,
            rule_id: None,
            entity_text: entity.into(),
            path: None,
        }
    }

    #[test]
    fn conjunctive_matching() {
        let today = Date::new(2026, 12, 13).unwrap();
        let s = Suppression {
            entity: Some("lib.rs::foo".into()),
            ..rule("dead_store")
        };
        assert!(s.matches(&fields("dead_store", "fn lib.rs::foo `x`"), today));
        // Wrong rule.
        assert!(!s.matches(&fields("unused_variable", "fn lib.rs::foo `x`"), today));
        // Entity substring is case-insensitive.
        assert!(s.matches(&fields("dead_store", "FN LIB.RS::FOO"), today));
        // Entity mismatch.
        assert!(!s.matches(&fields("dead_store", "fn other.rs::bar"), today));
    }

    #[test]
    fn kind_narrows_diagnostics() {
        let today = Date::new(2026, 12, 13).unwrap();
        let s = Suppression {
            kind: Some("parse_error".into()),
            ..rule("diagnostic")
        };
        assert!(s.matches(
            &MatchFields {
                diag_kind: Some("parse_error".into()),
                ..fields("diagnostic", "a.py")
            },
            today
        ));
        assert!(!s.matches(
            &MatchFields {
                diag_kind: Some("syntax".into()),
                ..fields("diagnostic", "a.py")
            },
            today
        ));
        // kind never matches non-diagnostic rules.
        assert!(!s.matches(&fields("dead_store", "x"), today));
    }

    #[test]
    fn rule_id_exact_match() {
        let today = Date::new(2026, 12, 13).unwrap();
        let s = Suppression {
            rule_id: Some("F401".into()),
            ..rule("diagnostic")
        };
        assert!(s.matches(
            &MatchFields {
                rule_id: Some("F401".into()),
                ..fields("diagnostic", "a.py")
            },
            today
        ));
        // Different id, prefix-only id, and missing id all fail.
        assert!(!s.matches(
            &MatchFields {
                rule_id: Some("F841".into()),
                ..fields("diagnostic", "a.py")
            },
            today
        ));
        assert!(!s.matches(
            &MatchFields {
                rule_id: Some("F40".into()),
                ..fields("diagnostic", "a.py")
            },
            today
        ));
        assert!(!s.matches(&fields("diagnostic", "a.py"), today));
        // rule_id never matches non-diagnostic rules.
        assert!(!s.matches(&fields("dead_store", "x"), today));
    }

    #[test]
    fn expiry_boundary() {
        let until = Date::new(2026, 12, 31).unwrap();
        let s = Suppression {
            until: Some(until),
            ..rule("dead_store")
        };
        assert!(s.matches(&fields("dead_store", "x"), Date::new(2026, 12, 31).unwrap()));
        assert!(!s.matches(&fields("dead_store", "x"), Date::new(2027, 1, 1).unwrap()));
    }

    #[test]
    fn path_glob_semantics() {
        // `*` stays within a component; `**` crosses directories.
        assert!(path_glob_match("*.rs", "src/foo.rs"));
        assert!(path_glob_match("src/*.rs", "src/foo.rs"));
        assert!(!path_glob_match("src/*.rs", "src/deep/foo.rs"));
        assert!(path_glob_match("src/**", "src/deep/foo.rs"));
        assert!(path_glob_match("**/vendor/**", "a/vendor/b/c.py"));
        assert!(path_glob_match("a/**/b", "a/b"));
        assert!(path_glob_match("a/**/b", "a/x/y/b"));
        assert!(!path_glob_match("a/**/b", "a/x/y/c"));
        assert!(path_glob_match("?.rs", "x.rs"));
        assert!(!path_glob_match("?.rs", "xy.rs"));
        // Leading `./` and `/` are ignored.
        assert!(path_glob_match("/src/**", "./src/a.rs"));
        // Absolute-looking leftovers still match via `**/`.
        assert!(path_glob_match("**/foo.rs", "/repo/src/foo.rs"));
    }

    #[test]
    fn path_field_gates_match() {
        let today = Date::new(2026, 12, 13).unwrap();
        let s = Suppression {
            path: Some("legacy/**".into()),
            ..rule("dead_store")
        };
        assert!(s.matches(
            &MatchFields {
                path: Some("legacy/old.rs".into()),
                ..fields("dead_store", "x")
            },
            today
        ));
        assert!(!s.matches(
            &MatchFields {
                path: Some("src/new.rs".into()),
                ..fields("dead_store", "x")
            },
            today
        ));
        // A missing path never satisfies a path-scoped rule.
        assert!(!s.matches(&fields("dead_store", "x"), today));
    }

    #[test]
    fn partition_splits_and_preserves_order() {
        let today = Date::new(2026, 12, 13).unwrap();
        let rules = vec![rule("dead_store")];
        let items = vec![
            ("dead_store", "f"),
            ("unused_variable", "g"),
            ("dead_store", "h"),
        ];
        let (active, suppressed) =
            partition_suppressed(&items, &rules, today, |(t, f)| MatchFields {
                rule: t.to_string(),
                diag_kind: None,
                rule_id: None,
                entity_text: f.to_string(),
                path: None,
            });
        assert_eq!(active.len(), 1);
        assert_eq!(suppressed.len(), 2);
        assert_eq!(active[0].1, "g");
    }
}
