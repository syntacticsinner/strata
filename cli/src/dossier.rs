//! `strata dossier`: one-command entity card — identity, callers,
//! callees, findings, concept classifications, and observed variants
//! for a single entity (capability catalog X43 first slice —
//! `docs/planning/capability-extensions.md`).
//!
//! The dossier composes existing store queries: `symbol` facts for
//! identity resolution, `call_edge`/`call_candidate` endpoint columns
//! for the call neighborhood, `facts_for_function` over the finding
//! families, and `concept_classification`/`concept_override` facts
//! for role evidence. History/temporal fields remain deferred to
//! LT6.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use strata_core::error::ErrorClass;
use strata_core::fact_store::{Fact, FactStore};
use strata_core::findings::FINDING_FACT_TYPES;
use strata_core::result::ResultEnvelope;

use crate::cli_error;

/// Parsed `strata dossier` options.
#[derive(Debug)]
pub struct DossierOptions {
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
    /// Cap per-section row counts (default 50; `--limit 0` = unbounded).
    pub limit: usize,
}

impl Default for DossierOptions {
    fn default() -> Self {
        Self {
            json: false,
            limit: 50,
        }
    }
}

/// A resolved entity: canonical id plus display metadata.
pub(crate) struct Resolved {
    /// Canonical entity id (`function:{file}::{name}`, `file:...`, ...).
    pub(crate) id: String,
    /// `symbol` fact kind (`function`, `class`, ...), when resolved
    /// through a symbol fact; `None` for `file:`/`module:` anchors.
    pub(crate) kind: Option<String>,
    /// Repo-relative file the entity lives in.
    pub(crate) file: String,
    /// Leaf display name.
    pub(crate) name: String,
}

/// Resolve `arg` to a canonical entity id. Accepts a canonical id,
/// a qualified name suffix (`Class::method`), or a unique leaf name.
/// Shared with `strata impact` (X32).
pub(crate) fn resolve(store: &FactStore, arg: &str) -> Result<Resolved, String> {
    let symbols = store
        .query_by_type("symbol")
        .map_err(|e| format!("error querying symbol facts: {e}"))?;

    // Exact canonical id first.
    for f in &symbols {
        if let Fact::Symbol {
            id,
            kind,
            file_path,
            name,
            ..
        } = f
        {
            if id == arg {
                return Ok(Resolved {
                    id: id.clone(),
                    kind: Some(kind.clone()),
                    file: file_path.clone(),
                    name: name.clone(),
                });
            }
        }
    }

    // Qualified-name suffix (`::{arg}`) or leaf-name equality.
    let suffix = format!("::{arg}");
    let matches: Vec<&Fact> = symbols
        .iter()
        .filter(|f| match f {
            Fact::Symbol { id, name, .. } => id.ends_with(&suffix) || name == arg,
            _ => false,
        })
        .collect();
    if matches.is_empty() {
        // File/module anchors live on `semantic_entity` facts, not
        // `symbol` facts — resolve canonical `file:`/`module:` ids
        // there (AUDIT-CLI-001).
        let anchors = store
            .query_by_type("semantic_entity")
            .map_err(|e| format!("error querying semantic_entity facts: {e}"))?;
        for f in &anchors {
            if let Fact::SemanticEntity { entity_id, .. } = f {
                if entity_id == arg {
                    let file = entity_id
                        .strip_prefix("file:")
                        .unwrap_or(entity_id)
                        .to_string();
                    return Ok(Resolved {
                        id: entity_id.clone(),
                        kind: None,
                        name: file.clone(),
                        file,
                    });
                }
            }
        }
        return Err(format!(
            "error: no symbol matches '{arg}' (pass a canonical entity id, qualified name, or unique leaf name)"
        ));
    }
    match matches.len() {
        1 => {
            let Fact::Symbol {
                id,
                kind,
                file_path,
                name,
                ..
            } = matches[0]
            else {
                unreachable!()
            };
            Ok(Resolved {
                id: id.clone(),
                kind: Some(kind.clone()),
                file: file_path.clone(),
                name: name.clone(),
            })
        }
        _ => {
            let mut listing = format!("error: '{arg}' is ambiguous; candidates:\n");
            for f in matches.iter().take(10) {
                if let Fact::Symbol { id, .. } = f {
                    listing.push_str(&format!("  {id}\n"));
                }
            }
            Err(listing)
        }
    }
}

/// Call-site rows from `call_edge` facts: `incoming` reports the
/// caller endpoint (entity is the callee), `outgoing` reports the
/// resolved callee id or the unresolved call text.
fn edge_endpoints(edges: Vec<Fact>, incoming: bool) -> Vec<(String, String, usize, usize)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for f in edges {
        if let Fact::CallEdge {
            caller,
            callee,
            callee_text,
            row,
            col,
            ..
        } = f
        {
            let endpoint = if incoming {
                caller
            } else {
                match callee {
                    Some(c) => c,
                    None => callee_text.clone(),
                }
            };
            if seen.insert((endpoint.clone(), row, col)) {
                out.push((endpoint, callee_text, row, col));
            }
        }
    }
    out.sort();
    out
}

/// Findings touching the entity: `facts_for_function` over every
/// finding family for both the qualified and leaf function names.
fn entity_findings(store: &FactStore, resolved: &Resolved) -> Result<Vec<(String, Fact)>, String> {
    if resolved.kind.as_deref() != Some("function") {
        return Ok(Vec::new());
    }
    // The CFG `function` column carries the graph name — the leaf
    // name for free functions, `Container::name` for methods.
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
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for fact_type in FINDING_FACT_TYPES {
        for name in &names {
            let facts = store
                .facts_for_function(fact_type, name)
                .map_err(|e| format!("error querying {fact_type} facts: {e}"))?;
            for fact in facts {
                if seen.insert((
                    (*fact_type).to_string(),
                    strata_core::explain::fact_ref(&fact, fact_type),
                )) {
                    out.push(((*fact_type).to_string(), fact));
                }
            }
        }
    }
    Ok(out)
}

/// Concept classifications/overrides recorded for the entity id.
fn entity_classifications(
    store: &FactStore,
    entity_id: &str,
) -> Result<Vec<(String, String, Option<String>)>, String> {
    let mut out = Vec::new();
    for fact_type in ["concept_classification", "concept_override"] {
        let facts = store
            .query_by_type(fact_type)
            .map_err(|e| format!("error querying {fact_type} facts: {e}"))?;
        for f in facts {
            match f {
                Fact::ConceptClassification {
                    concept,
                    verdict,
                    entity_id: id,
                    ..
                } if id == entity_id => {
                    out.push((concept, verdict, Some("inferred".to_string())));
                }
                Fact::ConceptOverride {
                    concept,
                    verdict,
                    entity_id: id,
                    ..
                } if id == entity_id => {
                    out.push((concept, verdict, Some("override".to_string())));
                }
                _ => {}
            }
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// Distinct canonical variant strings observed on facts belonging to
/// the entity (symbol, classifications, overrides, findings).
fn entity_variants(
    store: &FactStore,
    resolved: &Resolved,
    findings: &[(String, Fact)],
) -> Result<Vec<String>, String> {
    let mut variants = BTreeSet::new();
    // Symbol fact variants.
    for (fact, variant) in store
        .query_by_type_with_variants("symbol")
        .map_err(|e| format!("error querying symbol variants: {e}"))?
    {
        if let Fact::Symbol { id, .. } = &fact {
            if id == &resolved.id {
                variants.insert(variant.unwrap_or_else(|| "{}".to_string()));
            }
        }
    }
    // Classification/override variants for this entity.
    for fact_type in ["concept_classification", "concept_override"] {
        for (fact, variant) in store
            .query_by_type_with_variants(fact_type)
            .map_err(|e| format!("error querying {fact_type} variants: {e}"))?
        {
            let matches = match &fact {
                Fact::ConceptClassification { entity_id, .. }
                | Fact::ConceptOverride { entity_id, .. } => entity_id == &resolved.id,
                _ => false,
            };
            if matches {
                variants.insert(variant.unwrap_or_else(|| "{}".to_string()));
            }
        }
    }
    // Finding variants (the `function` column was already matched).
    for fact_type in FINDING_FACT_TYPES {
        for (fact, variant) in store
            .query_by_type_with_variants(fact_type)
            .map_err(|e| format!("error querying {fact_type} variants: {e}"))?
        {
            if findings.iter().any(|(_, f)| f == &fact) {
                variants.insert(variant.unwrap_or_else(|| "{}".to_string()));
            }
        }
    }
    Ok(variants.into_iter().collect())
}

/// Short one-line rendering of a finding fact for the dossier.
fn finding_line(fact_type: &str, fact: &Fact) -> String {
    match fact {
        Fact::DeadStore {
            function,
            variable,
            row,
            col,
            ..
        }
        | Fact::UnusedVariable {
            function,
            variable,
            row,
            col,
            ..
        } => format!(
            "{fact_type} {function} `{variable}` at {}:{}",
            row + 1,
            col + 1
        ),
        Fact::UnreachableBlock {
            function, block, ..
        } => {
            format!("{fact_type} {function} block {block}")
        }
        Fact::DeadBranch {
            function, from, to, ..
        } => format!("{fact_type} {function} edge {from}->{to}"),
        Fact::TaintedUse {
            function,
            variable,
            use_row,
            use_col,
            ..
        }
        | Fact::NullUse {
            function,
            variable,
            use_row,
            use_col,
            ..
        }
        | Fact::NoneUse {
            function,
            variable,
            use_row,
            use_col,
            ..
        }
        | Fact::ErrUse {
            function,
            variable,
            use_row,
            use_col,
            ..
        }
        | Fact::UninitializedUse {
            function,
            variable,
            use_row,
            use_col,
            ..
        } => format!(
            "{fact_type} {function} `{variable}` at {}:{}",
            use_row + 1,
            use_col + 1
        ),
        _ => format!("{fact_type} {fact:?}"),
    }
}

/// Run `strata dossier <facts.db> <entity>`.
pub fn run(
    db_path: &str,
    entity_arg: &str,
    opts: &DossierOptions,
    out: &mut dyn Write,
) -> ExitCode {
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
    let resolved = match resolve(&store, entity_arg) {
        Ok(r) => r,
        Err(e) => {
            return cli_error(opts.json, "not_found", ErrorClass::NotFound, e);
        }
    };
    let limit = if opts.limit == 0 {
        usize::MAX
    } else {
        opts.limit.max(1)
    };

    let incoming = match store.callers_of(&resolved.id) {
        Ok(f) => f,
        Err(e) => {
            return cli_error(
                opts.json,
                "store_error",
                ErrorClass::Internal,
                format!("error querying callers of {}: {e}", resolved.id),
            );
        }
    };
    let outgoing = match store.callees_of(&resolved.id) {
        Ok(f) => f,
        Err(e) => {
            return cli_error(
                opts.json,
                "store_error",
                ErrorClass::Internal,
                format!("error querying callees of {}: {e}", resolved.id),
            );
        }
    };
    let callers = edge_endpoints(incoming, true);
    let callees = edge_endpoints(outgoing, false);

    // Low-confidence call candidates touching the entity.
    let mut possible_callers = Vec::new();
    let mut possible_callees = Vec::new();
    if let Ok(candidates) = store.query_by_type("call_candidate") {
        for f in candidates {
            if let Fact::CallCandidate {
                caller,
                candidate,
                callee_text,
                row,
                col,
                ..
            } = f
            {
                let possible_caller = candidate == resolved.id;
                let possible_callee = caller == resolved.id;
                if possible_caller {
                    possible_callers.push((caller.clone(), callee_text.clone(), row, col));
                }
                if possible_callee {
                    possible_callees.push((candidate, callee_text, row, col));
                }
            }
        }
    }
    possible_callers.sort();
    possible_callers.dedup();
    possible_callees.sort();
    possible_callees.dedup();

    let findings = match entity_findings(&store, &resolved) {
        Ok(f) => f,
        Err(e) => {
            return cli_error(opts.json, "store_error", ErrorClass::Internal, e);
        }
    };
    let classifications = match entity_classifications(&store, &resolved.id) {
        Ok(c) => c,
        Err(e) => {
            return cli_error(opts.json, "store_error", ErrorClass::Internal, e);
        }
    };
    let variants = match entity_variants(&store, &resolved, &findings) {
        Ok(v) => v,
        Err(e) => {
            return cli_error(opts.json, "store_error", ErrorClass::Internal, e);
        }
    };

    let request = serde_json::json!({"db": db_path, "entity": entity_arg});
    if opts.json {
        let env = ResultEnvelope::new(
            "dossier",
            request,
            serde_json::json!({
                "entity": {
                    "id": resolved.id,
                    "kind": resolved.kind,
                    "name": resolved.name,
                    "file": resolved.file,
                },
                "callers": callers.iter().take(limit).collect::<Vec<_>>(),
                "callees": callees.iter().take(limit).collect::<Vec<_>>(),
                "possible_callers": possible_callers.iter().take(limit).collect::<Vec<_>>(),
                "possible_callees": possible_callees.iter().take(limit).collect::<Vec<_>>(),
                "findings": findings.iter().take(limit).map(|(t, f)| serde_json::json!({
                    "type": t,
                    "ref": strata_core::explain::fact_ref(f, t),
                })).collect::<Vec<_>>(),
                "classifications": classifications,
                "variants": variants,
            }),
        );
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(out, "entity: {}", resolved.id);
        let _ = writeln!(
            out,
            "  kind: {}  file: {}",
            resolved.kind.as_deref().unwrap_or("anchor"),
            resolved.file
        );
        let _ = writeln!(out, "callers ({}):", callers.len());
        for (endpoint, _text, row, col) in callers.iter().take(limit) {
            let _ = writeln!(out, "  {endpoint}  (call at {row}:{col})");
        }
        let _ = writeln!(out, "callees ({}):", callees.len());
        for (endpoint, text, row, col) in callees.iter().take(limit) {
            let _ = writeln!(out, "  {endpoint}  (`{text}` at {row}:{col})");
        }
        if !possible_callers.is_empty() || !possible_callees.is_empty() {
            let _ = writeln!(out, "possible call candidates:");
            for (caller, text, row, col) in possible_callers.iter().take(limit) {
                let _ = writeln!(out, "  {caller} might call `{text}` ({row}:{col})");
            }
            for (candidate, text, row, col) in possible_callees.iter().take(limit) {
                let _ = writeln!(out, "  might call {candidate} as `{text}` ({row}:{col})");
            }
        }
        let _ = writeln!(out, "findings ({}):", findings.len());
        for (t, f) in findings.iter().take(limit) {
            let _ = writeln!(out, "  {}", finding_line(t, f));
        }
        if !classifications.is_empty() {
            let _ = writeln!(out, "classifications:");
            for (concept, verdict, source) in &classifications {
                let _ = writeln!(
                    out,
                    "  {concept}: {verdict} ({})",
                    source.as_deref().unwrap_or("inferred")
                );
            }
        }
        let _ = writeln!(
            out,
            "variants: {}",
            if variants.is_empty() {
                "(none recorded)".to_string()
            } else {
                variants.join(", ")
            }
        );
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use strata_core::fact_store::Provenance;

    fn temp_store(tag: &str) -> (std::path::PathBuf, FactStore) {
        let dir = std::env::temp_dir().join(format!("strata-dossier-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        (dir, store)
    }

    fn symbol(id: &str, name: &str, kind: &str) -> Fact {
        Fact::Symbol {
            id: id.into(),
            name: name.into(),
            kind: kind.into(),
            file_path: "src/lib.py".into(),
            provenance: Provenance::default(),
        }
    }

    #[test]
    fn dossier_reports_callers_and_findings() {
        let (dir, store) = temp_store("run");
        let f = "function:src/lib.py::f";
        let g = "function:src/lib.py::g";
        store.insert(&symbol(f, "f", "function")).unwrap();
        store.insert(&symbol(g, "g", "function")).unwrap();
        store
            .insert(&Fact::CallEdge {
                caller: g.into(),
                callee_text: "f".into(),
                callee: Some(f.into()),
                row: 4,
                col: 8,
                provenance: Provenance::default(),
            })
            .unwrap();
        store
            .insert(&Fact::DeadStore {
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

        // Leaf-name resolution + callers + findings.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            "f",
            &DossierOptions {
                limit: 0,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("entity: function:src/lib.py::f"), "{text}");
        assert!(text.contains("callers (1):"), "{text}");
        assert!(text.contains("function:src/lib.py::g"), "{text}");
        assert!(text.contains("findings (1):"), "{text}");
        assert!(text.contains("dead_store f `x` at 3:5"), "{text}");

        // Unknown entity is a not-found error.
        let mut out = Vec::new();
        let code = run(&db_s, "nope", &DossierOptions::default(), &mut out);
        assert_ne!(code, ExitCode::SUCCESS);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dossier_resolves_file_anchor() {
        // AUDIT-CLI-001: `file:` anchors live on `semantic_entity`
        // facts, not `symbol` facts.
        let (dir, store) = temp_store("anchor");
        store
            .insert(&Fact::SemanticEntity {
                entity_id: "file:src/lib.py".into(),
                language: "python".into(),
                symbol_count: 1,
                import_count: 0,
                call_count: 0,
                provenance: Provenance::default(),
            })
            .unwrap();
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(
            &db_s,
            "file:src/lib.py",
            &DossierOptions {
                limit: 0,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("entity: file:src/lib.py"), "{text}");
        assert!(text.contains("kind: anchor"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ambiguous_leaf_name_lists_candidates() {
        let (dir, store) = temp_store("ambig");
        store
            .insert(&symbol("function:a.py::f", "f", "function"))
            .unwrap();
        store
            .insert(&symbol("function:b.py::f", "f", "function"))
            .unwrap();
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(&db_s, "f", &DossierOptions::default(), &mut out);
        assert_ne!(code, ExitCode::SUCCESS);
        // Errors go to stderr via `cli_error`; stdout stays clean.
        assert!(out.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
