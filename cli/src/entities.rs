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

use rayon::prelude::*;

use crate::concepts::semantic_file_and_diagnostics_cached;

/// Provenance producer tag for entity-extraction facts.
pub const PRODUCER: &str = "strata entities";

/// `input_digests` scope for entity-extraction runs (roadmap 4.1
/// digest-skip extension). `strata entities --db` and `strata analyze`
/// share this scope: both store identical facts for identical inputs,
/// so a recorded digest means "an entities pass last stored this
/// file's facts under these inputs". Only this module writes the
/// `strata entities`/`entities.parse` producers, so no external
/// emit path needs to invalidate the rows.
pub const DIGEST_SCOPE: &str = "entities";

/// Run-constant inputs folded into every per-file entity input
/// digest: crate version, semantic-model schema version (it lands in
/// every fact's provenance assumptions), the invocation variant, and
/// the effective project-config provenance (engine gates, `[scan]`
/// settings, assumption strings — path + content fingerprints of the
/// project and user-global configs). The artifact cache needs no
/// input: `semantic` cache entries store the `(SemanticFile,
/// diagnostics)` pair verbatim under a content+version key, so hits
/// and misses produce identical facts.
pub struct DigestContext {
    /// Pre-rendered constant component, unit-separator delimited.
    constant: String,
}

impl DigestContext {
    pub fn new(variant: &Variant, cfg: Option<&ProjectConfig>) -> Self {
        let variant_string = variant.to_canonical_string();
        let config = cfg.map(|c| c.provenance_assumption()).unwrap_or_default();
        let mut s = String::with_capacity(256);
        s.push_str("entities-input-v1");
        for field in [
            env!("CARGO_PKG_VERSION"),
            &SEMANTIC_SCHEMA_VERSION.to_string(),
            variant_string.as_str(),
            config.as_str(),
        ] {
            s.push('\x1f');
            s.push_str(field);
        }
        Self { constant: s }
    }
}

/// One scanned file's entity input digest plus the `source` string
/// its facts are stored under — `file.path`, the repo-relative path
/// every entity fact uses.
pub struct FileDigest {
    /// Repo-relative path — identical to [`FileComputation::rel`].
    pub source: String,
    /// Composite digest over every input that can change this file's
    /// stored entity facts; `None` when the file could not be read —
    /// callers treat it as a forced miss so the normal compute path
    /// reports the error.
    pub digest: Option<String>,
}

/// Compute `file`'s entity input digest — the skip check
/// [`extract_entities`] runs before paying for parse + variant
/// derivation + fact rewrites (roadmap 4.1 digest-skip extension).
/// The digest covers every input [`compute_file_entities`] can
/// observe: content bytes, language (frontend + diagnostic
/// extraction), compile-command defines and database path (C/C++
/// per-declaration variants + provenance), and the [`DigestContext`]
/// run constants.
fn file_digest(
    file: &scan::FileEntry,
    compile: Option<&(std::path::PathBuf, BTreeSet<String>)>,
    ctx: &DigestContext,
) -> FileDigest {
    let source = file.path.clone();
    // Languages without a semantic model never produce entity facts —
    // skip the content read entirely (they stay forced misses so the
    // compute path's `None` result is preserved).
    if !crate::concepts::language_has_semantic_model(file.language) {
        return FileDigest {
            source,
            digest: None,
        };
    }
    let digest = std::fs::read(&file.absolute_path).ok().map(|bytes| {
        // Mirrors `compute_file_entities`'s compile-command gate:
        // `Some` vs `None` selects different per-declaration variant
        // derivation, so both the marker and the effective defines +
        // database path (which lands in provenance assumptions) are
        // folded in.
        let defines = match compile {
            Some((db, defs)) => format!(
                "1\x1f{}\x1f{}",
                db.display(),
                defs.iter().cloned().collect::<Vec<_>>().join(",")
            ),
            None => "0".to_string(),
        };
        let content = strata_core::config::fnv1a64(&bytes);
        format!(
            "{:016x}",
            strata_core::config::fnv1a64(
                format!(
                    "{}\x1f{}\x1f{}\x1f{:016x}",
                    ctx.constant,
                    file.language.name(),
                    defines,
                    content
                )
                .as_bytes()
            )
        )
    });
    FileDigest { source, digest }
}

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
    /// Files skipped because their stored input digest matched
    /// (roadmap 4.1 digest-skip extension) — their facts were kept
    /// untouched, so they contribute nothing to the other counters.
    pub skipped: usize,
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

    // Compile-command resolution is serial up front (the resolver
    // caches databases in interior-mutability state that is not
    // `Sync`); only C/C++ files consult it, and only when facts will
    // be stored — matching the previous inline behavior.
    let compile_pre: Vec<Option<(std::path::PathBuf, BTreeSet<String>)>> = if store.is_some() {
        let mut resolver = CompileCommandResolver::new();
        repo.files
            .iter()
            .map(|file| {
                if matches!(file.language, Language::C | Language::Cpp) {
                    resolver
                        .find_for_file(&file.absolute_path)
                        .map(|(db, entry)| (db, entry.defined_macros()))
                } else {
                    None
                }
            })
            .collect()
    } else {
        vec![None; repo.files.len()]
    };

    // Digest-skip incremental reruns (roadmap 4.1): hash every
    // file's entity inputs in parallel and skip files whose stored
    // digest matches — their facts are already correct, so no parse,
    // variant derivation, delete, or insert runs for them. Only
    // store-backed runs participate; `--db`-less reporting always
    // lowers every file.
    let want_facts = store.is_some();
    let digest_ctx = store.map(|_| DigestContext::new(variant, cfg));
    let digests: Vec<FileDigest> = match &digest_ctx {
        Some(ctx) => repo
            .files
            .par_iter()
            .enumerate()
            .map(|(i, file)| file_digest(file, compile_pre.get(i).and_then(|o| o.as_ref()), ctx))
            .collect(),
        None => Vec::new(),
    };
    let stored = match store {
        Some(s) => match s.input_digests(DIGEST_SCOPE) {
            Ok(m) => Some(m),
            Err(e) => {
                eprintln!("warning: cannot read input digests ({e}); recomputing all files");
                None
            }
        },
        None => None,
    };
    // Indices of files that still need compute. `digest: None`
    // (unreadable file) is a forced miss so the compute path reports
    // the error exactly as before.
    let todo: Vec<usize> = match (&digest_ctx, &stored) {
        (Some(_), Some(stored)) => (0..repo.files.len())
            .filter(|&i| {
                digests[i]
                    .digest
                    .as_ref()
                    .is_none_or(|dg| stored.get(&digests[i].source) != Some(dg))
            })
            .collect(),
        _ => (0..repo.files.len()).collect(),
    };
    let mut summary = EntitiesSummary {
        skipped: repo.files.len() - todo.len(),
        ..Default::default()
    };

    // Per-file compute (semantic lowering — cache-backed — plus
    // `VariantFile` parsing and fact construction) runs in parallel;
    // fact-store writes stay serial in file order so rowids and
    // replace-on-rerun semantics are unchanged (roadmap 4.1,
    // decisions/rayon-parallelism.md).
    let works: Vec<Option<FileComputation>> = todo
        .par_iter()
        .map(|&i| {
            let file = &repo.files[i];
            compute_file_entities(
                file,
                compile_pre.get(i).and_then(|o| o.as_ref()),
                want_facts,
                variant,
                cfg,
                cache,
            )
        })
        .collect();

    for (&i, work) in todo.iter().zip(works) {
        let Some(work) = work else { continue };
        summary.files += 1;
        summary.calls += work.calls;
        summary.references += work.references;
        summary.comments += work.comments;
        if let Some(store) = store {
            // One transaction per file collapses the per-fact
            // autocommits into a single commit (roadmap 4.1).
            store
                .transact(|_| -> io::Result<()> {
                    // Replace-on-rerun: drop this file's prior entity facts.
                    store
                        .delete_for_source(PRODUCER, &work.rel)
                        .map_err(io::Error::other)?;
                    // Parse diagnostics live under their own producer so they
                    // are replaced independently of entity facts (2E/E3).
                    const DIAG_PRODUCER: &str = "entities.parse";
                    store
                        .delete_for_source(DIAG_PRODUCER, &work.rel)
                        .map_err(io::Error::other)?;
                    for fact in &work.diagnostics {
                        store
                            .insert_with_variant(fact, variant)
                            .map_err(io::Error::other)?;
                    }
                    for (fact, fact_variant) in &work.facts {
                        store
                            .insert_with_variant(fact, fact_variant)
                            .map_err(io::Error::other)?;
                    }
                    Ok(())
                })
                .map_err(io::Error::other)??;
            // Record the input digest only after the file's facts were
            // fully rewritten — a failed store leaves the file eligible
            // for recompute next run.
            if let Some(dg) = &digests[i].digest {
                let _ = store.put_input_digest(DIGEST_SCOPE, &digests[i].source, dg);
            }
        }
        summary.entities += 1;
        summary.symbols += work.symbols;
        summary.imports += work.imports;
    }
    Ok(summary)
}

/// Per-file entity-extraction products computed in parallel by
/// [`extract_entities`]: ready-to-insert diagnostic and entity facts
/// plus the summary counters they imply.
struct FileComputation {
    /// Repo-relative file path (fact `source`).
    rel: String,
    /// `entities.parse` diagnostic facts for this file.
    diagnostics: Vec<Fact>,
    /// `(fact, variant)` entity facts for this file.
    facts: Vec<(Fact, Variant)>,
    symbols: usize,
    imports: usize,
    calls: usize,
    references: usize,
    comments: usize,
}

/// Lower one file to its semantic model and build its fact lists —
/// the parallel half of [`extract_entities`]. Returns `None` for
/// files with no semantic model (unparseable languages/read errors).
/// `compile` carries the file's pre-resolved compile-command
/// `(database, defines)` pair for C/C++ (see the caller).
fn compute_file_entities(
    file: &scan::FileEntry,
    compile: Option<&(std::path::PathBuf, BTreeSet<String>)>,
    want_facts: bool,
    variant: &Variant,
    cfg: Option<&ProjectConfig>,
    cache: Option<&strata_core::cache::ContentCache>,
) -> Option<FileComputation> {
    let (sf, diags) =
        semantic_file_and_diagnostics_cached(&file.absolute_path, file.language, cache)?;
    let rel = file.path.clone();
    let call_count: usize = sf.calls.iter().map(|c| c.calls.len()).sum();
    let references = sf.references().len();
    let comments = sf.comments.len();
    let symbols = sf.symbols.len();
    let imports = sf.imports.len();

    if !want_facts {
        return Some(FileComputation {
            rel,
            diagnostics: Vec::new(),
            facts: Vec::new(),
            symbols,
            imports,
            calls: call_count,
            references,
            comments,
        });
    }

    let (compile_db, compile_defines) = match compile {
        Some((db, defs)) => (Some(db.as_path()), Some(defs)),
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
            .map(|f| f.variant_for_range(range, compile_defines))
            .unwrap_or_else(Variant::agnostic)
    };

    let provenance = file_provenance(&rel, cfg, compile_db);
    const DIAG_PRODUCER: &str = "entities.parse";
    let diagnostics = diags
        .iter()
        .map(|d| Fact::Diagnostic {
            diagnostic: d.clone(),
            provenance: Provenance {
                producer: DIAG_PRODUCER.to_string(),
                certainty: Certainty::Certain,
                ..provenance.clone()
            },
        })
        .collect();
    let facts = entity_facts(
        &rel,
        &sf,
        call_count,
        &provenance,
        variant,
        &file_variant,
        &extra_variant,
    );
    Some(FileComputation {
        rel,
        diagnostics,
        facts,
        symbols,
        imports,
        calls: call_count,
        references,
        comments,
    })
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
                id: id.clone(),
                name: sym.name.clone(),
                kind: sym.kind.name().to_string(),
                file_path: rel.to_string(),
                provenance: provenance.clone(),
            },
            fact_variant.clone(),
        ));
        if !sym.attributes.is_empty() {
            facts.push((
                Fact::SymbolAttribute {
                    entity_id: id.clone(),
                    attributes: sym.attributes.clone(),
                    file_path: rel.to_string(),
                    row: sym.range.start_row,
                    col: sym.range.start_col,
                    provenance: provenance.clone(),
                },
                fact_variant.clone(),
            ));
        }
        if let Some(visibility) = &sym.visibility {
            facts.push((
                Fact::SymbolVisibility {
                    entity_id: id,
                    visibility: visibility.clone(),
                    file_path: rel.to_string(),
                    row: sym.range.start_row,
                    col: sym.range.start_col,
                    provenance: provenance.clone(),
                },
                fact_variant,
            ));
        }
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
            attributes: Vec::new(),
            visibility: None,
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
            attributes: Vec::new(),
            visibility: None,
            name: "outer".into(),
            kind: SymbolKind::Function,
            range: range(0, 20),
            detail: String::new(),
            container: None,
            signature: String::new(),
        });
        sf.symbols.push(Symbol {
            attributes: Vec::new(),
            visibility: None,
            name: "inner".into(),
            kind: SymbolKind::Function,
            range: range(5, 10),
            detail: String::new(),
            container: None,
            signature: String::new(),
        });
        sf.symbols.push(Symbol {
            attributes: Vec::new(),
            visibility: None,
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
    fn attribute_and_visibility_facts_emitted() {
        let range = TextRange {
            start_byte: 0,
            end_byte: 10,
            start_row: 0,
            start_col: 0,
            end_row: 0,
            end_col: 10,
        };
        let mut sf = SemanticFile::empty(Language::Rust);
        sf.symbols.push(Symbol {
            attributes: vec!["test".to_string()],
            visibility: Some("public".to_string()),
            name: "api_fn".to_string(),
            kind: SymbolKind::Function,
            range,
            detail: String::new(),
            container: None,
            signature: String::new(),
        });
        sf.symbols.push(Symbol {
            attributes: Vec::new(),
            visibility: None,
            name: "plain".to_string(),
            kind: SymbolKind::Function,
            range,
            detail: String::new(),
            container: None,
            signature: String::new(),
        });
        let prov = Provenance {
            source: "a.rs".to_string(),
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
        let attrs: Vec<_> = facts
            .iter()
            .filter_map(|(f, _)| match f {
                Fact::SymbolAttribute {
                    entity_id,
                    attributes,
                    ..
                } => Some((entity_id.as_str(), attributes.as_slice())),
                _ => None,
            })
            .collect();
        assert_eq!(attrs.len(), 1);
        assert!(attrs[0].0.ends_with("::api_fn"));
        assert_eq!(attrs[0].1, &["test".to_string()][..]);
        let vis: Vec<_> = facts
            .iter()
            .filter_map(|(f, _)| match f {
                Fact::SymbolVisibility {
                    entity_id,
                    visibility,
                    ..
                } => Some((entity_id.as_str(), visibility.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(vis.len(), 1);
        assert!(vis[0].0.ends_with("::api_fn"));
        assert_eq!(vis[0].1, "public");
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
