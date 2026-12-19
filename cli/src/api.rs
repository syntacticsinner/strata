//! `strata api`: public/protected API surface listing over stored
//! `symbol_visibility` facts (capability catalog X19 —
//! `docs/planning/capability-extensions.md`).
//!
//! `core` visibility extraction (`Symbol::visibility`) is emitted
//! by `strata entities --db` as one `symbol_visibility` fact per
//! symbol that carries a visibility; this command renders the
//! surface grouped by visibility label. Rows carry the canonical
//! variant string they were extracted under; `--variant` keeps only
//! facts whose stored variant constraints are satisfied by the
//! requested configuration (`Variant::allows` direction, mirroring
//! `FactStore::query_by_type_for_configuration`). Without `--variant`
//! all variants are listed, so multi-variant stores may show an
//! entity once per variant.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use rusqlite::Result as SqliteResult;

use strata_core::error::ErrorClass;
use strata_core::fact_store::{Fact, FactStore};
use strata_core::result::ResultEnvelope;
use strata_core::variant::Variant;

use crate::cli_error;
use crate::page::Page;

/// Parsed `strata api` options.
#[derive(Debug, Default)]
pub struct ApiOptions {
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
    /// Restrict the listing to symbols whose entity id contains
    /// this substring (case-insensitive).
    pub entity: Option<String>,
    /// Restrict the listing to one visibility label
    /// (`public`, `protected`, `package`, `restricted`,
    /// `private` — the canonical `Symbol::visibility` vocabulary).
    pub visibility: Option<String>,
    /// Restrict the listing to facts whose stored variant
    /// constraints are satisfied by this configuration
    /// (canonical `Variant` string, e.g. `{"platform":"linux"}`;
    /// `"{}"` selects only variant-agnostic facts).
    pub variant: Option<Variant>,
    /// Maximum rows returned (`--limit`); offset-paginated like
    /// `strata findings`.
    pub limit: Option<usize>,
    /// Offset into the row list (`--cursor`, default 0).
    pub cursor: Option<usize>,
    /// Group the surface by variant instead of listing rows
    /// (`--variant-diff`, X19): entities whose recorded visibility or
    /// fact presence differs across observed variants are reported as
    /// conditional; mutually exclusive with `--variant`, `--visibility`,
    /// `--limit`, and `--cursor`.
    pub variant_diff: bool,
}

/// One rendered API-surface row.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ApiRow {
    /// Entity id of the visible symbol.
    pub entity_id: String,
    /// Visibility label as extracted by the frontend.
    pub visibility: String,
    /// File the symbol is defined in.
    pub file_path: String,
    /// 1-based row of the definition.
    pub row: usize,
    /// 1-based column of the definition.
    pub col: usize,
    /// Canonical variant string the fact was extracted under
    /// (`"{}"` for variant-agnostic or untagged legacy rows).
    pub variant: String,
}

/// Collect `symbol_visibility` facts into sorted rows, applying
/// the `--entity`/`--visibility` filters.
fn collect(store: &FactStore, opts: &ApiOptions) -> SqliteResult<Vec<ApiRow>> {
    let facts = store.query_by_type_with_variants("symbol_visibility")?;
    let mut rows: Vec<ApiRow> = facts
        .iter()
        .filter_map(|(fact, variant)| {
            let Fact::SymbolVisibility {
                entity_id,
                visibility,
                file_path,
                row,
                col,
                ..
            } = fact
            else {
                return None;
            };
            // `--variant` keeps facts whose stored variant tag is
            // satisfied by the requested configuration — the same
            // `allows` direction as
            // `FactStore::query_by_type_for_configuration`. Untagged
            // legacy rows count as agnostic.
            if let Some(requested) = &opts.variant {
                let stored = variant
                    .as_deref()
                    .and_then(Variant::from_canonical_string)
                    .unwrap_or_default();
                if !stored.allows(requested) {
                    return None;
                }
            }
            Some(ApiRow {
                entity_id: entity_id.clone(),
                visibility: visibility.clone(),
                file_path: file_path.clone(),
                row: *row + 1,
                col: *col + 1,
                variant: variant.clone().unwrap_or_else(|| "{}".to_string()),
            })
        })
        .collect();
    if let Some(entity) = &opts.entity {
        let needle = entity.to_lowercase();
        rows.retain(|r| r.entity_id.to_lowercase().contains(&needle));
    }
    if let Some(visibility) = &opts.visibility {
        rows.retain(|r| r.visibility == *visibility);
    }
    rows.sort_by(|a, b| {
        a.entity_id
            .cmp(&b.entity_id)
            .then(a.file_path.cmp(&b.file_path))
            .then(a.row.cmp(&b.row))
    });
    Ok(rows)
}

/// One entity whose API-surface facts differ across variants.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ConditionalApiEntity {
    /// Entity id of the symbol.
    pub entity_id: String,
    /// Canonical variant strings the entity has `symbol_visibility`
    /// facts under.
    pub present_under: Vec<String>,
    /// Observed variants the entity has no `symbol_visibility` fact
    /// under.
    pub absent_under: Vec<String>,
    /// Visibility values recorded per variant (sorted, deduplicated).
    pub visibilities: Vec<(String, Vec<String>)>,
}

/// Variant-differential view over `symbol_visibility` facts (X19):
/// entities stable across every observed variant vs entities whose
/// recorded visibility or fact presence is configuration-dependent.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ApiVariantDiff {
    /// Every canonical variant string observed on facts (`"{}"` for
    /// variant-agnostic or untagged legacy rows), sorted.
    pub variants: Vec<String>,
    /// Entity ids whose visibility is identical under every observed
    /// variant and present under all of them.
    pub shared: Vec<String>,
    /// Entities absent under at least one variant or recording
    /// different visibility values across variants.
    pub conditional: Vec<ConditionalApiEntity>,
}

/// Compute the variant differential over `symbol_visibility` facts —
/// one `(entity_id, variant, visibility)` triple per fact; duplicate
/// rows collapse (presence and value-set, not count, drive the diff).
fn collect_diff(store: &FactStore, entity: Option<&str>) -> SqliteResult<ApiVariantDiff> {
    let facts = store.query_by_type_with_variants("symbol_visibility")?;
    // entity -> variant -> set of visibility values
    let mut by_entity: std::collections::BTreeMap<
        String,
        std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    > = std::collections::BTreeMap::new();
    let mut all: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (fact, variant) in &facts {
        let Fact::SymbolVisibility {
            entity_id,
            visibility,
            ..
        } = fact
        else {
            continue;
        };
        if let Some(needle) = entity {
            if !entity_id.to_lowercase().contains(&needle.to_lowercase()) {
                continue;
            }
        }
        let v = variant.clone().unwrap_or_else(|| "{}".to_string());
        by_entity
            .entry(entity_id.clone())
            .or_default()
            .entry(v.clone())
            .or_default()
            .insert(visibility.clone());
        all.insert(v);
    }
    let variants: Vec<String> = all.iter().cloned().collect();
    let mut diff = ApiVariantDiff {
        variants: variants.clone(),
        shared: Vec::new(),
        conditional: Vec::new(),
    };
    for (entity_id, per_variant) in by_entity {
        let present: std::collections::BTreeSet<String> = per_variant.keys().cloned().collect();
        let absent: Vec<String> = variants
            .iter()
            .filter(|v| !present.contains(*v))
            .cloned()
            .collect();
        // Distinct visibility values across variants — an entity
        // recording `public` under one variant and `private` under
        // another has a configuration-dependent surface.
        let distinct: std::collections::BTreeSet<&String> =
            per_variant.values().flatten().collect();
        let uniform = distinct.len() <= 1;
        if absent.is_empty() && uniform {
            diff.shared.push(entity_id);
        } else {
            diff.conditional.push(ConditionalApiEntity {
                entity_id,
                present_under: present.into_iter().collect(),
                absent_under: absent,
                visibilities: per_variant
                    .into_iter()
                    .map(|(v, values)| (v, values.into_iter().collect()))
                    .collect(),
            });
        }
    }
    Ok(diff)
}

/// Run `strata api <facts.db>`.
pub fn run(db_path: &str, opts: &ApiOptions, out: &mut dyn Write) -> ExitCode {
    let store = match FactStore::open(Path::new(db_path)) {
        Ok(s) => s,
        Err(e) => {
            return cli_error(
                opts.json,
                "store_error",
                ErrorClass::Internal,
                format!("error opening fact store {db_path}: {e}"),
            );
        }
    };
    if opts.variant_diff
        && (opts.variant.is_some()
            || opts.visibility.is_some()
            || opts.limit.is_some()
            || opts.cursor.is_some())
    {
        return cli_error(
            opts.json,
            "usage_error",
            ErrorClass::Usage,
            "error: --variant-diff cannot be combined with --variant, --visibility, --limit, or --cursor".to_string(),
        );
    }
    if opts.variant_diff {
        let diff = match collect_diff(&store, opts.entity.as_deref()) {
            Ok(d) => d,
            Err(e) => {
                return cli_error(
                    opts.json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error querying symbol_visibility facts: {e}"),
                );
            }
        };
        let request = serde_json::json!({
            "db": db_path,
            "entity": opts.entity,
            "variant_diff": true,
        });
        if opts.json {
            let env = ResultEnvelope::new(
                "api",
                request,
                serde_json::json!({
                    "variants": diff.variants,
                    "shared": diff.shared,
                    "conditional": diff.conditional,
                }),
            );
            let _ = writeln!(out, "{}", env.to_json_string_pretty());
        } else {
            let _ = writeln!(
                out,
                "{} variant(s), {} stable, {} conditional:",
                diff.variants.len(),
                diff.shared.len(),
                diff.conditional.len()
            );
            for entity in &diff.shared {
                let _ = writeln!(out, "  stable      {entity}");
            }
            for c in &diff.conditional {
                let _ = writeln!(
                    out,
                    "  conditional {} (present: {}, absent: {})",
                    c.entity_id,
                    c.present_under.join(", "),
                    c.absent_under.join(", ")
                );
                for (variant, values) in &c.visibilities {
                    let _ = writeln!(out, "    [{}] {}", variant, values.join(", "));
                }
            }
        }
        return ExitCode::SUCCESS;
    }
    let rows = match collect(&store, opts) {
        Ok(rows) => rows,
        Err(e) => {
            return cli_error(
                opts.json,
                "store_error",
                ErrorClass::Internal,
                format!("error querying symbol_visibility facts: {e}"),
            );
        }
    };

    // Offset pagination over the entity-sorted row list.
    let (page, shown) = Page::slice(&rows, opts.limit, opts.cursor);
    let paginated = Page::requested(opts.limit, opts.cursor);
    let request = serde_json::json!({
        "db": db_path,
        "entity": opts.entity,
        "visibility": opts.visibility,
        "variant": opts.variant.as_ref().map(Variant::to_canonical_string),
        "limit": opts.limit,
        "cursor": opts.cursor,
    });
    if opts.json {
        let mut env = ResultEnvelope::new(
            "api",
            request,
            serde_json::json!({
                "count": rows.len(),
                "returned": page.returned,
                "symbols": shown,
            }),
        );
        if paginated {
            env = env.page(page.info(opts.limit));
        }
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(
            out,
            "{} visible symbol(s) in {db_path}{}:",
            rows.len(),
            page.range_suffix(paginated)
        );
        for row in shown {
            let variant = if row.variant == "{}" {
                String::new()
            } else {
                format!(" [{}]", row.variant)
            };
            let _ = writeln!(
                out,
                "  {:<10} {} {}:{}:{}{}",
                row.visibility, row.entity_id, row.file_path, row.row, row.col, variant
            );
        }
        if let Some(line) = page.more_line("symbol(s)") {
            let _ = writeln!(out, "{line}");
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use strata_core::fact_store::Provenance;

    fn temp_store(tag: &str) -> (std::path::PathBuf, FactStore) {
        let dir = std::env::temp_dir().join(format!("strata-api-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        (dir, store)
    }

    fn insert_visibility(
        store: &FactStore,
        entity: &str,
        visibility: &str,
        path: &str,
        row: usize,
    ) {
        store
            .insert(&Fact::SymbolVisibility {
                entity_id: entity.into(),
                visibility: visibility.into(),
                file_path: path.into(),
                row,
                col: 0,
                provenance: Provenance {
                    source: path.into(),
                    producer: "strata entities".into(),
                    ..Default::default()
                },
            })
            .unwrap();
    }

    #[test]
    fn run_lists_and_filters() {
        let (dir, store) = temp_store("run");
        insert_visibility(&store, "crate::api::public_fn", "public", "a.rs", 3);
        insert_visibility(&store, "crate::api::helper", "private", "a.rs", 9);
        insert_visibility(&store, "crate::other::open", "protected", "b.rs", 1);
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(&db_s, &ApiOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("3 visible symbol(s)"), "{text}");
        assert!(text.contains("crate::api::public_fn a.rs:4:1"), "{text}");

        // --visibility filter narrows to one label.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &ApiOptions {
                visibility: Some("public".into()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("1 visible symbol(s)"), "{text}");
        assert!(!text.contains("helper"), "{text}");

        // --entity filter matches entity ids case-insensitively.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &ApiOptions {
                entity: Some("OTHER".into()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("1 visible symbol(s)"), "{text}");
        assert!(text.contains("crate::other::open"), "{text}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn list_paginates_with_limit_and_cursor() {
        let (dir, store) = temp_store("page");
        for i in 0..3 {
            insert_visibility(&store, &format!("m::s{i}"), "public", "a.rs", i);
        }
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(
            &db_s,
            &ApiOptions {
                limit: Some(2),
                json: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let doc: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(doc["results"]["count"], 3);
        assert_eq!(doc["results"]["returned"], 2);
        assert_eq!(doc["page"]["truncated"], true);
        assert_eq!(doc["page"]["cursor"], "2");

        let _ = fs::remove_dir_all(&dir);
    }

    fn insert_visibility_tagged(
        store: &FactStore,
        entity: &str,
        visibility: &str,
        path: &str,
        row: usize,
        variant: Option<&Variant>,
    ) {
        store
            .insert_with_variant(
                &Fact::SymbolVisibility {
                    entity_id: entity.into(),
                    visibility: visibility.into(),
                    file_path: path.into(),
                    row,
                    col: 0,
                    provenance: Provenance {
                        source: path.into(),
                        producer: "strata entities".into(),
                        ..Default::default()
                    },
                },
                &variant.cloned().unwrap_or_default(),
            )
            .unwrap();
    }

    #[test]
    fn variant_filter_keeps_satisfied_facts() {
        let (dir, store) = temp_store("variant");
        let linux = Variant::platform("linux");
        let windows = Variant::platform("windows");
        insert_visibility_tagged(&store, "m::unix_only", "public", "a.rs", 0, Some(&linux));
        insert_visibility_tagged(&store, "m::win_only", "public", "a.rs", 1, Some(&windows));
        insert_visibility_tagged(&store, "m::everywhere", "public", "a.rs", 2, None);
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        // No --variant: all three rows, tagged rows carry their
        // canonical variant string.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &ApiOptions {
                json: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let doc: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(doc["results"]["count"], 3);
        let symbols = doc["results"]["symbols"].as_array().unwrap();
        let unix = symbols
            .iter()
            .find(|s| s["entity_id"] == "m::unix_only")
            .unwrap();
        assert_eq!(unix["variant"], linux.to_canonical_string());
        let everywhere = symbols
            .iter()
            .find(|s| s["entity_id"] == "m::everywhere")
            .unwrap();
        assert_eq!(everywhere["variant"], "{}");

        // --variant linux keeps the linux-tagged and agnostic rows.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &ApiOptions {
                variant: Some(linux.clone()),
                json: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let doc: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(doc["results"]["count"], 2);
        let ids: Vec<&str> = doc["results"]["symbols"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["entity_id"].as_str().unwrap())
            .collect();
        assert!(ids.contains(&"m::unix_only"), "{ids:?}");
        assert!(ids.contains(&"m::everywhere"), "{ids:?}");
        assert!(!ids.contains(&"m::win_only"), "{ids:?}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn variant_diff_reports_conditional_surface() {
        let (dir, store) = temp_store("vdiff");
        let linux = Variant::platform("linux");
        let windows = Variant::platform("windows");
        // Stable: public under both variants.
        insert_visibility_tagged(&store, "m::stable", "public", "a.rs", 0, Some(&linux));
        insert_visibility_tagged(&store, "m::stable", "public", "a.rs", 0, Some(&windows));
        // Conditional by value: public on linux, private on windows.
        insert_visibility_tagged(&store, "m::flip", "public", "a.rs", 1, Some(&linux));
        insert_visibility_tagged(&store, "m::flip", "private", "a.rs", 1, Some(&windows));
        // Conditional by presence: only under linux.
        insert_visibility_tagged(&store, "m::unix_only", "public", "a.rs", 2, Some(&linux));
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(
            &db_s,
            &ApiOptions {
                variant_diff: true,
                json: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let doc: serde_json::Value = serde_json::from_slice(&out).unwrap();
        let results = &doc["results"];
        assert_eq!(results["variants"].as_array().unwrap().len(), 2);
        let shared: Vec<&str> = results["shared"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap())
            .collect();
        assert_eq!(shared, vec!["m::stable"]);
        let conditional = results["conditional"].as_array().unwrap();
        assert_eq!(conditional.len(), 2, "{conditional:?}");
        let flip = conditional
            .iter()
            .find(|c| c["entity_id"] == "m::flip")
            .unwrap();
        assert_eq!(flip["present_under"].as_array().unwrap().len(), 2);
        let unix = conditional
            .iter()
            .find(|c| c["entity_id"] == "m::unix_only")
            .unwrap();
        assert_eq!(unix["absent_under"].as_array().unwrap().len(), 1);
        assert_eq!(
            unix["absent_under"][0].as_str().unwrap(),
            windows.to_canonical_string()
        );

        // --variant-diff rejects pagination/filter combos.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &ApiOptions {
                variant_diff: true,
                limit: Some(5),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::FAILURE);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_store_reports_zero() {
        let (dir, _store) = temp_store("empty");
        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(&db_s, &ApiOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("0 visible symbol(s)"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }
}
