//! `strata entities`: extract canonical semantic entities from a
//! repository into the fact store (planning 2E/E2).
//!
//! Each parseable source file is lowered to the canonical
//! [`SemanticFile`] and stored as:
//!
//! - one `semantic_entity` fact (the `file:` anchor plus extraction
//!   counts),
//! - one `symbol` fact per declaration, with a canonical
//!   [`EntityKey`] id (`#<row>` disambiguation on name collisions,
//!   matching `strata concepts`),
//! - one `import` fact per normalized import declaration.
//!
//! Facts are stored per file with `source` = repo-relative path, so
//! rerunning replaces that file's prior entity facts rather than
//! accumulating them.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use strata_core::config::ProjectConfig;
use strata_core::entity::{EntityKey, EntityKind};
use strata_core::fact_store::{Certainty, Fact, FactStore, Provenance};
use strata_core::scan;
use strata_core::semantic_model::{SemanticFile, SymbolKind, SEMANTIC_SCHEMA_VERSION};
use strata_core::variant::Variant;

use crate::concepts::semantic_file_and_diagnostics_cached;

/// Provenance producer tag for entity-extraction facts.
pub const PRODUCER: &str = "strata entities";

/// Counts of what was extracted, for CLI reporting.
#[derive(Debug, Default)]
pub struct EntitiesSummary {
    /// Files lowered to a semantic model.
    pub files: usize,
    /// `semantic_entity` facts.
    pub entities: usize,
    /// `symbol` facts.
    pub symbols: usize,
    /// `import` facts.
    pub imports: usize,
    /// Total call sites seen (recorded on `semantic_entity` facts).
    pub calls: usize,
}

/// Map a semantic-model symbol kind onto the canonical entity kind.
/// Type-like declarations (class/struct/enum/union/trait) share the
/// `class` entity kind per `core::entity`; everything else keeps its
/// own kind tag via [`EntityKind::Other`].
fn entity_kind_for(kind: SymbolKind) -> EntityKind {
    match kind {
        SymbolKind::Function => EntityKind::Function,
        SymbolKind::Module => EntityKind::Module,
        SymbolKind::Class
        | SymbolKind::Struct
        | SymbolKind::Enum
        | SymbolKind::Union
        | SymbolKind::Trait => EntityKind::Class,
        other => EntityKind::Other(other.name().to_string()),
    }
}

/// Extract entity facts for every parseable file under `root` and store
/// them in `store` under `variant`. When `store` is `None` the files
/// are still lowered and counted (for `--db`-less reporting).
pub fn extract_entities(
    root: &Path,
    store: Option<&FactStore>,
    variant: &Variant,
    cfg: Option<&ProjectConfig>,
    cache: Option<&strata_core::cache::ContentCache>,
) -> io::Result<EntitiesSummary> {
    let opts = cfg.map(|c| c.scan_options()).unwrap_or_default();
    let repo = scan::scan_repository_opts(root, &opts)?;

    let mut summary = EntitiesSummary::default();
    for file in &repo.files {
        let Some((sf, diags)) =
            semantic_file_and_diagnostics_cached(&file.absolute_path, file.language, cache)
        else {
            continue;
        };
        summary.files += 1;
        let rel = file.path.clone();
        let call_count: usize = sf.calls.iter().map(|c| c.calls.len()).sum();
        summary.calls += call_count;

        if let Some(store) = store {
            // Replace-on-rerun: drop this file's prior entity facts.
            store
                .delete_for_source(PRODUCER, &rel)
                .map_err(io::Error::other)?;
            // Parse diagnostics live under their own producer so they
            // are replaced independently of entity facts (2E/E3).
            const DIAG_PRODUCER: &str = "entities.parse";
            store
                .delete_for_source(DIAG_PRODUCER, &rel)
                .map_err(io::Error::other)?;
            let provenance = file_provenance(&rel, cfg);
            for d in &diags {
                let fact = Fact::Diagnostic {
                    diagnostic: d.clone(),
                    provenance: Provenance {
                        producer: DIAG_PRODUCER.to_string(),
                        certainty: Certainty::Certain,
                        ..provenance.clone()
                    },
                };
                store
                    .insert_with_variant(&fact, variant)
                    .map_err(io::Error::other)?;
            }
            let facts = entity_facts(&rel, &sf, call_count, &provenance);
            for fact in &facts {
                store
                    .insert_with_variant(fact, variant)
                    .map_err(io::Error::other)?;
            }
            summary.entities += 1;
            summary.symbols += sf.symbols.len();
            summary.imports += sf.imports.len();
        } else {
            summary.entities += 1;
            summary.symbols += sf.symbols.len();
            summary.imports += sf.imports.len();
        }
    }
    Ok(summary)
}

fn file_provenance(rel: &str, cfg: Option<&ProjectConfig>) -> Provenance {
    let mut provenance = Provenance {
        source: rel.to_string(),
        producer: PRODUCER.to_string(),
        configuration: None,
        assumptions: vec![format!(
            "semantic_model schema_version={SEMANTIC_SCHEMA_VERSION}"
        )],
        certainty: Certainty::Certain,
        ..Default::default()
    };
    if let Some(c) = cfg {
        provenance.assumptions.push(c.provenance_assumption());
    }
    provenance
}

/// Build the fact list for one lowered file.
fn entity_facts(
    rel: &str,
    sf: &SemanticFile,
    call_count: usize,
    provenance: &Provenance,
) -> Vec<Fact> {
    let mut facts = Vec::with_capacity(sf.symbols.len() + sf.imports.len() + 1);
    facts.push(Fact::SemanticEntity {
        entity_id: EntityKey::file(rel).to_string(),
        language: sf.language.name().to_string(),
        symbol_count: sf.symbols.len(),
        import_count: sf.imports.len(),
        call_count,
        provenance: provenance.clone(),
    });

    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for sym in &sf.symbols {
        let kind = entity_kind_for(sym.kind);
        let qualified = sym.qualified_name();
        let base = EntityKey::qualified(kind, rel, &qualified).to_string();
        let count = seen.entry(base.clone()).or_insert(0);
        *count += 1;
        let id = if *count == 1 {
            base
        } else {
            // Rebuild with the disambiguator: parse-free approach —
            // strip is unsafe; rebuild the key directly.
            let mut key = EntityKey::qualified(entity_kind_for(sym.kind), rel, &qualified);
            key.disambiguator = Some(sym.range.start_row.to_string());
            key.to_canonical_string()
        };
        facts.push(Fact::Symbol {
            id,
            name: sym.name.clone(),
            kind: sym.kind.name().to_string(),
            file_path: rel.to_string(),
            provenance: provenance.clone(),
        });
    }

    for import in &sf.imports {
        let names = import
            .names
            .iter()
            .map(|n| match &n.alias {
                Some(alias) => format!("{} as {}", n.name, alias),
                None => n.name.clone(),
            })
            .collect();
        facts.push(Fact::Import {
            file_path: rel.to_string(),
            module: import.module.clone(),
            alias: import.alias.clone(),
            names,
            level: import.level,
            wildcard: import.wildcard,
            row: import.range.start_row,
            col: import.range.start_col,
            provenance: provenance.clone(),
        });
    }

    facts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_kind_mapping() {
        assert_eq!(entity_kind_for(SymbolKind::Function), EntityKind::Function);
        assert_eq!(entity_kind_for(SymbolKind::Module), EntityKind::Module);
        assert_eq!(entity_kind_for(SymbolKind::Struct), EntityKind::Class);
        assert_eq!(entity_kind_for(SymbolKind::Trait), EntityKind::Class);
        assert_eq!(
            entity_kind_for(SymbolKind::Const),
            EntityKind::Other("const".to_string())
        );
    }
}
