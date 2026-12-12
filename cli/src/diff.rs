//! `strata diff`: semantic comparison of two project revisions.
//!
//! Builds a [`SemanticSnapshot`] for each directory — symbols with
//! signatures, build targets, generated artifacts, and concept
//! classifications — then reports entity-level changes via
//! `strata_core::diff`. This is a semantic diff, not a text diff: source
//! positions, comments, and formatting are excluded.
//!
//! Known limitations (recorded for callers):
//! - `body_fingerprint` covers the symbol's whole declaration span
//!   (signature + body) with comments masked and whitespace collapsed:
//!   body-only changes are reported as modified, while comment- and
//!   formatting-only edits inside the span stay invisible.
//! - Symbol identity is `(file, kind, name)`; same-named symbols of the
//!   same kind in one file merge.
//! - Symbol extraction covers the implemented frontends (Rust, Python,
//!   Go, C, JavaScript); other languages contribute file-level entities
//!   only through build/concept records.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use strata_core::build::project::BuildProject;
use strata_core::build::BuildModel;
use strata_core::diff::{
    ArtifactRecord, BuildEntityRecord, ClassificationRecord, ConfigRecord, SemanticDiff,
    SemanticSnapshot, SymbolRecord, TargetRecord,
};
use strata_core::entity::{EntityKey, EntityKind};
use strata_core::semantic_model::Symbol as SemanticSymbol;

use crate::concepts::{build_profiles, load_context, semantic_file_for, DataflowEvidence};

/// Canonical entity id for a semantic-model symbol (`core::entity`).
/// Function/module/class symbols map to their dedicated kinds; all
/// other symbol kinds serialize under their kind name.
fn symbol_entity_id(file: &str, sym: &SemanticSymbol) -> String {
    use strata_core::semantic_model::SymbolKind as SK;
    let kind = match sym.kind {
        SK::Function => EntityKind::Function,
        SK::Module => EntityKind::Module,
        SK::Class => EntityKind::Class,
        other => EntityKind::Other(other.name().to_string()),
    };
    EntityKey::qualified(kind, file, &sym.qualified_name()).to_string()
}

/// Build a semantic snapshot of the repository at `root`.
pub fn snapshot_repository(root: &Path) -> io::Result<SemanticSnapshot> {
    snapshot_repository_with_definitions(root, &[])
}

/// Build a semantic snapshot using the repository's configured concept
/// definitions (`strata.toml [concepts] paths`) plus any `extra_paths`
/// `.toml` files or directories. Definition loading failures fall back
/// to the built-in catalog so a revision that drops its definition
/// files still diffs (its file-defined classifications simply disappear,
/// which is itself a reported change).
pub fn snapshot_repository_with_definitions(
    root: &Path,
    extra_paths: &[PathBuf],
) -> io::Result<SemanticSnapshot> {
    let ctx = load_context(root)?;
    let mut snap = SemanticSnapshot::default();

    // Symbols from files the language frontends can parse. The source
    // text is re-read for body fingerprints (comment-masked,
    // whitespace-collapsed FNV-1a over each symbol's declaration span).
    for file in &ctx.repo.files {
        let Some(sf) = semantic_file_for(&file.absolute_path, file.language) else {
            continue;
        };
        let source = std::fs::read_to_string(&file.absolute_path).ok();
        let comments = sf.comments.clone();
        for sym in &sf.symbols {
            snap.symbols.push(SymbolRecord {
                id: symbol_entity_id(&file.path, sym),
                name: sym.name.clone(),
                kind: sym.kind.name().to_string(),
                file: file.path.clone(),
                signature: sym.signature.clone(),
                detail: sym.detail.clone(),
                body_fingerprint: source
                    .as_deref()
                    .and_then(|src| body_fingerprint(src, sym, &comments)),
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

    // Canonical BuildProject entities from every recognized manifest
    // (2B diff participation): units, targets, edges, packages,
    // commands, and variant sources across all lowered build systems.
    collect_canonical_build_entities(&ctx.canonical, &ctx.repo.root, &mut snap);

    // Concept classifications (entity -> verdict per concept), reusing the
    // profiles built for this snapshot's context. File-defined concepts
    // participate via the revision's own `[concepts] paths` plus any
    // caller-supplied definition paths (2F/F7).
    let profiles = build_profiles(&ctx, &DataflowEvidence::default());
    let mut definition_paths: Vec<PathBuf> = extra_paths.to_vec();
    if let Some(cfg) = &ctx.config {
        definition_paths.extend(cfg.concept_definition_paths());
    }
    let disabled: &[String] = ctx
        .config
        .as_ref()
        .map(|c| c.concept_disable.as_slice())
        .unwrap_or(&[]);
    let definitions = crate::concepts::load_definitions_filtered(&definition_paths, disabled)
        .unwrap_or_else(|_| strata_core::concepts::builtin_definitions());
    for c in strata_core::concepts::classify(&definitions, &profiles) {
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

/// Extract canonical `BuildProject` entities into diff records.
/// Entity ids and payloads are rewritten to snapshot-relative form so
/// revisions checked out at different absolute paths compare equal:
/// each project's id becomes `<kind>:<root-relative-path>` and
/// embedded absolute roots/manifest paths are relativized against the
/// repository root.
fn collect_canonical_build_entities(
    projects: &[BuildProject],
    root: &Path,
    snap: &mut SemanticSnapshot,
) {
    // Manifest aliases sharing a `<kind>:<root>` project id
    // (Makefile/makefile/GNUmakefile, build.gradle(.kts),
    // CMakePresets/CMakeUserPresets) merge into one canonical
    // project so synthesized record ids can't collide
    // (AUDIT-BUILD-006).
    let mut merged: Vec<BuildProject> = Vec::new();
    for p in projects {
        match merged.iter_mut().find(|q| q.id == p.id) {
            Some(q) => q.merge(p.clone()),
            None => merged.push(p.clone()),
        }
    }
    let projects = &merged[..];
    let base = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    // Stable per-project key independent of checkout location.
    let keys: Vec<String> = projects
        .iter()
        .map(|p| {
            let rel = p
                .root
                .strip_prefix(&base)
                .unwrap_or(&p.root)
                .to_string_lossy()
                .replace('\\', "/");
            let rel = if rel.is_empty() { ".".to_string() } else { rel };
            format!("{}:{}", p.kind.as_str(), rel)
        })
        .collect();
    // String replacements applied to every serialized entity: project
    // ids first (they embed the root path), then absolute roots.
    let mut replacements: Vec<(String, String)> = Vec::new();
    for (p, key) in projects.iter().zip(&keys) {
        replacements.push((p.id.clone(), key.clone()));
    }
    for p in projects {
        let rel = p
            .root
            .strip_prefix(&base)
            .unwrap_or(&p.root)
            .to_string_lossy()
            .replace('\\', "/");
        let rel = if rel.is_empty() { ".".to_string() } else { rel };
        replacements.push((p.root.display().to_string(), rel));
    }

    let mut push = |family: &'static str, id: String, value: &serde_json::Value| {
        let mut v = value.clone();
        rewrite_entity_strings(&mut v, &replacements);
        snap.build_entities.push(BuildEntityRecord {
            id,
            family,
            data: serde_json::to_string(&v).unwrap_or_default(),
        });
    };

    for (p, key) in projects.iter().zip(&keys) {
        for u in &p.members {
            let local =
                u.id.strip_prefix(&format!("build-unit:{}:", p.id))
                    .unwrap_or(&u.id)
                    .to_string();
            let value = serde_json::to_value(u).unwrap_or_default();
            push("unit", format!("unit:{key}:{local}"), &value);
        }
        for t in &p.targets {
            let local =
                t.id.strip_prefix(&format!("build-target:{}:", p.id))
                    .unwrap_or(&t.id)
                    .to_string();
            let value = serde_json::to_value(t).unwrap_or_default();
            push("target", format!("target:{key}:{local}"), &value);
        }
        for e in &p.edges {
            // Edges have no canonical id; synthesize a stable one from
            // the rewritten endpoints so cross-revision comparison
            // works. `from`/`to` may reference other projects' ids.
            let mut ev = serde_json::to_value(e).unwrap_or_default();
            rewrite_entity_strings(&mut ev, &replacements);
            let kind = ev["kind"].as_str().unwrap_or("edge").to_string();
            let from = ev["from"].as_str().unwrap_or("").to_string();
            let to = ev["to"].as_str().unwrap_or("").to_string();
            // `conditions` participate in edge identity: same
            // (kind, from, to) edges under different configuration
            // constraints must not collide (AUDIT-BUILD-007).
            let conditions = match &ev["conditions"] {
                serde_json::Value::Null => String::new(),
                other => format!(":{other}"),
            };
            push(
                "edge",
                format!("edge:{key}:{kind}:{from}->{to}{conditions}"),
                &ev,
            );
        }
        for pkg in &p.packages {
            let kind = serde_json::to_value(pkg.kind)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            let value = serde_json::to_value(pkg).unwrap_or_default();
            // Identity is name+section kind; spec/version changes
            // surface as modifications, not remove+add pairs.
            push(
                "package",
                format!("package:{key}:{}:{kind}", pkg.name),
                &value,
            );
        }
        for c in &p.commands {
            let local =
                c.id.strip_prefix(&format!("build-command:{}:", p.id))
                    .unwrap_or(&c.id)
                    .to_string();
            let value = serde_json::to_value(c).unwrap_or_default();
            push("command", format!("command:{key}:{local}"), &value);
        }
        for v in &p.variants {
            let dim = serde_json::to_value(v.dimension)
                .ok()
                .and_then(|d| d.as_str().map(str::to_string))
                .unwrap_or_default();
            // Rewrite the expression through the same replacements as
            // the payload so absolute paths can't leak into the record
            // id (AUDIT-BUILD-009).
            let mut expr = serde_json::Value::String(v.expression.clone());
            rewrite_entity_strings(&mut expr, &replacements);
            let expr = expr.as_str().unwrap_or_default().to_string();
            let value = serde_json::to_value(v).unwrap_or_default();
            push(
                "variant-source",
                format!("variant-source:{key}:{dim}:{expr}"),
                &value,
            );
        }
    }
    snap.build_entities.sort_by(|a, b| a.id.cmp(&b.id));
}

/// Apply `(from, to)` string replacements to every string in a JSON
/// value, recursively. Project ids are replaced before roots because
/// ids embed the root path.
fn rewrite_entity_strings(value: &mut serde_json::Value, replacements: &[(String, String)]) {
    match value {
        serde_json::Value::String(s) => {
            for (from, to) in replacements {
                if s.contains(from.as_str()) {
                    *s = s.replace(from.as_str(), to);
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                rewrite_entity_strings(item, replacements);
            }
        }
        serde_json::Value::Object(map) => {
            for v in map.values_mut() {
                rewrite_entity_strings(v, replacements);
            }
        }
        _ => {}
    }
}

/// Diff two directories and return the semantic diff.
pub fn diff_directories(before: &Path, after: &Path) -> io::Result<SemanticDiff> {
    diff_directories_with_definitions(before, after, &[])
}

/// Diff two directories, applying `extra_paths` concept definition files
/// or directories to both snapshots (in addition to each revision's own
/// `[concepts] paths`).
pub fn diff_directories_with_definitions(
    before: &Path,
    after: &Path,
    extra_paths: &[PathBuf],
) -> io::Result<SemanticDiff> {
    let before_snap = snapshot_repository_with_definitions(before, extra_paths)?;
    let after_snap = snapshot_repository_with_definitions(after, extra_paths)?;
    Ok(strata_core::diff::diff_snapshots(&before_snap, &after_snap))
}

/// FNV-1a fingerprint of a symbol's declaration span with comment bytes
/// masked and all whitespace collapsed — stable across formatting and
/// comment-only edits, sensitive to body changes the signature misses.
fn body_fingerprint(
    source: &str,
    sym: &strata_core::semantic_model::Symbol,
    comments: &[strata_core::semantic_model::Comment],
) -> Option<String> {
    let range = sym.range;
    let text = source.get(range.start_byte..range.end_byte)?;
    if text.is_empty() {
        return None;
    }
    // Mask comment bytes intersecting the span (clamped to it).
    let mut spans: Vec<(usize, usize)> = comments
        .iter()
        .map(|c| (c.range.start_byte, c.range.end_byte))
        .filter(|(s, e)| *s < range.end_byte && *e > range.start_byte)
        .map(|(s, e)| (s.max(range.start_byte), e.min(range.end_byte)))
        .collect();
    spans.sort_unstable();
    let mut masked = String::with_capacity(text.len());
    let mut cursor = range.start_byte;
    for (s, e) in spans {
        if s > cursor {
            masked.push_str(&source[cursor..s]);
        }
        cursor = cursor.max(e);
    }
    if cursor < range.end_byte {
        masked.push_str(&source[cursor..range.end_byte]);
    }
    let normalized = masked.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(format!("{:016x}", fnv1a(normalized.as_bytes())))
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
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
    fn snapshot_includes_canonical_build_entities() {
        // 2B diff participation: every lowered BuildProject collection
        // becomes a build-model record, relativized to the snapshot
        // root so revisions at different absolute paths compare equal.
        let snap = snapshot_repository(&fixture("vertical-slice")).unwrap();
        assert!(snap
            .build_entities
            .iter()
            .any(|e| e.family == "target" && e.id.starts_with("target:")));
        assert!(snap.build_entities.iter().any(|e| e.family == "command"));
        // No absolute checkout paths leak into record ids/payloads.
        let root = fixture("vertical-slice").canonicalize().unwrap();
        for e in &snap.build_entities {
            assert!(!e.id.contains(root.to_str().unwrap()), "{}", e.id);
            assert!(!e.data.contains(root.to_str().unwrap()), "{}", e.id);
        }
    }

    #[test]
    fn diff_reports_canonical_build_model_changes() {
        // A Cargo.toml dependency change surfaces as a modified
        // package_dependency record under the build-model domain.
        let base = std::env::temp_dir().join(format!("strata-diff-build-{}", std::process::id()));
        let a = base.join("a");
        let b = base.join("b");
        for d in [&a, &b] {
            std::fs::create_dir_all(d.join("src")).unwrap();
            std::fs::write(d.join("src").join("main.rs"), "fn main() {}\n").unwrap();
        }
        std::fs::write(
            a.join("Cargo.toml"),
            "[package]\nname = \"x\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nserde = \"1\"\n",
        )
        .unwrap();
        std::fs::write(
            b.join("Cargo.toml"),
            "[package]\nname = \"x\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nserde = \"2\"\n",
        )
        .unwrap();

        let diff = diff_directories(&a, &b).unwrap();
        assert!(
            diff.changes
                .iter()
                .any(|c| { c.domain == "build-model" && c.kind == ChangeKind::Modified }),
            "{:?}",
            diff.changes
        );
        std::fs::remove_dir_all(&base).ok();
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

    #[test]
    fn diff_includes_file_defined_concepts() {
        // 2F/F7: a revision's `[concepts] paths` definitions classify
        // entities in its snapshot; removing them surfaces as removed
        // classification records.
        let base =
            std::env::temp_dir().join(format!("strata-diff-concepts-{}", std::process::id()));
        let a = base.join("a");
        let b = base.join("b");
        for d in [&a, &b] {
            std::fs::create_dir_all(d.join("defs")).unwrap();
            std::fs::write(d.join("main.rs"), "fn main() {}\nfn helper() {}\n").unwrap();
        }
        let entry_toml = "name = \"pipeline-entry\"\nversion = 1\napplies_to = [\"function\"]\nmin_supporting = 1\n\n[[required]]\nop = \"kind_is\"\nkind = \"function\"\n\n[[supporting]]\nop = \"entry_point\"\n\n[[supporting]]\nop = \"name_contains\"\npattern = \"main\"\n";
        std::fs::write(
            a.join("strata.toml"),
            "schema_version = 1\n\n[concepts]\npaths = [\"defs\"]\n",
        )
        .unwrap();
        std::fs::write(a.join("defs").join("entry.toml"), entry_toml).unwrap();
        std::fs::write(b.join("strata.toml"), "schema_version = 1\n").unwrap();

        // Revision `a` classifies main under pipeline-entry; `b` does not.
        let snap_a = snapshot_repository(&a).unwrap();
        assert!(snap_a
            .classifications
            .iter()
            .any(|c| c.concept == "pipeline-entry" && c.entity_id.contains("::main")));

        let diff = diff_directories(&a, &b).unwrap();
        assert!(diff.changes.iter().any(|c| {
            c.domain == "classification"
                && c.kind == ChangeKind::Removed
                && c.id.starts_with("pipeline-entry:")
        }));

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn diff_detects_body_only_changes() {
        // A body-only edit (same signature) is reported via the body
        // fingerprint; comment/formatting-only edits inside the span
        // stay invisible.
        let base = std::env::temp_dir().join(format!("strata-diff-body-{}", std::process::id()));
        let a = base.join("a");
        let b = base.join("b");
        let c = base.join("c");
        for d in [&a, &b, &c] {
            std::fs::create_dir_all(d).unwrap();
        }
        let src_a = "fn f() -> i32 {\n    1 // one\n}\nfn main() {}\n";
        let src_b = "fn f() -> i32 {\n    2\n}\nfn main() {}\n";
        // Same tokens as `a`, different comment placement/formatting.
        let src_c = "fn f() -> i32 {\n    // moved comment\n    1\n}\nfn main() {}\n";
        std::fs::write(a.join("main.rs"), src_a).unwrap();
        std::fs::write(b.join("main.rs"), src_b).unwrap();
        std::fs::write(c.join("main.rs"), src_c).unwrap();

        let diff_ab = diff_directories(&a, &b).unwrap();
        assert!(diff_ab.changes.iter().any(|c| {
            c.kind == ChangeKind::Modified
                && c.domain == "symbol"
                && c.id == "function:main.rs::f"
                && c.detail.contains("body changed")
        }));

        // Comment-only edit: no changes at all.
        let diff_ac = diff_directories(&a, &c).unwrap();
        assert!(diff_ac.changes.is_empty(), "{:?}", diff_ac.changes);

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn canonical_edge_ids_include_conditions() {
        // AUDIT-BUILD-007: edges sharing (kind, from, to) but differing
        // only in conditions must produce distinct record ids.
        use strata_core::build::project::{BuildEdge, BuildProject, BuildProjectKind, EdgeKind};
        use strata_core::variant::Variant;

        let root = fixture("vertical-slice");
        let mut proj = BuildProject::new(
            BuildProjectKind::Make,
            format!("make:{}", root.display()),
            root.clone(),
            None,
            None,
        );
        for conditions in [None, Some(Variant::platform("windows"))] {
            proj.edges.push(BuildEdge {
                kind: EdgeKind::DependsOn,
                from: "build-target:x:lib:a".to_string(),
                to: "build-target:x:lib:b".to_string(),
                conditions,
            });
        }
        let mut snap = SemanticSnapshot::default();
        collect_canonical_build_entities(&[proj], &root, &mut snap);
        let ids: Vec<&str> = snap
            .build_entities
            .iter()
            .filter(|e| e.family == "edge")
            .map(|e| e.id.as_str())
            .collect();
        assert_eq!(ids.len(), 2, "{ids:?}");
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn canonical_variant_source_id_rewrites_expression_paths() {
        // AUDIT-BUILD-009: absolute paths inside a VariantSource
        // expression must be rewritten before the record id is
        // formatted, matching the payload rewrite.
        use strata_core::build::project::{
            BuildProject, BuildProjectKind, VariantDimension, VariantSource,
        };
        use strata_core::variant::Variant;

        let root = fixture("vertical-slice");
        let root_str = root.canonicalize().unwrap().display().to_string();
        let mut proj = BuildProject::new(
            BuildProjectKind::Make,
            format!("make:{root_str}"),
            root.clone(),
            None,
            None,
        );
        proj.variants.push(VariantSource {
            dimension: VariantDimension::Custom,
            expression: format!("cfg({})", root.join("x").display()),
            variant: Variant::agnostic(),
            origin: root.join("Makefile").display().to_string(),
        });
        let mut snap = SemanticSnapshot::default();
        collect_canonical_build_entities(&[proj], &root, &mut snap);
        let record = snap
            .build_entities
            .iter()
            .find(|e| e.family == "variant-source")
            .expect("variant-source record");
        assert!(!record.id.contains(&root_str), "{}", record.id);
        assert!(!record.data.contains(&root_str), "{}", record.id);
    }
}
