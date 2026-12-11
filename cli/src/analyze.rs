//! `strata analyze`: run the repository-level analysis suite and store
//! its facts in one pass (roadmap 2G/G5 first slice).
//!
//! v1 covers the repository-scoped passes that already have reusable
//! pipelines: semantic entity extraction (`entities`), language/tool
//! version detection (`versions`), dependency-version detection
//! (`deps`), and concept classification (`concepts`). Per-function
//! dataflow analyses and per-entry-point call graphs remain
//! single-file commands until their pipelines are extracted from
//! `cli/src/main.rs`; the result envelope's `limitations` field says so.

use std::io;
use std::path::{Path, PathBuf};

use strata_core::config::ProjectConfig;
use strata_core::deps;
use strata_core::fact_store::{Certainty, Fact, FactStore, Provenance};
use strata_core::variant::Variant;
use strata_core::versions;

use crate::{concepts, entities};

/// Counts of what one `analyze` run produced.
#[derive(Debug, Default)]
pub struct AnalyzeSummary {
    /// Files lowered to a semantic model.
    pub files: usize,
    /// `semantic_entity` facts stored.
    pub entities: usize,
    /// `symbol` facts stored.
    pub symbols: usize,
    /// `import` facts stored.
    pub imports: usize,
    /// Call sites recorded on entity facts (not `call_edge` facts).
    pub call_sites: usize,
    /// `concept_classification` facts stored.
    pub classifications: usize,
    /// `language_version` facts stored.
    pub language_versions: usize,
    /// `dependency_version` facts stored.
    pub dependency_versions: usize,
}

/// Passes `analyze` v1 does not run, surfaced in the result envelope's
/// `limitations` so consumers know the store is partial.
pub const ANALYZE_LIMITATIONS: &[&str] = &[
    "per-function dataflow analyses are not included; run `strata dataflow` per file",
    "call graphs are not included; run `strata calls` per crate root/script",
];

/// Run the repository-level analysis suite against `root`, storing all
/// produced facts in `store`. `variant` tags every stored fact;
/// `extra_definitions` adds file-defined concepts on top of the builtin
/// catalog and the config's `concept_definition_paths`.
///
/// Fact replacement mirrors the individual commands: entity/diagnostic
/// facts are replaced per file, classifications per repository scope,
/// and version/dependency facts per variant.
pub fn run(
    root: &Path,
    store: &FactStore,
    variant: &Variant,
    extra_definitions: &[PathBuf],
    config: Option<&ProjectConfig>,
) -> io::Result<AnalyzeSummary> {
    let mut summary = AnalyzeSummary::default();

    // Semantic entities: files, symbols, imports, parse diagnostics.
    let es = entities::extract_entities(root, Some(store), variant, config, None)?;
    summary.files = es.files;
    summary.entities = es.entities;
    summary.symbols = es.symbols;
    summary.imports = es.imports;
    summary.call_sites = es.calls;

    // Language/tool version declarations.
    let found_versions = versions::detect_versions(root)?;
    store_versions(store, root, &found_versions, variant, config)?;
    summary.language_versions = found_versions.len();

    // Dependency versions from lockfiles/requirements files.
    let found_deps = deps::detect_dependencies(root)?;
    store_dependencies(store, root, &found_deps, variant, config)?;
    summary.dependency_versions = found_deps.len();

    // Concept classification (builtin + config + --definitions).
    let mut definition_paths = extra_definitions.to_vec();
    if let Some(c) = config {
        definition_paths.extend(c.concept_definition_paths());
    }
    let definitions = concepts::load_definitions(&definition_paths)?;
    let (classifications, entity_variants) = concepts::classify_repository(root, &definitions)?;
    concepts::store_classifications(
        store,
        &classifications,
        variant,
        &entity_variants,
        config,
        root,
    )
    .map_err(io::Error::other)?;
    summary.classifications = classifications.len();

    Ok(summary)
}

/// Store `language_version` facts, replacing prior facts for this
/// producer/scope/variant (same policy as `strata versions --db`).
fn store_versions(
    store: &FactStore,
    root: &Path,
    found: &[versions::LanguageVersion],
    variant: &Variant,
    config: Option<&ProjectConfig>,
) -> io::Result<()> {
    let scope = root.display().to_string();
    store
        .delete_for_source_and_variant("version-detection", &scope, variant)
        .map_err(io::Error::other)?;
    for v in found {
        let mut assumptions = vec![format!("declared in repository {scope}")];
        if let Some(c) = config {
            assumptions.push(c.provenance_assumption());
        }
        let fact = Fact::LanguageVersion {
            name: v.name.clone(),
            version: v.version.clone(),
            kind: v.kind.name().to_string(),
            source_file: v.source.display().to_string(),
            provenance: Provenance {
                source: v.source.display().to_string(),
                producer: "version-detection".to_string(),
                configuration: None,
                assumptions,
                certainty: Certainty::Certain,
                ..Default::default()
            },
        };
        store
            .insert_with_variant(&fact, variant)
            .map_err(io::Error::other)?;
    }
    Ok(())
}

/// Store `dependency_version` facts, replacing prior facts for this
/// producer/scope/variant (same policy as `strata deps --db`).
fn store_dependencies(
    store: &FactStore,
    root: &Path,
    found: &[deps::DependencyVersion],
    variant: &Variant,
    config: Option<&ProjectConfig>,
) -> io::Result<()> {
    let scope = root.display().to_string();
    store
        .delete_for_source_and_variant("dependency-detection", &scope, variant)
        .map_err(io::Error::other)?;
    for d in found {
        let mut assumptions = vec![format!("detected in repository {scope}")];
        if let Some(c) = config {
            assumptions.push(c.provenance_assumption());
        }
        let fact = Fact::DependencyVersion {
            name: d.name.clone(),
            version: d.version.clone(),
            ecosystem: d.ecosystem.to_string(),
            source_file: d.source.display().to_string(),
            provenance: Provenance {
                source: d.source.display().to_string(),
                producer: "dependency-detection".to_string(),
                configuration: None,
                assumptions,
                certainty: Certainty::Certain,
                ..Default::default()
            },
        };
        store
            .insert_with_variant(&fact, variant)
            .map_err(io::Error::other)?;
    }
    Ok(())
}
