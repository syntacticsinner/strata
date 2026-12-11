//! Semantic diff: compare two project revisions at the entity level.
//!
//! First increment of roadmap item 1.10 (version-to-version semantic
//! comparison). A [`SemanticSnapshot`] is a normalized set of semantic
//! entities — symbols with signatures, build targets with expanded
//! prerequisites and recipes, generated artifacts, and concept
//! classifications — captured from one revision. [`diff_snapshots`]
//! reports added, removed, and modified entities.
//!
//! This is deliberately *not* a text diff: positions and formatting are
//! excluded. [`SymbolRecord::body_fingerprint`] captures each symbol's
//! comment-masked, whitespace-normalized source span, so body-only
//! changes surface as modified symbols while comment- and
//! formatting-only edits stay invisible (see
//! `docs/development/implementation-roadmap.md` 1.10).

use serde::Serialize;
use std::collections::BTreeMap;

/// A declared symbol at one revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SymbolRecord {
    /// Stable identity, e.g. `app/src/lib.rs::function:transform_record`.
    pub id: String,
    pub name: String,
    /// Display kind ("function", "class", ...).
    pub kind: String,
    /// Repo-relative file path.
    pub file: String,
    /// Normalized signature (parameters + return type for functions).
    pub signature: String,
    /// Kind-specific detail (impl self type, use path, ...).
    pub detail: String,
    /// FNV-1a fingerprint (hex) of the symbol's source span with
    /// comments masked and whitespace collapsed — captures body-level
    /// changes the signature does not. `None` when the source text was
    /// unavailable at snapshot time.
    pub body_fingerprint: Option<String>,
}

/// A build target at one revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TargetRecord {
    pub name: String,
    /// Expanded prerequisites.
    pub prerequisites: Vec<String>,
    /// Expanded recipe lines.
    pub recipe: Vec<String>,
    pub phony: bool,
}

/// A generated artifact at one revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ArtifactRecord {
    pub output_path: String,
    pub generator: String,
    pub inputs: Vec<String>,
    pub config_vars: Vec<String>,
}

/// A canonical build-model entity at one revision (roadmap 2B diff
/// participation): a `BuildProject` unit/target/edge/package/command/
/// variant-source record. `data` is the entity's canonical JSON with
/// project ids and root paths relativized to the snapshot root, so
/// revisions checked out at different absolute paths still compare
/// equal when their build models match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BuildEntityRecord {
    /// Stable id: `<family>:<project-key>:<discriminator>`.
    pub id: String,
    /// Entity family: `unit`, `target`, `edge`, `package`, `command`,
    /// or `variant-source`.
    pub family: &'static str,
    /// Canonical JSON serialization of the entity.
    pub data: String,
}

/// A concept classification at one revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ClassificationRecord {
    pub entity_id: String,
    pub concept: String,
    /// "match" | "candidate" | "rejected".
    pub verdict: String,
}

/// The discovered project config (`strata.toml`) at one revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConfigRecord {
    /// Config file path relative to the scanned root when possible.
    pub path: String,
    /// FNV-1a fingerprint of the raw file contents.
    pub fingerprint: u64,
    /// Canonical serialization of the modeled config fields (one
    /// `key: value` per line), so semantic config changes are
    /// distinguishable from formatting/comment-only edits.
    pub canonical: String,
}

impl ConfigRecord {
    /// Capture the config state for a snapshot. `root` is the scanned
    /// repository root used to relativize `path`.
    pub fn capture(config: &crate::config::ProjectConfig, root: &std::path::Path) -> Self {
        let path = config
            .path
            .strip_prefix(root)
            .unwrap_or(&config.path)
            .display()
            .to_string();
        let mut lines = [
            format!(
                "global: {}",
                config
                    .global_source
                    .as_ref()
                    .map(|(p, fp)| format!("{}@{:016x}", p.display(), fp))
                    .unwrap_or_else(|| "-".to_string())
            ),
            format!("schema_version: {}", config.schema_version),
            format!("root_marker: {}", config.root_marker),
            format!(
                "scan.extra_excludes: {}",
                config.scan_extra_excludes.join(", ")
            ),
            format!("scan.include_generated: {}", config.scan_include_generated),
            format!(
                "scan.generated_dirs: {}",
                config.scan_generated_dirs.join(", ")
            ),
            format!(
                "analysis.default_variant: {}",
                config
                    .analysis_default_variant
                    .as_ref()
                    .map(|v| v.to_canonical_string())
                    .unwrap_or_else(|| "-".to_string())
            ),
            format!(
                "analysis.enabled: {}",
                config
                    .analysis_enabled
                    .as_ref()
                    .map(|l| l.join(", "))
                    .unwrap_or_else(|| "-".to_string())
            ),
        ];
        lines.sort();
        ConfigRecord {
            path,
            fingerprint: config.fingerprint(),
            canonical: lines.join("\n"),
        }
    }
}

/// The semantic content of one project revision.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SemanticSnapshot {
    pub symbols: Vec<SymbolRecord>,
    pub targets: Vec<TargetRecord>,
    pub artifacts: Vec<ArtifactRecord>,
    /// Canonical `BuildProject` entities (all lowered build systems,
    /// not just Makefiles).
    #[serde(default)]
    pub build_entities: Vec<BuildEntityRecord>,
    pub classifications: Vec<ClassificationRecord>,
    /// Discovered `strata.toml`, when present.
    pub config: Option<ConfigRecord>,
}

/// What kind of change was observed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    Added,
    Removed,
    Modified,
}

impl ChangeKind {
    pub fn marker(self) -> &'static str {
        match self {
            ChangeKind::Added => "+",
            ChangeKind::Removed => "-",
            ChangeKind::Modified => "~",
        }
    }
}

/// One semantic change between two revisions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub kind: ChangeKind,
    /// Domain: "symbol" | "build-target" | "generated-artifact" | "classification".
    pub domain: &'static str,
    /// Stable entity id.
    pub id: String,
    /// Human-readable explanation (empty for pure adds/removes).
    pub detail: String,
}

/// Aggregate counts for reporting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct DiffSummary {
    pub added: usize,
    pub removed: usize,
    pub modified: usize,
}

/// The result of comparing two snapshots.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SemanticDiff {
    pub changes: Vec<Change>,
    pub summary: DiffSummary,
}

/// Compare two semantic snapshots. Output is sorted by domain then id for
/// deterministic reporting.
pub fn diff_snapshots(before: &SemanticSnapshot, after: &SemanticSnapshot) -> SemanticDiff {
    let mut changes = Vec::new();

    diff_domain(
        "symbol",
        before
            .symbols
            .iter()
            .map(|s| (s.id.clone(), s.clone()))
            .collect(),
        after
            .symbols
            .iter()
            .map(|s| (s.id.clone(), s.clone()))
            .collect(),
        |b, a| {
            let mut parts = Vec::new();
            if b.signature != a.signature {
                parts.push(format!(
                    "signature: {:?} -> {:?}",
                    truncate(&b.signature),
                    truncate(&a.signature)
                ));
            }
            if b.detail != a.detail {
                parts.push(format!(
                    "detail: {:?} -> {:?}",
                    truncate(&b.detail),
                    truncate(&a.detail)
                ));
            }
            // Report a body change only when nothing else differs, so a
            // signature edit does not also read as a body edit (the
            // fingerprint covers the whole declaration span).
            if parts.is_empty() && b.body_fingerprint != a.body_fingerprint {
                parts.push("body changed".to_string());
            }
            parts.join("; ")
        },
        &mut changes,
    );

    diff_domain(
        "build-target",
        before
            .targets
            .iter()
            .map(|t| (t.name.clone(), t.clone()))
            .collect(),
        after
            .targets
            .iter()
            .map(|t| (t.name.clone(), t.clone()))
            .collect(),
        |b, a| {
            let mut parts = Vec::new();
            if b.prerequisites != a.prerequisites {
                parts.push(format!(
                    "prerequisites: [{}] -> [{}]",
                    b.prerequisites.join(", "),
                    a.prerequisites.join(", ")
                ));
            }
            if b.recipe != a.recipe {
                parts.push(format!(
                    "recipe: [{}] -> [{}]",
                    b.recipe.join(" | "),
                    a.recipe.join(" | ")
                ));
            }
            if b.phony != a.phony {
                parts.push("phony flag changed".to_string());
            }
            parts.join("; ")
        },
        &mut changes,
    );

    diff_domain(
        "build-model",
        before
            .build_entities
            .iter()
            .map(|e| (e.id.clone(), e.clone()))
            .collect(),
        after
            .build_entities
            .iter()
            .map(|e| (e.id.clone(), e.clone()))
            .collect(),
        |b, a| build_entity_change_detail(&b.data, &a.data),
        &mut changes,
    );

    diff_domain(
        "generated-artifact",
        before
            .artifacts
            .iter()
            .map(|a| (a.output_path.clone(), a.clone()))
            .collect(),
        after
            .artifacts
            .iter()
            .map(|a| (a.output_path.clone(), a.clone()))
            .collect(),
        |b, a| {
            let mut parts = Vec::new();
            if b.generator != a.generator {
                parts.push(format!("generator: {} -> {}", b.generator, a.generator));
            }
            if b.inputs != a.inputs {
                parts.push(format!(
                    "inputs: [{}] -> [{}]",
                    b.inputs.join(", "),
                    a.inputs.join(", ")
                ));
            }
            if b.config_vars != a.config_vars {
                parts.push(format!(
                    "config vars: [{}] -> [{}]",
                    b.config_vars.join(", "),
                    a.config_vars.join(", ")
                ));
            }
            parts.join("; ")
        },
        &mut changes,
    );

    diff_domain(
        "classification",
        before
            .classifications
            .iter()
            .map(|c| (format!("{}:{}", c.concept, c.entity_id), c.clone()))
            .collect(),
        after
            .classifications
            .iter()
            .map(|c| (format!("{}:{}", c.concept, c.entity_id), c.clone()))
            .collect(),
        |b, a| {
            if b.verdict != a.verdict {
                format!("verdict: {} -> {}", b.verdict, a.verdict)
            } else {
                String::new()
            }
        },
        &mut changes,
    );

    // Project config: added/removed when discovery differs, modified
    // when the fingerprint or modeled fields changed.
    match (&before.config, &after.config) {
        (Some(b), Some(a)) if b != a => changes.push(Change {
            kind: ChangeKind::Modified,
            domain: "project-config",
            id: a.path.clone(),
            detail: config_change_detail(b, a),
        }),
        (None, Some(a)) => changes.push(Change {
            kind: ChangeKind::Added,
            domain: "project-config",
            id: a.path.clone(),
            detail: String::new(),
        }),
        (Some(b), None) => changes.push(Change {
            kind: ChangeKind::Removed,
            domain: "project-config",
            id: b.path.clone(),
            detail: String::new(),
        }),
        _ => {}
    }

    changes.sort_by(|a, b| {
        a.domain
            .cmp(b.domain)
            .then_with(|| a.id.cmp(&b.id))
            .then_with(|| a.kind.marker().cmp(b.kind.marker()))
    });

    let mut summary = DiffSummary::default();
    for c in &changes {
        match c.kind {
            ChangeKind::Added => summary.added += 1,
            ChangeKind::Removed => summary.removed += 1,
            ChangeKind::Modified => summary.modified += 1,
        }
    }

    SemanticDiff { changes, summary }
}

/// Diff one keyed domain: entities present only in `after` are added, only
/// in `before` are removed, in both but unequal per `describe_change` are
/// modified.
fn diff_domain<T: PartialEq>(
    domain: &'static str,
    before: BTreeMap<String, T>,
    after: BTreeMap<String, T>,
    describe_change: impl Fn(&T, &T) -> String,
    changes: &mut Vec<Change>,
) {
    for (id, new) in &after {
        match before.get(id) {
            None => changes.push(Change {
                kind: ChangeKind::Added,
                domain,
                id: id.clone(),
                detail: String::new(),
            }),
            Some(old) if old != new => {
                let detail = describe_change(old, new);
                if !detail.is_empty() {
                    changes.push(Change {
                        kind: ChangeKind::Modified,
                        domain,
                        id: id.clone(),
                        detail,
                    });
                }
            }
            _ => {}
        }
    }
    for id in before.keys() {
        if !after.contains_key(id) {
            changes.push(Change {
                kind: ChangeKind::Removed,
                domain,
                id: id.clone(),
                detail: String::new(),
            });
        }
    }
}

/// Human-readable detail for a modified canonical build entity:
/// lists the top-level JSON fields whose values differ (e.g.
/// `sources`, `outputs`, `spec`).
fn build_entity_change_detail(before: &str, after: &str) -> String {
    let (Ok(b), Ok(a)) = (
        serde_json::from_str::<serde_json::Value>(before),
        serde_json::from_str::<serde_json::Value>(after),
    ) else {
        return if before == after {
            String::new()
        } else {
            "payload changed".to_string()
        };
    };
    let changed_keys = |x: &serde_json::Value, y: &serde_json::Value| -> Vec<String> {
        let mut keys: Vec<String> = x
            .as_object()
            .map(|o| o.keys().cloned().collect())
            .unwrap_or_default();
        if let Some(o) = y.as_object() {
            for k in o.keys() {
                if !keys.contains(k) {
                    keys.push(k.clone());
                }
            }
        }
        keys.sort();
        keys.into_iter().filter(|k| x.get(k) != y.get(k)).collect()
    };
    let keys = changed_keys(&b, &a);
    if keys.is_empty() {
        String::new()
    } else {
        format!("changed: {}", keys.join(", "))
    }
}

/// Human-readable detail for a modified project config: names the
/// differing modeled fields when the canonical content changed, or
/// notes a non-semantic (formatting/comment) edit otherwise.
fn config_change_detail(b: &ConfigRecord, a: &ConfigRecord) -> String {
    if b.canonical == a.canonical {
        return format!(
            "fingerprint {:016x} -> {:016x} (modeled fields unchanged)",
            b.fingerprint, a.fingerprint
        );
    }
    let b_lines: std::collections::BTreeSet<&str> = b.canonical.lines().collect();
    let a_lines: std::collections::BTreeSet<&str> = a.canonical.lines().collect();
    let mut diffs: Vec<String> = b_lines
        .symmetric_difference(&a_lines)
        .take(4)
        .map(|l| l.to_string())
        .collect();
    diffs.sort();
    let mut detail = format!(
        "fingerprint {:016x} -> {:016x}; ",
        b.fingerprint, a.fingerprint
    );
    detail.push_str(&diffs.join(" | "));
    if b_lines.symmetric_difference(&a_lines).count() > 4 {
        detail.push_str(", ...");
    }
    detail
}

/// Truncate long values for readable change details.
fn truncate(s: &str) -> String {
    const MAX: usize = 80;
    if s.chars().count() <= MAX {
        s.to_string()
    } else {
        format!("{}...", s.chars().take(MAX).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbol(id: &str, name: &str, sig: &str) -> SymbolRecord {
        SymbolRecord {
            id: id.to_string(),
            name: name.to_string(),
            kind: "function".to_string(),
            file: "src/lib.rs".to_string(),
            signature: sig.to_string(),
            detail: String::new(),
            body_fingerprint: None,
        }
    }

    #[test]
    fn detects_added_removed_and_modified_symbols() {
        let before = SemanticSnapshot {
            symbols: vec![
                symbol("src/lib.rs::function:old", "old", "(a: &str)"),
                symbol("src/lib.rs::function:keep", "keep", "()"),
                symbol("src/lib.rs::function:changed", "changed", "(x: i32)"),
            ],
            ..Default::default()
        };
        let after = SemanticSnapshot {
            symbols: vec![
                symbol("src/lib.rs::function:keep", "keep", "()"),
                symbol("src/lib.rs::function:changed", "changed", "(x: i64)"),
                symbol("src/lib.rs::function:new", "new", "()"),
            ],
            ..Default::default()
        };

        let diff = diff_snapshots(&before, &after);
        assert_eq!(diff.summary.added, 1);
        assert_eq!(diff.summary.removed, 1);
        assert_eq!(diff.summary.modified, 1);

        let added = diff.changes.iter().find(|c| c.id.contains("new")).unwrap();
        assert_eq!(added.kind, ChangeKind::Added);

        let modified = diff
            .changes
            .iter()
            .find(|c| c.id.contains("changed"))
            .unwrap();
        assert_eq!(modified.kind, ChangeKind::Modified);
        assert!(modified.detail.contains("signature"));
    }

    #[test]
    fn identical_snapshots_produce_no_changes() {
        let snap = SemanticSnapshot {
            symbols: vec![symbol("a::function:f", "f", "()")],
            ..Default::default()
        };
        let diff = diff_snapshots(&snap, &snap);
        assert!(diff.changes.is_empty());
        assert_eq!(diff.summary, DiffSummary::default());
    }

    #[test]
    fn detects_project_config_changes() {
        let cfg = |fp: u64, canon: &str| ConfigRecord {
            path: "strata.toml".to_string(),
            fingerprint: fp,
            canonical: canon.to_string(),
        };
        let before = SemanticSnapshot {
            config: Some(cfg(1, "analysis.enabled: -\nscan.extra_excludes: ")),
            ..Default::default()
        };
        let after = SemanticSnapshot {
            config: Some(cfg(2, "analysis.enabled: versions\nscan.extra_excludes: ")),
            ..Default::default()
        };
        let diff = diff_snapshots(&before, &after);
        assert_eq!(diff.summary.modified, 1);
        let c = &diff.changes[0];
        assert_eq!(c.domain, "project-config");
        assert!(c.detail.contains("analysis.enabled"));

        // Added / removed configs.
        let no_cfg = SemanticSnapshot::default();
        let diff = diff_snapshots(&no_cfg, &after);
        assert!(diff
            .changes
            .iter()
            .any(|c| c.domain == "project-config" && c.kind == ChangeKind::Added));
        let diff = diff_snapshots(&before, &no_cfg);
        assert!(diff
            .changes
            .iter()
            .any(|c| c.domain == "project-config" && c.kind == ChangeKind::Removed));

        // Fingerprint-only change (comments/formatting) is still reported
        // but flagged as non-semantic.
        let fmt_only = SemanticSnapshot {
            config: Some(cfg(9, "analysis.enabled: versions\nscan.extra_excludes: ")),
            ..Default::default()
        };
        let diff = diff_snapshots(&after, &fmt_only);
        assert!(diff
            .changes
            .iter()
            .any(|c| c.detail.contains("modeled fields unchanged")));
    }

    #[test]
    fn detects_target_and_classification_changes() {
        let before = SemanticSnapshot {
            targets: vec![TargetRecord {
                name: "build".to_string(),
                prerequisites: vec!["codegen".to_string()],
                recipe: vec!["cargo build".to_string()],
                phony: false,
            }],
            classifications: vec![ClassificationRecord {
                entity_id: "function:f".to_string(),
                concept: "data-transformer".to_string(),
                verdict: "candidate".to_string(),
            }],
            ..Default::default()
        };
        let after = SemanticSnapshot {
            targets: vec![TargetRecord {
                name: "build".to_string(),
                prerequisites: vec!["codegen".to_string(), "vendor".to_string()],
                recipe: vec!["cargo build".to_string()],
                phony: false,
            }],
            classifications: vec![ClassificationRecord {
                entity_id: "function:f".to_string(),
                concept: "data-transformer".to_string(),
                verdict: "match".to_string(),
            }],
            ..Default::default()
        };

        let diff = diff_snapshots(&before, &after);
        assert_eq!(diff.summary.modified, 2);
        assert!(diff.changes.iter().any(|c| c.domain == "build-target"));
        assert!(diff
            .changes
            .iter()
            .any(|c| c.domain == "classification" && c.detail.contains("candidate -> match")));
    }
}
