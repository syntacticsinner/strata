//! Analysis profiles (roadmap 2D/D5 first slice;
//! `docs/decisions/analysis-orchestration.md` §1).
//!
//! A profile is a named selection of analysis passes, precision, and
//! budgets — not a fast/slow toggle. Today the only dimension profiles
//! vary is the data-flow analysis set `strata analyze --with-dataflow`
//! runs; pass-set, precision, caching, and budget distinctions land as
//! expensive passes arrive. The selected profile is recorded in fact
//! provenance (`configuration`) so stored facts are reproducible.
//!
//! Profile names match the decision record: `editor` (low latency,
//! partial results), `cli` (balanced default), `ci` (reproducible /
//! baseline-comparable), `corpus` (max measurable coverage), and
//! `deep` (expensive on-demand).

use crate::dataflow::ANALYSES;

/// Fast editor-oriented subset: the cheapest intraprocedural
/// analyses most useful while editing. Everything else stays opt-in.
const EDITOR_ANALYSES: &[&str] = &[
    "reaching-definitions",
    "liveness",
    "dead-stores",
    "unused-variables",
    "unreachable-blocks",
];

/// Named analysis profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalysisProfile {
    /// Low latency, partial results — the fast intraprocedural set.
    Editor,
    /// Balanced default — every analysis currently shipped.
    Cli,
    /// Reproducible, baseline-comparable — every deterministic
    /// analysis (all current analyses are deterministic).
    Ci,
    /// Max measurable coverage for corpus runs.
    Corpus,
    /// Expensive on-demand depth — every current analysis plus
    /// future path/context-sensitive passes.
    Deep,
}

/// Static metadata for one profile.
pub struct ProfileInfo {
    /// The profile this record describes.
    pub profile: AnalysisProfile,
    /// Canonical profile name (the `--profile` argument value).
    pub name: &'static str,
    /// One-line description of what the profile selects.
    pub summary: &'static str,
}

/// All known profiles, in declaration order.
pub const PROFILES: &[ProfileInfo] = &[
    ProfileInfo {
        profile: AnalysisProfile::Editor,
        name: "editor",
        summary: "low latency, partial results — fast intraprocedural analyses only",
    },
    ProfileInfo {
        profile: AnalysisProfile::Cli,
        name: "cli",
        summary: "balanced default — every shipped analysis",
    },
    ProfileInfo {
        profile: AnalysisProfile::Ci,
        name: "ci",
        summary: "reproducible, baseline-comparable — every deterministic analysis",
    },
    ProfileInfo {
        profile: AnalysisProfile::Corpus,
        name: "corpus",
        summary: "max measurable coverage for corpus runs",
    },
    ProfileInfo {
        profile: AnalysisProfile::Deep,
        name: "deep",
        summary: "expensive on-demand depth — every current analysis plus future deep passes",
    },
];

impl AnalysisProfile {
    /// Parse a profile name (`editor`, `cli`, `ci`, `corpus`, `deep`).
    pub fn parse(name: &str) -> Option<Self> {
        PROFILES.iter().find(|p| p.name == name).map(|p| p.profile)
    }

    /// Canonical profile name.
    pub fn name(self) -> &'static str {
        PROFILES
            .iter()
            .find(|p| p.profile == self)
            .map(|p| p.name)
            .unwrap_or("cli")
    }

    /// Static metadata record for this profile.
    pub fn info(self) -> &'static ProfileInfo {
        PROFILES
            .iter()
            .find(|p| p.profile == self)
            .expect("every AnalysisProfile has a PROFILES entry")
    }

    /// The data-flow analysis names this profile selects for
    /// `strata analyze --with-dataflow`. Only `editor` narrows the set
    /// today; the other profiles run every shipped analysis until
    /// expensive passes give them distinct budgets.
    pub fn dataflow_analyses(self) -> &'static [&'static str] {
        match self {
            AnalysisProfile::Editor => EDITOR_ANALYSES,
            _ => ANALYSES,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accepts_every_profile_name() {
        for info in PROFILES {
            assert_eq!(AnalysisProfile::parse(info.name), Some(info.profile));
        }
        assert_eq!(AnalysisProfile::parse("nope"), None);
        assert_eq!(AnalysisProfile::parse(""), None);
    }

    #[test]
    fn profile_names_are_unique() {
        let mut names: Vec<&str> = PROFILES.iter().map(|p| p.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), PROFILES.len());
    }

    #[test]
    fn editor_subset_is_valid_analyses() {
        for a in EDITOR_ANALYSES {
            assert!(ANALYSES.contains(a), "editor analysis {a} not in ANALYSES");
        }
        assert!(EDITOR_ANALYSES.len() < ANALYSES.len());
    }

    #[test]
    fn non_editor_profiles_run_all_analyses() {
        for p in [
            AnalysisProfile::Cli,
            AnalysisProfile::Ci,
            AnalysisProfile::Corpus,
            AnalysisProfile::Deep,
        ] {
            assert_eq!(p.dataflow_analyses(), ANALYSES);
        }
    }
}
