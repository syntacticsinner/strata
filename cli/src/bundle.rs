//! `strata bundle`: budgeted, self-contained evidence bundle for a
//! single entity (capability catalog X40 first slice —
//! `docs/planning/capability-extensions.md`,
//! `docs/decisions/evidence-bundles.md`).
//!
//! The bundle is a `strata-bundle/1` JSON document assembling the
//! entity's store evidence in the same verbatim row shape as
//! `strata export` (`cli::facts::exported_to_json`): identity facts,
//! resolved call edges, low-confidence call candidates, finding
//! facts with their provenance envelopes (including `derived_from`
//! premise links), and concept classifications/overrides. Every
//! section is capped by `--limit` with a `truncated` flag so the
//! document stays budget-sized; `--limit 0` is unbounded.
//!
//! Entity resolution and section semantics mirror `strata dossier`
//! (X43): canonical id, `::`-qualified suffix, or unique leaf name
//! via [`crate::dossier::resolve`].

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use strata_core::error::ErrorClass;
use strata_core::fact_store::{ExportedFact, FactQuery, FactStore};
use strata_core::findings::FINDING_FACT_TYPES;

use crate::cli_error;
use crate::dossier;
use crate::facts::exported_to_json;

/// Parsed `strata bundle` options.
#[derive(Debug)]
pub struct BundleOptions {
    /// Per-section row cap (`--limit`; default 100, `0` = unbounded).
    pub limit: usize,
    /// Write the bundle document to this path instead of stdout.
    pub out: Option<String>,
    /// Emit `strata-error/1` envelopes on failure (`--json`).
    pub json: bool,
}

impl Default for BundleOptions {
    fn default() -> Self {
        Self {
            limit: 100,
            out: None,
            json: false,
        }
    }
}

/// Run `query_exported` for one fact type plus optional extra
/// equality filters, mapping store errors to CLI error strings.
fn query(
    store: &FactStore,
    fact_type: &str,
    function: Option<&str>,
    name: Option<&str>,
    caller: Option<&str>,
    callee: Option<&str>,
) -> Result<Vec<ExportedFact>, String> {
    store
        .query_exported(&FactQuery {
            fact_type: Some(fact_type.to_string()),
            function: function.map(str::to_string),
            name: name.map(str::to_string),
            caller: caller.map(str::to_string),
            callee: callee.map(str::to_string),
            ..Default::default()
        })
        .map_err(|e| format!("error querying {fact_type} facts: {e}"))
}

/// `data` payload field as a string, for entity-id filtering on
/// fact types without a dedicated index column.
fn data_field(row: &ExportedFact, key: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(&row.data).ok()?;
    v[key].as_str().map(str::to_string)
}

/// Apply the per-section budget: emit at most `limit` rows (0 =
/// unbounded) and report whether rows were dropped.
fn budget(rows: Vec<ExportedFact>, limit: usize) -> (Vec<ExportedFact>, bool) {
    if limit == 0 || rows.len() <= limit {
        (rows, false)
    } else {
        (rows.into_iter().take(limit).collect(), true)
    }
}

/// Serialize a budgeted row set as `{ "facts": [...], "total": n,
/// "truncated": bool }` using the export row shape.
fn section(rows: Vec<ExportedFact>, limit: usize) -> serde_json::Value {
    let total = rows.len();
    let (kept, truncated) = budget(rows, limit);
    serde_json::json!({
        "facts": kept.iter().map(exported_to_json).collect::<Vec<_>>(),
        "total": total,
        "truncated": truncated,
    })
}

/// The `function`-column names a function-kind entity's finding
/// facts may be stored under — mirrors `dossier::entity_findings`:
/// the CFG graph name is the leaf for free functions and
/// `Container::name` for methods.
fn function_names(resolved: &dossier::Resolved) -> Vec<String> {
    let leaf = resolved
        .id
        .rsplit("::")
        .next()
        .unwrap_or(&resolved.name)
        .to_string();
    let mut names = vec![leaf];
    if let Some(rest) = resolved.id.strip_prefix("function:") {
        if let Some((_, qname)) = rest.rsplit_once("::") {
            names.push(qname.to_string());
        }
    }
    names
}

/// Finding facts for the entity across all finding families,
/// deduplicated by `(fact_type, data)` and serialized with their
/// fact type tag.
fn finding_rows(
    store: &FactStore,
    resolved: &dossier::Resolved,
) -> Result<Vec<serde_json::Value>, String> {
    if resolved.kind.as_deref() != Some("function") {
        return Ok(Vec::new());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for fact_type in FINDING_FACT_TYPES {
        for name in function_names(resolved) {
            for row in query(store, fact_type, Some(&name), None, None, None)? {
                if seen.insert(((*fact_type).to_string(), row.data.clone())) {
                    out.push(serde_json::json!({
                        "type": fact_type,
                        "fact": exported_to_json(&row),
                    }));
                }
            }
        }
    }
    Ok(out)
}

/// `call_candidate` rows touching the entity (low-confidence call
/// hints — same matching as `dossier`).
fn candidate_rows(
    store: &FactStore,
    resolved: &dossier::Resolved,
    callers: bool,
) -> Result<Vec<ExportedFact>, String> {
    let mut out = Vec::new();
    for row in query(store, "call_candidate", None, None, None, None)? {
        let is_match = match (
            callers,
            data_field(&row, "candidate"),
            data_field(&row, "caller"),
        ) {
            // Entity is the candidate callee → the row is a possible caller.
            (true, Some(candidate), _) => candidate == resolved.id,
            // Entity is the caller → the row hints at a possible callee.
            (false, _, Some(caller)) => caller == resolved.id,
            _ => false,
        };
        if is_match {
            out.push(row);
        }
    }
    Ok(out)
}

/// Rows of `fact_type` whose `data.<key>` equals `entity_id`
/// (concept classifications/overrides carry `entity_id` in the
/// payload, not an index column).
fn entity_rows(
    store: &FactStore,
    fact_type: &str,
    key: &str,
    entity_id: &str,
) -> Result<Vec<ExportedFact>, String> {
    Ok(query(store, fact_type, None, None, None, None)?
        .into_iter()
        .filter(|r| data_field(r, key).as_deref() == Some(entity_id))
        .collect())
}

/// Run `strata bundle <facts.db> <entity>`.
pub fn run(db_path: &str, entity_arg: &str, opts: &BundleOptions, out: &mut dyn Write) -> ExitCode {
    let limit = opts.limit;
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
    let resolved = match dossier::resolve(&store, entity_arg) {
        Ok(r) => r,
        Err(e) => {
            return cli_error(opts.json, "not_found", ErrorClass::NotFound, e);
        }
    };

    // Identity facts: the entity's `symbol` row(s) (matched on the
    // payload id — `name` is only the leaf) plus its `semantic_entity`
    // anchor when one exists.
    let symbols = match query(&store, "symbol", None, Some(&resolved.name), None, None) {
        Ok(rows) => rows
            .into_iter()
            .filter(|r| data_field(r, "id").as_deref() == Some(resolved.id.as_str()))
            .collect::<Vec<_>>(),
        Err(e) => return cli_error(opts.json, "store_error", ErrorClass::Internal, e),
    };
    let anchors = match entity_rows(&store, "semantic_entity", "entity_id", &resolved.id) {
        Ok(rows) => rows,
        Err(e) => return cli_error(opts.json, "store_error", ErrorClass::Internal, e),
    };
    let callers = match query(&store, "call_edge", None, None, None, Some(&resolved.id)) {
        Ok(rows) => rows,
        Err(e) => return cli_error(opts.json, "store_error", ErrorClass::Internal, e),
    };
    let callees = match query(&store, "call_edge", None, None, Some(&resolved.id), None) {
        Ok(rows) => rows,
        Err(e) => return cli_error(opts.json, "store_error", ErrorClass::Internal, e),
    };
    let possible_callers = match candidate_rows(&store, &resolved, true) {
        Ok(rows) => rows,
        Err(e) => return cli_error(opts.json, "store_error", ErrorClass::Internal, e),
    };
    let possible_callees = match candidate_rows(&store, &resolved, false) {
        Ok(rows) => rows,
        Err(e) => return cli_error(opts.json, "store_error", ErrorClass::Internal, e),
    };
    let findings = match finding_rows(&store, &resolved) {
        Ok(rows) => rows,
        Err(e) => return cli_error(opts.json, "store_error", ErrorClass::Internal, e),
    };
    let classifications =
        match entity_rows(&store, "concept_classification", "entity_id", &resolved.id) {
            Ok(rows) => rows,
            Err(e) => return cli_error(opts.json, "store_error", ErrorClass::Internal, e),
        };
    let overrides = match entity_rows(&store, "concept_override", "entity_id", &resolved.id) {
        Ok(rows) => rows,
        Err(e) => return cli_error(opts.json, "store_error", ErrorClass::Internal, e),
    };

    // Budgeted findings section (rows are already {type, fact} pairs).
    let findings_total = findings.len();
    let (findings_kept, findings_trunc) = if limit == 0 || findings.len() <= limit {
        (findings, false)
    } else {
        (findings.into_iter().take(limit).collect(), true)
    };

    // Variants observed across every emitted row (untagged rows count
    // as agnostic `{}`, matching `--variant-diff`).
    let mut variants = std::collections::BTreeSet::new();
    for row in symbols
        .iter()
        .chain(anchors.iter())
        .chain(callers.iter())
        .chain(callees.iter())
        .chain(possible_callers.iter())
        .chain(possible_callees.iter())
        .chain(classifications.iter())
        .chain(overrides.iter())
    {
        variants.insert(row.variant.clone().unwrap_or_else(|| "{}".to_string()));
    }
    for f in &findings_kept {
        if let Some(v) = f["fact"]["variant"].as_str() {
            variants.insert(if v.is_empty() {
                "{}".to_string()
            } else {
                v.to_string()
            });
        }
    }

    let doc = serde_json::json!({
        "schema": "strata-bundle/1",
        "strata_version": env!("CARGO_PKG_VERSION"),
        "db": db_path,
        "entity": {
            "id": resolved.id,
            "kind": resolved.kind,
            "name": resolved.name,
            "file": resolved.file,
        },
        "facts": {
            "symbols": section(symbols, limit),
            "anchors": section(anchors, limit),
            "callers": section(callers, limit),
            "callees": section(callees, limit),
            "possible_callers": section(possible_callers, limit),
            "possible_callees": section(possible_callees, limit),
            "findings": {
                "facts": findings_kept,
                "total": findings_total,
                "truncated": findings_trunc,
            },
            "classifications": section(classifications, limit),
            "overrides": section(overrides, limit),
        },
        "variants": variants.into_iter().collect::<Vec<_>>(),
    });

    let text = match serde_json::to_string_pretty(&doc) {
        Ok(t) => t,
        Err(e) => {
            return cli_error(
                opts.json,
                "bundle_error",
                ErrorClass::Internal,
                format!("error serializing bundle: {e}"),
            );
        }
    };
    if let Some(path) = &opts.out {
        if let Err(e) = std::fs::write(path, format!("{text}\n")) {
            return cli_error(
                opts.json,
                "bundle_error",
                ErrorClass::Internal,
                format!("error writing bundle {path}: {e}"),
            );
        }
    } else {
        let _ = writeln!(out, "{text}");
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::fact_store::Provenance;

    fn temp_store(tag: &str) -> (std::path::PathBuf, FactStore) {
        let dir = std::env::temp_dir().join(format!("strata-bundle-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        (dir, store)
    }

    #[test]
    fn bundle_assembles_entity_evidence() {
        let (dir, store) = temp_store("run");
        let f = "function:src/lib.py::f";
        let g = "function:src/lib.py::g";
        store
            .insert(&strata_core::fact_store::Fact::Symbol {
                id: f.into(),
                name: "f".into(),
                kind: "function".into(),
                file_path: "src/lib.py".into(),
                provenance: Provenance::default(),
            })
            .unwrap();
        store
            .insert(&strata_core::fact_store::Fact::Symbol {
                id: g.into(),
                name: "g".into(),
                kind: "function".into(),
                file_path: "src/lib.py".into(),
                provenance: Provenance::default(),
            })
            .unwrap();
        store
            .insert(&strata_core::fact_store::Fact::CallEdge {
                caller: g.into(),
                callee_text: "f".into(),
                callee: Some(f.into()),
                row: 4,
                col: 8,
                provenance: Provenance::default(),
            })
            .unwrap();
        store
            .insert(&strata_core::fact_store::Fact::DeadStore {
                analysis: "dead-stores".into(),
                function: "f".into(),
                variable: "x".into(),
                row: 2,
                col: 4,
                provenance: Provenance::default(),
            })
            .unwrap();
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(&db_s, "f", &BundleOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let doc: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(doc["schema"], "strata-bundle/1");
        assert_eq!(doc["entity"]["id"], f);
        assert_eq!(doc["facts"]["symbols"]["total"], 1);
        assert_eq!(doc["facts"]["callers"]["total"], 1);
        assert_eq!(doc["facts"]["callees"]["total"], 0);
        assert_eq!(doc["facts"]["findings"]["total"], 1);
        assert_eq!(doc["facts"]["findings"]["facts"][0]["type"], "dead_store");
        assert_eq!(doc["variants"], serde_json::json!(["{}"]));

        // --limit budgets each section and flags truncation.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            "f",
            &BundleOptions {
                limit: 0,
                out: Some(dir.join("bundle.json").to_string_lossy().to_string()),
                json: false,
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        assert!(out.is_empty());
        let written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("bundle.json")).unwrap())
                .unwrap();
        assert_eq!(written["schema"], "strata-bundle/1");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bundle_limit_truncates_sections() {
        let (dir, store) = temp_store("limit");
        let f = "function:src/lib.py::f";
        for i in 0..5 {
            store
                .insert(&strata_core::fact_store::Fact::DeadStore {
                    analysis: "dead-stores".into(),
                    function: "f".into(),
                    variable: format!("v{i}"),
                    row: i,
                    col: 0,
                    provenance: Provenance::default(),
                })
                .unwrap();
        }
        store
            .insert(&strata_core::fact_store::Fact::Symbol {
                id: f.into(),
                name: "f".into(),
                kind: "function".into(),
                file_path: "src/lib.py".into(),
                provenance: Provenance::default(),
            })
            .unwrap();
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(
            &db_s,
            "f",
            &BundleOptions {
                limit: 2,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let doc: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(doc["facts"]["findings"]["total"], 5);
        assert_eq!(
            doc["facts"]["findings"]["facts"].as_array().unwrap().len(),
            2
        );
        assert_eq!(doc["facts"]["findings"]["truncated"], true);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
