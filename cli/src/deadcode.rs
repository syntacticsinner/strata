//! `strata dead-code`: project-level dead-code detection over stored
//! call facts (capability X2 first slice —
//! `docs/planning/capability-extensions.md`, entry-point model per
//! `docs/decisions/dead-code-entry-points.md`).
//!
//! Reports function entities with no resolved call path from the
//! entry-point roots (`main`, test-attributed entities) as
//! `possibly unreachable` warnings. Dry-run listing by default;
//! `--store` persists them as `strata-dead-code` diagnostic facts
//! with replace-on-rerun (the `strata oracles` precedent), so they
//! flow through `strata diagnostics`/`--sarif`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use strata_core::deadcode::{
    dead_code_provenance, dead_functions, DeadCodeFinding, DEAD_CODE_PRODUCER,
};
use strata_core::error::ErrorClass;
use strata_core::fact_store::{Fact, FactStore};
use strata_core::result::ResultEnvelope;
use strata_core::suppress::{partition_suppressed, MatchFields};

use crate::cli_error;
use crate::page::Page;

/// Parsed `strata dead-code` options.
#[derive(Debug, Default)]
pub struct DeadCodeOptions {
    /// Persist findings as `diagnostic` facts (replace prior
    /// `strata-dead-code` output for this store).
    pub store: bool,
    /// Maximum findings returned by the list output (`--limit`);
    /// offset-paginated like `strata findings`. `--store` always
    /// persists the full finding set.
    pub limit: Option<usize>,
    /// Offset into the sorted finding list (`--cursor`, default 0).
    pub cursor: Option<usize>,
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
}

/// Store dead-code diagnostics as `diagnostic` facts, replacing prior
/// dead-code output for this store (producer + source scoped). Each
/// stored fact's `derived_from` carries the entity's `symbol` anchor.
fn store_diagnostics(
    store: &FactStore,
    source: &str,
    findings: &[DeadCodeFinding],
) -> Result<usize, String> {
    store
        .delete_for_source(DEAD_CODE_PRODUCER, source)
        .map_err(|e| e.to_string())?;
    let mut stored = 0usize;
    for f in findings {
        let mut provenance = dead_code_provenance(source);
        provenance.derived_from = f.derived_from.clone();
        store
            .insert(&Fact::Diagnostic {
                diagnostic: f.diagnostic.clone(),
                provenance,
            })
            .map_err(|e| e.to_string())?;
        stored += 1;
    }
    Ok(stored)
}

fn format_finding(f: &DeadCodeFinding) -> String {
    format!(
        "{}:{}: {}",
        f.diagnostic.file, f.diagnostic.row, f.diagnostic.message
    )
}

/// `entity` match text for `[[suppress]]` rules: the finding's
/// `fact:symbol:` premise ids when present (entity substring rules
/// target ids like `function:src/lib.rs::dead_a`), else the message.
fn dead_code_entity_text(f: &DeadCodeFinding) -> String {
    if f.derived_from.is_empty() {
        return f.diagnostic.message.clone();
    }
    f.derived_from
        .iter()
        .map(|d| d.strip_prefix("fact:symbol:").unwrap_or(d.as_str()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Run `strata dead-code <facts.db>`.
pub fn run(db_path: &str, opts: &DeadCodeOptions, out: &mut dyn Write) -> ExitCode {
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
    let findings = match dead_functions(&store) {
        Ok(f) => f,
        Err(e) => {
            return cli_error(
                opts.json,
                "analysis_failed",
                ErrorClass::AnalysisFailed,
                format!("error analyzing fact store {db_path}: {e}"),
            );
        }
    };

    let mut stored = 0usize;
    if opts.store {
        let source = std::fs::canonicalize(db_path)
            .map(|p: PathBuf| p.display().to_string())
            .unwrap_or_else(|_| db_path.to_string());
        match store_diagnostics(&store, &source, &findings) {
            Ok(n) => stored = n,
            Err(e) => {
                return cli_error(
                    opts.json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error storing dead-code diagnostics: {e}"),
                );
            }
        }
    }

    // X28: `[[suppress]]` rules partition matching findings out of
    // the listing — dead-code diagnostics carry
    // `rule_id = "deadcode.unreachable-function"`, so
    // `finding = "diagnostic"` + `rule_id`/`entity`/`path` rules
    // apply. `--store` above persists the raw set (same posture as
    // `strata findings --record`): stored diagnostics stay
    // suppression-agnostic and `strata diagnostics` applies its own
    // partition at view time. `entity` substrings match the finding's
    // `fact:symbol:` premise ids (falling back to the message, which
    // embeds the entity id) — never the raw message, whose boilerplate
    // ("possibly unreachable function …") would match every rule.
    let (rules, root) = crate::findings::suppressions_for(db_path);
    let mut suppressed_count = 0usize;
    let findings = if rules.is_empty() {
        findings
    } else {
        let today = strata_core::suppress::today();
        let (active, suppressed) =
            partition_suppressed(&findings, &rules, today, |f| MatchFields {
                rule: "diagnostic".to_string(),
                diag_kind: Some(crate::diagnostics::kind_name(&f.diagnostic)),
                rule_id: f.diagnostic.rule_id.clone(),
                entity_text: dead_code_entity_text(f),
                path: Some(crate::findings::match_path(&f.diagnostic.file, &root)),
            });
        suppressed_count = suppressed.len();
        active.into_iter().cloned().collect()
    };

    // Offset pagination over the entity-sorted finding list
    // (`--limit`/`--cursor`); `--store` above already persisted the
    // full set.
    let (page, shown) = Page::slice(&findings, opts.limit, opts.cursor);
    let paginated = Page::requested(opts.limit, opts.cursor);
    let request = serde_json::json!({
        "db": db_path,
        "store": opts.store,
        "limit": opts.limit,
        "cursor": opts.cursor,
    });
    let results = serde_json::json!({
        "unreachable": findings.len(),
        "suppressed": suppressed_count,
        "returned": page.returned,
        "stored": stored,
        "findings": shown,
    });
    if opts.json {
        let mut env = ResultEnvelope::new("dead-code", request, results);
        if paginated {
            env = env.page(page.info(opts.limit));
        }
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(
            out,
            "{} possibly-unreachable function(s) in {db_path}{}{}:",
            findings.len(),
            page.range_suffix(paginated),
            if suppressed_count > 0 {
                format!(" ({suppressed_count} suppressed)")
            } else {
                String::new()
            }
        );
        for f in shown {
            let _ = writeln!(out, "  {}", format_finding(f));
        }
        if let Some(line) = page.more_line("finding(s)") {
            let _ = writeln!(out, "{line}");
        }
        if stored > 0 {
            let _ = writeln!(out, "{stored} diagnostic fact(s) stored");
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use strata_core::fact_store::{Certainty, Provenance};

    fn temp_store(tag: &str) -> (std::path::PathBuf, FactStore) {
        let dir =
            std::env::temp_dir().join(format!("strata-deadcode-cli-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        (dir, store)
    }

    fn symbol(id: &str) -> Fact {
        Fact::Symbol {
            id: id.into(),
            name: id.rsplit("::").next().unwrap_or(id).into(),
            kind: "function".into(),
            file_path: "src/lib.rs".into(),
            provenance: Provenance::default(),
        }
    }

    fn edge(caller: &str, callee: &str) -> Fact {
        Fact::CallEdge {
            caller: caller.into(),
            callee_text: callee.rsplit("::").next().unwrap_or(callee).into(),
            callee: Some(callee.into()),
            row: 0,
            col: 0,
            provenance: Provenance::default(),
        }
    }

    #[test]
    fn dead_code_lists_and_stores_findings() {
        let (dir, store) = temp_store("run");
        store.insert(&symbol("function:src/main.rs::main")).unwrap();
        store.insert(&symbol("function:src/lib.rs::live")).unwrap();
        store
            .insert(&symbol("function:src/lib.rs::orphan"))
            .unwrap();
        store
            .insert(&edge(
                "function:src/main.rs::main",
                "function:src/lib.rs::live",
            ))
            .unwrap();
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(
            &db_s,
            &DeadCodeOptions {
                store: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("1 possibly-unreachable"), "{text}");
        assert!(text.contains("::orphan"), "{text}");
        assert!(!text.contains("::live"), "{text}");
        assert!(text.contains("1 diagnostic fact(s) stored"), "{text}");

        // Stored diagnostics carry producer + derived_from anchor.
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        let diags = store.query_by_type("diagnostic").unwrap();
        assert_eq!(diags.len(), 1);
        match &diags[0] {
            Fact::Diagnostic {
                diagnostic,
                provenance,
            } => {
                assert_eq!(diagnostic.producer, DEAD_CODE_PRODUCER);
                assert_eq!(provenance.certainty, Certainty::Likely);
                assert_eq!(
                    provenance.derived_from,
                    vec!["fact:symbol:function:src/lib.rs::orphan".to_string()]
                );
            }
            other => panic!("expected diagnostic, got {other:?}"),
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn list_paginates_with_limit_and_cursor() {
        let (dir, store) = temp_store("page");
        store.insert(&symbol("function:src/main.rs::main")).unwrap();
        for name in ["a", "b", "c"] {
            store
                .insert(&symbol(&format!("function:src/lib.rs::{name}")))
                .unwrap();
        }
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        // Page 1: limit 2 of 3 entity-sorted findings.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &DeadCodeOptions {
                limit: Some(2),
                json: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let doc: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(doc["results"]["unreachable"], 3);
        assert_eq!(doc["results"]["returned"], 2);
        assert_eq!(doc["page"]["truncated"], true);
        assert_eq!(doc["page"]["cursor"], "2");
        let names: Vec<&str> = doc["results"]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["diagnostic"]["message"].as_str().unwrap())
            .collect();
        assert!(names[0].contains("::a`"), "{names:?}");
        assert!(names[1].contains("::b`"), "{names:?}");

        // Page 2: cursor 2 returns the remainder.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &DeadCodeOptions {
                limit: Some(2),
                cursor: Some(2),
                json: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let doc: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(doc["results"]["returned"], 1);
        assert_eq!(doc["page"]["truncated"], false);
        assert!(doc["page"]["cursor"].is_null());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dead_code_suppresses_matching_findings() {
        let (dir, store) = temp_store("sup");
        store.insert(&symbol("function:src/main.rs::main")).unwrap();
        store
            .insert(&symbol("function:src/lib.rs::dead_a"))
            .unwrap();
        store
            .insert(&symbol("function:src/lib.rs::dead_b"))
            .unwrap();
        drop(store);
        // `finding = "diagnostic"` + `rule_id` + `entity` substring:
        // dead-code diagnostics carry `deadcode.unreachable-function`.
        fs::write(
            dir.join("strata.toml"),
            "[[suppress]]\nfinding = \"diagnostic\"\nrule_id = \"deadcode.unreachable-function\"\nentity = \"dead_a\"\n",
        )
        .unwrap();
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(
            &db_s,
            &DeadCodeOptions {
                json: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let doc: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(doc["results"]["unreachable"], 1);
        assert_eq!(doc["results"]["suppressed"], 1);
        let names: Vec<&str> = doc["results"]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["diagnostic"]["message"].as_str().unwrap())
            .collect();
        assert!(names[0].contains("::dead_b`"), "{names:?}");

        let mut out = Vec::new();
        let code = run(&db_s, &DeadCodeOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("(1 suppressed)"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_store_reports_zero() {
        let (dir, _store) = temp_store("empty");
        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(&db_s, &DeadCodeOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("0 possibly-unreachable"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }
}
