//! Variant/configuration dimension for facts (roadmap 2.7, audit F1/F3).
//!
//! A [`Variant`] is the set of configuration attributes under which a fact
//! holds: target platform, build type, enabled feature flags, and declared
//! language/tool versions. Facts are tagged with the variant(s) they hold
//! under — stored as a canonical JSON string in the fact store's `variant`
//! column — so analyses can run per-variant on demand or
//! platform-agnostically (union) without enumerating OS×feature
//! combinations.
//!
//! # Canonical form
//!
//! [`Variant::to_canonical_string`] emits deterministic JSON with fixed key
//! order and sorted collections, so two semantically equal variants always
//! produce identical strings (required for SQL equality matching). Empty
//! dimensions are omitted; the agnostic variant serializes to `{{}}`.
//!
//! # Current coverage
//!
//! The dimension, fact tagging, fact-store queries, `cfg(...)` predicate
//! parsing ([`crate::cfgexpr`]), and Rust data-flow variant derivation
//! exist. Call-graph/concept facts and build-configuration derivation
//! remain follow-up work.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

/// Configuration attributes under which a fact holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variant {
    /// Target platform name or triple (e.g. `linux`, `windows`,
    /// `aarch64-apple-darwin`). `None` = any platform.
    pub platform: Option<String>,
    /// Build type (e.g. `debug`, `release`). `None` = any.
    pub build_type: Option<String>,
    /// Enabled feature flags and cfg atoms. `feature = "x"` predicates
    /// lower to `x`; other cfg predicates use `key=value`, bare flag
    /// names, or canonical `any(...)`/`not(...)` atoms (see
    /// [`crate::cfgexpr`]). Empty = unconstrained.
    pub features: BTreeSet<String>,
    /// Declared language/tool versions active under this variant
    /// (e.g. `rust` -> `1.85`). Empty = unconstrained.
    pub versions: BTreeMap<String, String>,
}

impl Variant {
    /// The platform-agnostic variant: holds under every configuration.
    pub fn agnostic() -> Self {
        Variant::default()
    }

    /// A variant constrained only by target platform.
    pub fn platform(platform: impl Into<String>) -> Self {
        Variant {
            platform: Some(platform.into()),
            ..Variant::default()
        }
    }

    /// Constrain the build type.
    pub fn with_build_type(mut self, build_type: impl Into<String>) -> Self {
        self.build_type = Some(build_type.into());
        self
    }

    /// Enable a feature flag.
    pub fn with_feature(mut self, feature: impl Into<String>) -> Self {
        self.features.insert(feature.into());
        self
    }

    /// Pin a declared language/tool version.
    pub fn with_version(mut self, name: impl Into<String>, version: impl Into<String>) -> Self {
        self.versions.insert(name.into(), version.into());
        self
    }

    /// Whether this variant constrains nothing (holds everywhere).
    pub fn is_agnostic(&self) -> bool {
        self.platform.is_none()
            && self.build_type.is_none()
            && self.features.is_empty()
            && self.versions.is_empty()
    }

    /// Whether a fact tagged with this variant holds under the
    /// configuration described by `other`: every constraint set here must
    /// be satisfied by `other` (equal scalar values; `features` and
    /// `versions` subset-match). The agnostic variant allows everything.
    pub fn allows(&self, other: &Variant) -> bool {
        if let Some(p) = &self.platform {
            if other.platform.as_deref() != Some(p.as_str()) {
                return false;
            }
        }
        if let Some(b) = &self.build_type {
            if other.build_type.as_deref() != Some(b.as_str()) {
                return false;
            }
        }
        if !self.features.is_subset(&other.features) {
            return false;
        }
        self.versions
            .iter()
            .all(|(k, v)| other.versions.get(k) == Some(v))
    }

    /// Conjoin two constraint sets: the result holds only where both
    /// variants hold. Features are unioned and version maps are merged;
    /// returns `None` when scalar dimensions or same-named versions
    /// conflict.
    pub fn merge(&self, other: &Variant) -> Option<Variant> {
        let platform = match (&self.platform, &other.platform) {
            (Some(a), Some(b)) if a != b => return None,
            (Some(a), _) | (_, Some(a)) => Some(a.clone()),
            _ => None,
        };
        let build_type = match (&self.build_type, &other.build_type) {
            (Some(a), Some(b)) if a != b => return None,
            (Some(a), _) | (_, Some(a)) => Some(a.clone()),
            _ => None,
        };
        let mut versions = self.versions.clone();
        for (name, version) in &other.versions {
            if let Some(existing) = versions.get(name) {
                if existing != version {
                    return None;
                }
            } else {
                versions.insert(name.clone(), version.clone());
            }
        }
        Some(Variant {
            platform,
            build_type,
            features: self.features.union(&other.features).cloned().collect(),
            versions,
        })
    }

    /// Canonical JSON encoding: sorted keys and collections, empty
    /// dimensions omitted. Deterministic for equal variants.
    pub fn to_canonical_string(&self) -> String {
        let mut obj = serde_json::Map::new();
        if let Some(p) = &self.platform {
            obj.insert("platform".to_string(), p.clone().into());
        }
        if let Some(b) = &self.build_type {
            obj.insert("build_type".to_string(), b.clone().into());
        }
        if !self.features.is_empty() {
            obj.insert(
                "features".to_string(),
                self.features
                    .iter()
                    .map(|f| serde_json::Value::String(f.clone()))
                    .collect::<Vec<_>>()
                    .into(),
            );
        }
        if !self.versions.is_empty() {
            let mut versions = serde_json::Map::new();
            for (k, v) in &self.versions {
                versions.insert(k.clone(), v.clone().into());
            }
            obj.insert("versions".to_string(), versions.into());
        }
        serde_json::Value::Object(obj).to_string()
    }

    /// Parse a canonical string produced by [`Variant::to_canonical_string`].
    /// Returns `None` for malformed input.
    pub fn from_canonical_string(s: &str) -> Option<Variant> {
        let value: serde_json::Value = serde_json::from_str(s).ok()?;
        let obj = value.as_object()?;
        let mut variant = Variant::default();
        for (key, val) in obj {
            match key.as_str() {
                "platform" => variant.platform = Some(val.as_str()?.to_string()),
                "build_type" => variant.build_type = Some(val.as_str()?.to_string()),
                "features" => {
                    variant.features = val
                        .as_array()?
                        .iter()
                        .map(|f| f.as_str().map(str::to_string).ok_or(()))
                        .collect::<Result<BTreeSet<_>, _>>()
                        .ok()?;
                }
                "versions" => {
                    let map = val.as_object()?;
                    let mut versions = BTreeMap::new();
                    for (k, v) in map {
                        versions.insert(k.clone(), v.as_str()?.to_string());
                    }
                    variant.versions = versions;
                }
                _ => return None,
            }
        }
        Some(variant)
    }
}

impl fmt::Display for Variant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_canonical_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agnostic_serializes_to_empty_object() {
        assert_eq!(Variant::agnostic().to_canonical_string(), "{}");
        assert!(Variant::agnostic().is_agnostic());
    }

    #[test]
    fn canonical_string_is_deterministic() {
        let a = Variant::platform("linux")
            .with_feature("serde")
            .with_feature("derive")
            .with_version("rust", "1.85")
            .with_version("python", "3.12")
            .with_build_type("release");
        let b = Variant::platform("linux")
            .with_build_type("release")
            .with_version("python", "3.12")
            .with_version("rust", "1.85")
            .with_feature("derive")
            .with_feature("serde");
        assert_eq!(a, b);
        assert_eq!(a.to_canonical_string(), b.to_canonical_string());
        assert_eq!(
            a.to_canonical_string(),
            r#"{"build_type":"release","features":["derive","serde"],"platform":"linux","versions":{"python":"3.12","rust":"1.85"}}"#
        );
    }

    #[test]
    fn round_trips_through_canonical_string() {
        let v = Variant::platform("aarch64-apple-darwin")
            .with_build_type("debug")
            .with_feature("x")
            .with_version("go", "1.22");
        let parsed = Variant::from_canonical_string(&v.to_canonical_string()).unwrap();
        assert_eq!(parsed, v);
    }

    #[test]
    fn rejects_malformed_strings() {
        assert!(Variant::from_canonical_string("not json").is_none());
        assert!(Variant::from_canonical_string("[]").is_none());
        assert!(Variant::from_canonical_string(r#"{"bogus":1}"#).is_none());
        assert!(Variant::from_canonical_string(r#"{"features":"x"}"#).is_none());
    }

    #[test]
    fn allows_checks_constraint_satisfaction() {
        let fact_variant = Variant::platform("linux").with_feature("serde");
        let matching = Variant::platform("linux")
            .with_feature("serde")
            .with_feature("extra");
        let wrong_platform = Variant::platform("windows").with_feature("serde");
        let missing_feature = Variant::platform("linux");
        assert!(fact_variant.allows(&matching));
        assert!(fact_variant.allows(&fact_variant));
        assert!(!fact_variant.allows(&wrong_platform));
        assert!(!fact_variant.allows(&missing_feature));
        assert!(Variant::agnostic().allows(&wrong_platform));
        assert!(!fact_variant.allows(&Variant::agnostic()));
    }

    #[test]
    fn merge_conjoins_constraints() {
        let invocation = Variant::platform("linux")
            .with_build_type("release")
            .with_feature("serde")
            .with_version("rust", "1.85");
        let cfg = Variant::agnostic()
            .with_feature("unix")
            .with_version("python", "3.12");
        let merged = invocation.merge(&cfg).unwrap();
        assert_eq!(merged.platform.as_deref(), Some("linux"));
        assert_eq!(merged.build_type.as_deref(), Some("release"));
        assert!(merged.features.contains("serde"));
        assert!(merged.features.contains("unix"));
        assert_eq!(
            merged.versions.get("rust").map(String::as_str),
            Some("1.85")
        );
        assert_eq!(
            merged.versions.get("python").map(String::as_str),
            Some("3.12")
        );

        assert!(Variant::platform("linux")
            .merge(&Variant::platform("windows"))
            .is_none());
        assert!(Variant::agnostic()
            .with_version("rust", "1.85")
            .merge(&Variant::agnostic().with_version("rust", "1.86"))
            .is_none());
    }

    #[test]
    fn display_matches_canonical() {
        let v = Variant::platform("windows");
        assert_eq!(v.to_string(), v.to_canonical_string());
    }
}
