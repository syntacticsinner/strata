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
//! - one `import` fact per normalized import declaration,
//! - one `reference` fact per non-declaration name occurrence
//!   (call targets and import targets, per
//!   [`SemanticFile::references`]).
//!
//! Facts are stored per file with `source` = repo-relative path, so
//! rerunning replaces that file's prior entity facts rather than
//! accumulating them.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use strata_core::build::compile_commands::CompileCommandResolver;
use strata_core::config::ProjectConfig;
use strata_core::entity::{EntityKey, EntityKind};
use strata_core::fact_store::{Certainty, Fact, FactStore, Provenance};
use strata_core::scan::{self, Language};
use strata_core::semantic_model::{
    ReferenceKind, SemanticFile, SymbolKind, TextRange, SEMANTIC_SCHEMA_VERSION,
};
use strata_core::variant::Variant;
use strata_frontends::c::CFile;
use strata_frontends::cpp::CppFile;
use strata_frontends::go::GoFile;
use strata_frontends::rust::{cfg as rust_cfg, RustFile};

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
    /// `reference` facts (non-declaration name occurrences).
    pub references: usize,
    /// `comment` facts (X18 workaround/suppression archaeology).
    pub comments: usize,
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
    let mut compile_commands = CompileCommandResolver::new();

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
        summary.references += sf.references().len();
        summary.comments += sf.comments.len();

        if let Some(store) = store {
            // One transaction per file collapses the per-fact
            // autocommits into a single commit (roadmap 4.1).
            store
                .transact(|_| -> io::Result<()> {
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

                    // Declaration-level variants tag entity facts with the
                    // configuration constraints under which they hold:
                    // C/C++ preprocessor conditionals (compile_commands.json
                    // -D/-U defines resolve #ifdef/defined() atoms for the
                    // file's translation unit — decision:
                    // docs/decisions/compile-command-variants.md), Rust
                    // #[cfg]/#![cfg] attributes, and Go //go:build file
                    // constraints.
                    let compile_entry = if matches!(file.language, Language::C | Language::Cpp) {
                        compile_commands.find_for_file(&file.absolute_path)
                    } else {
                        None
                    };
                    let (compile_db, compile_defines) = match compile_entry {
                        Some((db, entry)) => (Some(db), Some(entry.defined_macros())),
                        None => (None, None),
                    };
                    let parsed = VariantFile::parse(&file.absolute_path, file.language);
                    let file_variant = parsed
                        .as_ref()
                        .map(VariantFile::file_variant)
                        .unwrap_or_else(Variant::agnostic);
                    let extra_variant = |range: &TextRange| -> Variant {
                        parsed
                            .as_ref()
                            .map(|f| f.variant_for_range(range, compile_defines.as_ref()))
                            .unwrap_or_else(Variant::agnostic)
                    };

                    let provenance = file_provenance(&rel, cfg, compile_db.as_deref());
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
                    let facts = entity_facts(
                        &rel,
                        &sf,
                        call_count,
                        &provenance,
                        variant,
                        &file_variant,
                        &extra_variant,
                    );
                    for (fact, fact_variant) in &facts {
                        store
                            .insert_with_variant(fact, fact_variant)
                            .map_err(io::Error::other)?;
                    }
                    summary.entities += 1;
                    summary.symbols += sf.symbols.len();
                    summary.imports += sf.imports.len();
                    Ok(())
                })
                .map_err(io::Error::other)??;
        } else {
            summary.entities += 1;
            summary.symbols += sf.symbols.len();
            summary.imports += sf.imports.len();
        }
    }
    Ok(summary)
}

fn file_provenance(
    rel: &str,
    cfg: Option<&ProjectConfig>,
    compile_db: Option<&Path>,
) -> Provenance {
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
    if let Some(db) = compile_db {
        provenance.assumptions.push(format!(
            "compile-command defines applied from {} (first matching entry)",
            db.display()
        ));
    }
    provenance
}

/// A parsed source file used to derive per-declaration [`Variant`]
/// constraints for entity facts.
enum VariantFile {
    Go(GoFile),
    Rust(RustFile),
    C(CFile),
    Cpp(CppFile),
}

impl VariantFile {
    fn parse(path: &Path, language: Language) -> Option<Self> {
        match language {
            Language::Go => GoFile::parse(path).ok().map(Self::Go),
            Language::Rust => RustFile::parse(path).ok().map(Self::Rust),
            Language::C => CFile::parse(path).ok().map(Self::C),
            Language::Cpp => CppFile::parse(path).ok().map(Self::Cpp),
            _ => None,
        }
    }

    /// File-level constraints applying to every declaration in the
    /// file: Go `//go:build`/filename constraints and Rust `#![cfg]`
    /// inner attributes. C/C++ have no file-level conditional
    /// compilation dimension, so they are agnostic here.
    fn file_variant(&self) -> Variant {
        match self {
            Self::Go(file) => file.build_variant(),
            Self::Rust(file) => rust_cfg::file_variant(file),
            Self::C(_) | Self::Cpp(_) => Variant::agnostic(),
        }
    }

    /// Declaration-level constraints for the declaration at `range`,
    /// conjoined on top of [`VariantFile::file_variant`]: C/C++
    /// preprocessor conditionals and Rust `#[cfg]` attributes (which
    /// already include enclosing `#![cfg]` gates). Go build
    /// constraints are file-level only, so ranges are agnostic.
    fn variant_for_range(&self, range: &TextRange, defines: Option<&BTreeSet<String>>) -> Variant {
        match self {
            Self::Go(_) => Variant::agnostic(),
            Self::Rust(file) => match file.node_for_range(range) {
                Some(node) => rust_cfg::function_variant(file, &node),
                None => Variant::agnostic(),
            },
            Self::C(file) => match file.node_for_range(range) {
                Some(node) => match defines {
                    Some(set) => file.variant_for_with_defines(&node, set),
                    None => file.variant_for(&node),
                },
                None => Variant::agnostic(),
            },
            Self::Cpp(file) => match file.node_for_range(range) {
                Some(node) => match defines {
                    Some(set) => file.variant_for_with_defines(&node, set),
                    None => file.variant_for(&node),
                },
                None => Variant::agnostic(),
            },
        }
    }
}

/// Build the fact list for one lowered file, pairing each fact with
/// the variant under which it holds. `file_variant` contributes
/// file-level constraints (Go build constraints, Rust `#![cfg]`);
/// `extra_variant` contributes declaration-level constraints (C/C++
/// preprocessor conditionals, Rust `#[cfg]`); the CLI `--variant`
/// selection is merged on top. When the constraints conflict the
/// file's facts hold under no configuration and are skipped.
fn entity_facts(
    rel: &str,
    sf: &SemanticFile,
    call_count: usize,
    provenance: &Provenance,
    variant: &Variant,
    file_variant: &Variant,
    extra_variant: &dyn Fn(&TextRange) -> Variant,
) -> Vec<(Fact, Variant)> {
    let Some(base_variant) = variant.merge(file_variant) else {
        return Vec::new();
    };
    let mut facts = Vec::with_capacity(sf.symbols.len() + sf.imports.len() + 1);
    facts.push((
        Fact::SemanticEntity {
            entity_id: EntityKey::file(rel).to_string(),
            language: sf.language.name().to_string(),
            symbol_count: sf.symbols.len(),
            import_count: sf.imports.len(),
            call_count,
            provenance: provenance.clone(),
        },
        base_variant.clone(),
    ));

    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for sym in &sf.symbols {
        let Some(fact_variant) = base_variant.merge(&extra_variant(&sym.range)) else {
            continue;
        };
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
        facts.push((
            Fact::Symbol {
                id,
                name: sym.name.clone(),
                kind: sym.kind.name().to_string(),
                file_path: rel.to_string(),
                provenance: provenance.clone(),
            },
            fact_variant,
        ));
    }

    for import in &sf.imports {
        let Some(fact_variant) = base_variant.merge(&extra_variant(&import.range)) else {
            continue;
        };
        let names = import
            .names
            .iter()
            .map(|n| match &n.alias {
                Some(alias) => format!("{} as {}", n.name, alias),
                None => n.name.clone(),
            })
            .collect();
        facts.push((
            Fact::Import {
                file_path: rel.to_string(),
                module: import.module.clone(),
                alias: import.alias.clone(),
                names,
                level: import.level,
                wildcard: import.wildcard,
                row: import.range.start_row,
                col: import.range.start_col,
                provenance: provenance.clone(),
            },
            fact_variant,
        ));
    }

    // Non-declaration name occurrences (2E/E2 `reference` facts):
    // call targets and import targets as written, with source
    // positions — the raw material for future reference/usage queries.
    for reference in sf.references() {
        let Some(fact_variant) = base_variant.merge(&extra_variant(&reference.range)) else {
            continue;
        };
        facts.push((
            Fact::Reference {
                kind: match reference.kind {
                    ReferenceKind::Call => "call",
                    ReferenceKind::Import => "import",
                }
                .to_string(),
                text: reference.text,
                file_path: rel.to_string(),
                row: reference.range.start_row,
                col: reference.range.start_col,
                provenance: provenance.clone(),
            },
            fact_variant,
        ));
    }

    // Comment facts (X18): raw comment text attributed to the
    // innermost enclosing symbol, or to the nearest following symbol
    // for leading doc/annotation comment blocks.
    for (comment, entity) in attributed_comments(sf) {
        let Some(fact_variant) = base_variant.merge(&extra_variant(&comment.range)) else {
            continue;
        };
        facts.push((
            Fact::Comment {
                file_path: rel.to_string(),
                row: comment.range.start_row,
                col: comment.range.start_col,
                text: comment.text.clone(),
                entity,
                provenance: provenance.clone(),
            },
            fact_variant,
        ));
    }

    facts
}

/// Maximum rows allowed between the end of a comment block and the
/// start of the symbol it is attributed to (one intervening line).
const COMMENT_ATTACH_GAP_ROWS: usize = 2;

/// Attribute each comment in `sf` to a symbol qualified name:
/// comments inside a symbol's range attach to the innermost
/// containing symbol; contiguous comment blocks directly above a
/// symbol (doc comments, leading annotations) attach to the nearest
/// following symbol within [`COMMENT_ATTACH_GAP_ROWS`]. Returns
/// `(comment, entity)` pairs in source order.
fn attributed_comments(
    sf: &SemanticFile,
) -> Vec<(&strata_core::semantic_model::Comment, Option<String>)> {
    // Group contiguous same-column comments into blocks so
    // multi-line doc comments attribute as a unit to the symbol they
    // precede. The column check keeps trailing comments on adjacent
    // code lines (`import os  # noqa`) out of the block.
    let mut blocks: Vec<(usize, usize)> = Vec::new(); // (first, last) comment indices
    for (i, c) in sf.comments.iter().enumerate() {
        match blocks.last_mut() {
            Some((_, last))
                if c.range.start_row <= sf.comments[*last].range.end_row + 1
                    && c.range.start_col == sf.comments[*last].range.start_col =>
            {
                *last = i;
            }
            _ => blocks.push((i, i)),
        }
    }

    // Symbols sorted by start position for containment/next-symbol
    // lookups.
    let mut symbols: Vec<&strata_core::semantic_model::Symbol> = sf.symbols.iter().collect();
    symbols.sort_by_key(|s| (s.range.start_row, s.range.start_col));

    let span = |s: &strata_core::semantic_model::Symbol| {
        (
            s.range.end_row.saturating_sub(s.range.start_row),
            s.range.end_col.saturating_sub(s.range.start_col),
        )
    };
    // Innermost symbol whose range contains the row.
    let container = |row: usize| -> Option<&strata_core::semantic_model::Symbol> {
        symbols
            .iter()
            .filter(|s| s.range.start_row <= row && row <= s.range.end_row)
            .min_by_key(|s| span(s))
            .copied()
    };
    // First symbol starting after `end_row` within the attach gap.
    // `use` bindings are skipped: doc/leading comments attach to
    // declarations, not import statements.
    let follower = |end_row: usize| -> Option<&strata_core::semantic_model::Symbol> {
        symbols
            .iter()
            .find(|s| {
                s.kind != strata_core::semantic_model::SymbolKind::Use
                    && s.range.start_row > end_row
            })
            .filter(|s| s.range.start_row - end_row <= COMMENT_ATTACH_GAP_ROWS)
            .copied()
    };

    let mut out = Vec::with_capacity(sf.comments.len());
    for (first, last) in blocks {
        let start = sf.comments[first].range.start_row;
        let end = sf.comments[last].range.end_row;
        let entity = container(start)
            .or_else(|| follower(end))
            .map(|s| s.qualified_name());
        for c in &sf.comments[first..=last] {
            out.push((c, entity.clone()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::semantic_model::{CallSite, Callee, FunctionCalls, Symbol};

    #[test]
    fn entity_facts_include_reference_facts() {
        let range = TextRange {
            start_byte: 0,
            end_byte: 10,
            start_row: 0,
            start_col: 0,
            end_row: 0,
            end_col: 10,
        };
        let mut sf = SemanticFile::empty(Language::Python);
        sf.symbols.push(Symbol {
            name: "f".to_string(),
            kind: SymbolKind::Function,
            range,
            detail: String::new(),
            container: None,
            signature: String::new(),
        });
        sf.calls.push(FunctionCalls {
            name: "f".to_string(),
            container: None,
            range,
            calls: vec![CallSite {
                callee: Callee::Path("g".to_string()),
                range: TextRange {
                    start_row: 3,
                    start_col: 4,
                    ..range
                },
            }],
        });
        let prov = Provenance {
            source: "a.py".to_string(),
            producer: PRODUCER.to_string(),
            ..Default::default()
        };
        let agnostic = Variant::agnostic();
        let facts = entity_facts(
            "a.py",
            &sf,
            1,
            &prov,
            &agnostic,
            &Variant::agnostic(),
            &|_| Variant::agnostic(),
        );
        let refs: Vec<_> = facts
            .iter()
            .filter_map(|(f, _)| match f {
                Fact::Reference {
                    kind,
                    text,
                    file_path,
                    row,
                    col,
                    ..
                } => Some((kind.as_str(), text.as_str(), file_path.as_str(), *row, *col)),
                _ => None,
            })
            .collect();
        assert_eq!(refs, vec![("call", "g", "a.py", 3, 4)]);
    }

    #[test]
    fn comment_facts_carry_attributed_entity() {
        use strata_core::semantic_model::Comment;

        let range = |sr: usize, er: usize| TextRange {
            start_byte: 0,
            end_byte: 0,
            start_row: sr,
            start_col: 0,
            end_row: er,
            end_col: 0,
        };
        let mut sf = SemanticFile::empty(Language::Rust);
        // `outer` spans rows 0-20; `inner` spans rows 5-10.
        sf.symbols.push(Symbol {
            name: "outer".into(),
            kind: SymbolKind::Function,
            range: range(0, 20),
            detail: String::new(),
            container: None,
            signature: String::new(),
        });
        sf.symbols.push(Symbol {
            name: "inner".into(),
            kind: SymbolKind::Function,
            range: range(5, 10),
            detail: String::new(),
            container: None,
            signature: String::new(),
        });
        sf.symbols.push(Symbol {
            name: "after".into(),
            kind: SymbolKind::Function,
            range: range(25, 30),
            detail: String::new(),
            container: None,
            signature: String::new(),
        });
        // Comment inside `inner` → innermost container.
        sf.comments.push(Comment {
            range: range(6, 6),
            text: "// TODO: inside inner".into(),
        });
        // Two contiguous doc lines above `after` → block attaches to `after`.
        sf.comments.push(Comment {
            range: range(22, 22),
            text: "/// docs line one".into(),
        });
        sf.comments.push(Comment {
            range: range(23, 23),
            text: "/// docs line two".into(),
        });
        // File-level comment far from any symbol → None.
        sf.comments.push(Comment {
            range: range(40, 40),
            text: "// stray note".into(),
        });

        let attributed = attributed_comments(&sf);
        assert_eq!(attributed.len(), 4);
        assert_eq!(attributed[0].1.as_deref(), Some("inner"));
        assert_eq!(attributed[1].1.as_deref(), Some("after"));
        assert_eq!(attributed[2].1.as_deref(), Some("after"));
        assert_eq!(attributed[3].1, None);

        // The facts themselves carry the entity through.
        let prov = Provenance {
            source: "a.rs".into(),
            producer: PRODUCER.to_string(),
            ..Default::default()
        };
        let agnostic = Variant::agnostic();
        let facts = entity_facts(
            "a.rs",
            &sf,
            0,
            &prov,
            &agnostic,
            &Variant::agnostic(),
            &|_| Variant::agnostic(),
        );
        let comments: Vec<_> = facts
            .iter()
            .filter_map(|(f, _)| match f {
                Fact::Comment { text, entity, .. } => Some((text.as_str(), entity.as_deref())),
                _ => None,
            })
            .collect();
        assert_eq!(comments.len(), 4);
        assert_eq!(comments[0], ("// TODO: inside inner", Some("inner")));
        assert_eq!(comments[3], ("// stray note", None));
    }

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
