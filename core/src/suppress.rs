//! Finding suppressions (capability catalog X28 first slice —
//! `docs/decisions/finding-suppressions.md`): project-configured
//! `[[suppress]]` rules that partition findings out of report
//! surfaces and CI-gate "new finding" computations.
//!
//! Suppression is strictly a *view-layer* filter: facts stay in the
//! store untouched, so `strata explain`/`dossier`/`export` still see
//! everything. Matching is conjunctive over the populated fields —
//! `finding` (required rule name: a finding fact-family type, or
//! `"diagnostic"` for the diagnostic family), `kind` (optional
//! diagnostic-kind narrowing), `entity` (optional case-insensitive
//! substring on the finding's entity text), and `until` (optional
//! expiry date; expired rules never match).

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
    /// Optional case-insensitive substring matched against the
    /// finding's entity text (function name / subject context).
    pub entity: Option<String>,
    /// Optional expiry date; the rule stops matching the day after.
    pub until: Option<Date>,
    /// Optional free-text rationale (issue link, owner, ...).
    pub note: Option<String>,
}

impl Suppression {
    /// Whether the rule is expired as of `today` (local date).
    pub fn expired(&self, today: Date) -> bool {
        self.until.is_some_and(|u| today > u)
    }

    /// Conjunctive match: `rule` is the fact-family name
    /// (`dead_store`, ...) or `"diagnostic"`; `diag_kind` is the
    /// diagnostic kind when `rule == "diagnostic"`; `entity_text` is
    /// the caller's display string for the finding's entity.
    pub fn matches(
        &self,
        rule: &str,
        diag_kind: Option<&str>,
        entity_text: &str,
        today: Date,
    ) -> bool {
        if self.expired(today) || self.finding != rule {
            return false;
        }
        if let Some(kind) = &self.kind {
            if diag_kind != Some(kind.as_str()) {
                return false;
            }
        }
        if let Some(entity) = &self.entity {
            if !entity_text.to_lowercase().contains(&entity.to_lowercase()) {
                return false;
            }
        }
        true
    }
}

/// Local date used for `until` expiry when the caller does not inject
/// one (production paths); tests pass an explicit `Date`.
pub fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

/// Partition `items` into `(active, suppressed)` by the first
/// matching suppression rule. `key` extracts `(rule, diag_kind,
/// entity_text)` per item; evaluation order follows `suppressions`
/// order but any match suppresses. Stable partition — relative order
/// is preserved within each side.
pub fn partition_suppressed<'a, T>(
    items: &'a [T],
    suppressions: &[Suppression],
    today: Date,
    key: impl Fn(&T) -> (String, Option<String>, String),
) -> (Vec<&'a T>, Vec<&'a T>) {
    let mut active = Vec::new();
    let mut suppressed = Vec::new();
    for item in items {
        let (rule, diag_kind, entity_text) = key(item);
        let hit = suppressions
            .iter()
            .any(|s| s.matches(&rule, diag_kind.as_deref(), &entity_text, today));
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
            entity: None,
            until: None,
            note: None,
        }
    }

    #[test]
    fn conjunctive_matching() {
        let today = Date::new(2026, 12, 13).unwrap();
        let s = Suppression {
            entity: Some("lib.rs::foo".into()),
            ..rule("dead_store")
        };
        assert!(s.matches("dead_store", None, "fn lib.rs::foo `x`", today));
        // Wrong rule.
        assert!(!s.matches("unused_variable", None, "fn lib.rs::foo `x`", today));
        // Entity substring is case-insensitive.
        assert!(s.matches("dead_store", None, "FN LIB.RS::FOO", today));
        // Entity mismatch.
        assert!(!s.matches("dead_store", None, "fn other.rs::bar", today));
    }

    #[test]
    fn kind_narrows_diagnostics() {
        let today = Date::new(2026, 12, 13).unwrap();
        let s = Suppression {
            kind: Some("parse_error".into()),
            ..rule("diagnostic")
        };
        assert!(s.matches("diagnostic", Some("parse_error"), "a.py", today));
        assert!(!s.matches("diagnostic", Some("syntax"), "a.py", today));
        // kind never matches non-diagnostic rules.
        assert!(!s.matches("dead_store", None, "x", today));
    }

    #[test]
    fn expiry_boundary() {
        let until = Date::new(2026, 12, 31).unwrap();
        let s = Suppression {
            until: Some(until),
            ..rule("dead_store")
        };
        assert!(s.matches("dead_store", None, "x", Date::new(2026, 12, 31).unwrap()));
        assert!(!s.matches("dead_store", None, "x", Date::new(2027, 1, 1).unwrap()));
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
        let (active, suppressed) = partition_suppressed(&items, &rules, today, |(t, f)| {
            (t.to_string(), None, f.to_string())
        });
        assert_eq!(active.len(), 1);
        assert_eq!(suppressed.len(), 2);
        assert_eq!(active[0].1, "g");
    }
}
