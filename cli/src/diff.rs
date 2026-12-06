//! `strata diff`: semantic comparison of two project revisions.
//!
//! Builds a [`SemanticSnapshot`] for each directory — symbols with
//! signatures, build targets, generated artifacts, and concept
//! classifications — then reports entity-level changes via
//! `strata_core::diff`. This is a semantic diff, not a text diff: source
//! positions, comments, and formatting are excluded.
//!
//! Known limitations (recorded for callers):
//! - Function *bodies* are not part of the semantic model; a change that
//!   only alters a body is invisible. Signature (parameters + return type)
//!   changes are detected.
//! - Symbol identity is `(file, kind, name)`; same-named symbols of the
//!   same kind in one file merge.
//! - Symbol extraction covers the implemented frontends (Rust, Python,
//!   Go); other languages contribute file-level entities only through
//!   build/concept records.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use strata_core::build::BuildModel;
use strata_core::diff::{
    ArtifactRecord, ClassificationRecord, ConfigRecord, SemanticDiff, SemanticSnapshot,
    SymbolRecord, TargetRecord,
};

use crate::concepts::{build_profiles, load_context, semantic_file_for};

/// Build a semantic snapshot of the repository at `root`.
pub fn snapshot_repository(root: &Path) -> io::Result<SemanticSnapshot> {
    let ctx = load_context(root)?;
    let mut snap = SemanticSnapshot::default();

    // Symbols from files the language frontends can parse.
    for file in &ctx.repo.files {
        let Some(sf) = semantic_file_for(&file.absolute_path, file.language) else {
            continue;
        };
        for sym in sf.symbols {
            snap.symbols.push(SymbolRecord {
                id: format!("{}::{}:{}", file.path, sym.kind.name(), sym.name),
                name: sym.name,
                kind: sym.kind.name().to_string(),
                file: file.path.clone(),
                signature: sym.signature,
                detail: sym.detail,
            });
        }
    }
    snap.symbols.sort_by(|a, b| a.id.cmp(&b.id));

    // Discovered project config, so strata.toml changes surface in diffs.
    if let Some(cfg) = &ctx.config {
        snap.config = Some(ConfigRecord::capture(cfg, &ctx.repo.root));
    }

    // Build targets and generated artifacts.
    if let Some(model) = &ctx.build {
        collect_build_entities(model, &mut snap);
    }

    // Concept classifications (entity -> verdict per concept), reusing the
    // profiles built for this snapshot's context.
    let profiles = build_profiles(&ctx);
    for c in
        strata_core::concepts::classify(&strata_core::concepts::builtin_definitions(), &profiles)
    {
        snap.classifications.push(ClassificationRecord {
            entity_id: c.entity.id,
            concept: c.concept,
            verdict: c.verdict.as_str().to_string(),
        });
    }
    snap.classifications
        .sort_by(|a, b| (&a.concept, &a.entity_id).cmp(&(&b.concept, &b.entity_id)));

    Ok(snap)
}

/// Extract target and artifact records from a build model.
fn collect_build_entities(model: &BuildModel, snap: &mut SemanticSnapshot) {
    let overrides = BTreeMap::new();
    for target in model.targets.values() {
        snap.targets.push(TargetRecord {
            name: target.name.clone(),
            prerequisites: model.expanded_prerequisites(&target.name, &overrides),
            recipe: target
                .recipe
                .iter()
                .map(|line| model.expand(line))
                .collect(),
            phony: target.phony,
        });
    }
    snap.targets.sort_by(|a, b| a.name.cmp(&b.name));

    for artifact in &model.generated_artifacts {
        snap.artifacts.push(ArtifactRecord {
            output_path: artifact.output_path.to_string_lossy().replace('\\', "/"),
            generator: artifact.generator.clone(),
            inputs: artifact
                .inputs
                .iter()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .collect(),
            config_vars: artifact.config_vars.clone(),
        });
    }
    snap.artifacts
        .sort_by(|a, b| a.output_path.cmp(&b.output_path));
}

/// Diff two directories and return the semantic diff.
pub fn diff_directories(before: &Path, after: &Path) -> io::Result<SemanticDiff> {
    let before_snap = snapshot_repository(before)?;
    let after_snap = snapshot_repository(after)?;
    Ok(strata_core::diff::diff_snapshots(&before_snap, &after_snap))
}

/// Print a semantic diff in a stable, readable form.
pub fn print_diff(diff: &SemanticDiff) {
    println!(
        "semantic diff: {} added, {} removed, {} modified",
        diff.summary.added, diff.summary.removed, diff.summary.modified
    );
    for c in &diff.changes {
        let detail = if c.detail.is_empty() {
            String::new()
        } else {
            format!(" — {}", c.detail)
        };
        println!("[{}] {} {}{}", c.kind.marker(), c.domain, c.id, detail);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use strata_core::diff::ChangeKind;

    fn fixture(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures")
            .join(rel)
    }

    #[test]
    fn snapshot_captures_semantic_entities() {
        let snap = snapshot_repository(&fixture("vertical-slice")).unwrap();
        assert!(snap
            .symbols
            .iter()
            .any(|s| s.id.contains("transform_record")));
        assert!(snap.targets.iter().any(|t| t.name == "transform"));
        assert!(snap
            .classifications
            .iter()
            .any(|c| c.concept == "data-transformer" && c.verdict == "match"));
    }

    #[test]
    fn identical_revisions_diff_empty() {
        let a = snapshot_repository(&fixture("vertical-slice")).unwrap();
        let diff = strata_core::diff::diff_snapshots(&a, &a);
        assert!(diff.changes.is_empty());
    }

    #[test]
    fn diff_reports_project_config_changes() {
        let base = std::env::temp_dir().join(format!("strata-diff-cfg-{}", std::process::id()));
        let a = base.join("a");
        let b = base.join("b");
        for d in [&a, &b] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("main.rs"), "fn main() {}\n").unwrap();
        }
        std::fs::write(a.join("strata.toml"), "schema_version = 1\n").unwrap();
        std::fs::write(
            b.join("strata.toml"),
            "schema_version = 1\n\n[analysis]\nenabled = [\"versions\"]\n",
        )
        .unwrap();

        let diff = diff_directories(&a, &b).unwrap();
        assert!(diff
            .changes
            .iter()
            .any(|c| { c.domain == "project-config" && c.kind == ChangeKind::Modified }));
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn diff_detects_fixture_revision_changes() {
        let diff =
            diff_directories(&fixture("vertical-slice"), &fixture("vertical-slice-r2")).unwrap();

        // Added symbols in revision 2.
        assert!(diff.changes.iter().any(|c| {
            c.kind == ChangeKind::Added
                && c.domain == "symbol"
                && c.id.contains("transform_records")
        }));
        // Modified symbol signature.
        assert!(diff.changes.iter().any(|c| {
            c.kind == ChangeKind::Modified
                && c.domain == "symbol"
                && c.id.contains("format_name")
                && c.detail.contains("signature")
        }));
        // Modified build target recipe (OUTPUT_FILE rename).
        assert!(diff.changes.iter().any(|c| {
            c.kind == ChangeKind::Modified && c.domain == "build-target" && c.id == "transform"
        }));
        // New classification for the added function.
        assert!(diff
            .changes
            .iter()
            .any(|c| { c.domain == "classification" && c.id.contains("transform_records") }));
    }
}
