//! `strata findings`: finding-level view and baselines over a fact
//! store (capability catalog X3 first slice —
//! `docs/planning/capability-extensions.md`).
//!
//! Findings are the actionable fact families (`dead_store`,
//! `unused_variable`, `unreachable_block`, `dead_branch`,
//! `tainted_use`, `null_use`, `uninitialized_use`) — see
//! `core::findings` for the identity model. The command has three
//! modes:
//!
//! - list (default): print every finding in the store.
//! - `--record <path>`: write the current findings as a
//!   `strata-findings-baseline/1` JSON file.
//! - `--baseline <path>`: diff current findings against a recorded
//!   baseline; exits `FAILURE` when new findings appear (CI gate).
//! - `--compare <facts.db>`: diff current findings against the findings
//!   of a second live fact store (X3 remainder); same exit semantics.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use strata_core::error::ErrorClass;
use strata_core::fact_store::FactStore;
use strata_core::findings::{
    diff_findings, finding_key, FindingBaseline, FindingKey, FINDING_FACT_TYPES,
};
use strata_core::result::ResultEnvelope;

use crate::cli_error;

/// Parsed `strata findings` options, produced by the binary's argument
/// parser and consumed by [`run`].
#[derive(Debug, Default)]
pub struct FindingsOptions {
    /// Restrict to these fact types (empty = all finding types).
    pub types: Vec<String>,
    /// Restrict to findings in this function.
    pub function: Option<String>,
    /// Baseline path to write (`--record`).
    pub record: Option<String>,
    /// Baseline path to compare against (`--baseline`).
    pub baseline: Option<String>,
    /// Second fact store to diff findings against (`--compare`, X3).
    pub compare: Option<String>,
    /// Emit a SARIF 2.1.0 log over finding + diagnostic facts
    /// (`--sarif`, capability X4) instead of the text/JSON listing.
    pub sarif: bool,
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
}

/// Collect `(fact_type, Fact)` pairs for every finding-type fact in
/// the store, honoring the type/function filters.
fn fact_pairs(
    store: &FactStore,
    opts: &FindingsOptions,
) -> Result<Vec<(String, strata_core::fact_store::Fact)>, String> {
    let types: Vec<&str> = if opts.types.is_empty() {
        FINDING_FACT_TYPES.to_vec()
    } else {
        opts.types
            .iter()
            .map(|t| {
                if FINDING_FACT_TYPES.contains(&t.as_str()) {
                    Ok(t.as_str())
                } else {
                    Err(format!(
                        "error: {t} is not a finding fact type (expected one of: {})",
                        FINDING_FACT_TYPES.join(", ")
                    ))
                }
            })
            .collect::<Result<_, _>>()?
    };
    let mut pairs = Vec::new();
    for t in types {
        for fact in store.query_by_type(t).map_err(|e| e.to_string())? {
            if let Some(k) = finding_key(&fact, t) {
                if opts.function.as_deref().is_none_or(|f| k.function == f) {
                    pairs.push((t.to_string(), fact));
                }
            }
        }
    }
    Ok(pairs)
}

/// Collect the sorted finding keys of every finding-type fact in the
/// store, honoring the type/function filters.
fn collect(store: &FactStore, opts: &FindingsOptions) -> Result<Vec<FindingKey>, String> {
    let mut keys: Vec<FindingKey> = fact_pairs(store, opts)?
        .iter()
        .filter_map(|(t, f)| finding_key(f, t))
        .collect();
    keys.sort();
    Ok(keys)
}

fn key_line(k: &FindingKey) -> String {
    let mut s = format!("{} {} {}", k.fact_type, k.function, k.subject);
    if !k.qualifier.is_empty() {
        s.push_str(&format!(" ({})", k.qualifier));
    }
    s
}

/// Run `strata findings` against the fact store at `db_path`.
pub fn run(db_path: &str, opts: &FindingsOptions, out: &mut dyn Write) -> ExitCode {
    if opts.record.is_some() && opts.baseline.is_some() {
        return cli_error(
            opts.json,
            "usage",
            ErrorClass::Usage,
            "error: --record and --baseline are mutually exclusive",
        );
    }
    if opts.sarif && (opts.record.is_some() || opts.baseline.is_some() || opts.compare.is_some()) {
        return cli_error(
            opts.json,
            "usage",
            ErrorClass::Usage,
            "error: --sarif cannot be combined with --record, --baseline, or --compare",
        );
    }
    if opts.compare.is_some() && (opts.record.is_some() || opts.baseline.is_some()) {
        return cli_error(
            opts.json,
            "usage",
            ErrorClass::Usage,
            "error: --compare cannot be combined with --record or --baseline",
        );
    }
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
    if opts.sarif {
        // SARIF export covers finding facts plus stored diagnostics
        // (parse errors etc.) — the full "results" surface SARIF
        // consumers like code-scanning UIs expect (X4 first slice).
        let mut pairs = match fact_pairs(&store, opts) {
            Ok(p) => p,
            Err(e) => return cli_error(opts.json, "usage", ErrorClass::Usage, e),
        };
        match store.query_by_type("diagnostic") {
            Ok(facts) => {
                for fact in facts {
                    pairs.push(("diagnostic".to_string(), fact));
                }
            }
            Err(e) => {
                return cli_error(
                    opts.json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error querying diagnostics: {e}"),
                );
            }
        }
        let doc = strata_core::sarif::sarif_log(
            pairs.iter().map(|(t, f)| (t.as_str(), f)),
            env!("CARGO_PKG_VERSION"),
        );
        match serde_json::to_string_pretty(&doc) {
            Ok(text) => {
                let _ = writeln!(out, "{text}");
                ExitCode::SUCCESS
            }
            Err(e) => cli_error(
                opts.json,
                "sarif_error",
                ErrorClass::Internal,
                format!("error serializing SARIF log: {e}"),
            ),
        }
    } else {
        let keys = match collect(&store, opts) {
            Ok(k) => k,
            Err(e) => return cli_error(opts.json, "usage", ErrorClass::Usage, e),
        };
        if let Some(other_path) = &opts.compare {
            return run_compare(other_path, opts, &keys, out);
        }
        run_text_modes(db_path, opts, &keys, out)
    }
}

/// `--compare <db>` mode: diff this store's findings against a second
/// live store's findings (same type/function filters applied to both).
/// `new` = present here but not there; `resolved` = the reverse.
/// Exits `FAILURE` when new findings appear, matching `--baseline`.
fn run_compare(
    other_path: &str,
    opts: &FindingsOptions,
    keys: &[FindingKey],
    out: &mut dyn Write,
) -> ExitCode {
    let other = match FactStore::open(Path::new(other_path)) {
        Ok(s) => s,
        Err(e) => {
            return cli_error(
                opts.json,
                "store_error",
                ErrorClass::Internal,
                format!("error opening fact store {other_path}: {e}"),
            );
        }
    };
    let other_keys = match collect(&other, opts) {
        Ok(k) => k,
        Err(e) => return cli_error(opts.json, "usage", ErrorClass::Usage, e),
    };
    let diff = diff_findings(keys, &other_keys);
    let request = serde_json::json!({
        "compare": other_path,
        "types": opts.types,
        "function": opts.function,
    });
    if opts.json {
        let env = ResultEnvelope::new(
            "findings",
            request,
            serde_json::json!({
                "compare": other_path,
                "new": diff.new,
                "resolved": diff.resolved,
                "unchanged": diff.unchanged,
            }),
        );
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(
            out,
            "{} new, {} resolved, {} unchanged (vs {other_path})",
            diff.new.len(),
            diff.resolved.len(),
            diff.unchanged
        );
        if !diff.new.is_empty() {
            let _ = writeln!(out, "new findings:");
            for k in &diff.new {
                let _ = writeln!(out, "  {}", key_line(k));
            }
        }
        if !diff.resolved.is_empty() {
            let _ = writeln!(out, "resolved findings:");
            for k in &diff.resolved {
                let _ = writeln!(out, "  {}", key_line(k));
            }
        }
    }
    if diff.new.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn run_text_modes(
    db_path: &str,
    opts: &FindingsOptions,
    keys: &[FindingKey],
    out: &mut dyn Write,
) -> ExitCode {
    let request = serde_json::json!({
        "db": db_path,
        "types": opts.types,
        "function": opts.function,
        "record": opts.record,
        "baseline": opts.baseline,
    });

    if let Some(path) = &opts.record {
        let baseline = FindingBaseline::record(keys.to_vec());
        let text = match baseline.to_json() {
            Ok(t) => t,
            Err(e) => {
                return cli_error(
                    opts.json,
                    "baseline_error",
                    ErrorClass::Internal,
                    format!("error serializing baseline: {e}"),
                );
            }
        };
        if let Err(e) = fs::write(path, format!("{text}\n")) {
            return cli_error(
                opts.json,
                "baseline_error",
                ErrorClass::Internal,
                format!("error writing baseline {path}: {e}"),
            );
        }
        if opts.json {
            let env = ResultEnvelope::new(
                "findings",
                request,
                serde_json::json!({"recorded": path, "count": baseline.findings.len()}),
            );
            let _ = writeln!(out, "{}", env.to_json_string_pretty());
        } else {
            let _ = writeln!(
                out,
                "recorded {} finding(s) to {path}",
                baseline.findings.len()
            );
        }
        return ExitCode::SUCCESS;
    }

    if let Some(path) = &opts.baseline {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                return cli_error(
                    opts.json,
                    "baseline_error",
                    ErrorClass::Internal,
                    format!("error reading baseline {path}: {e}"),
                );
            }
        };
        let baseline = match FindingBaseline::parse(&text) {
            Ok(b) => b,
            Err(e) => {
                return cli_error(
                    opts.json,
                    "baseline_error",
                    ErrorClass::Internal,
                    format!("error in baseline {path}: {e}"),
                );
            }
        };
        let diff = baseline.diff(keys);
        if opts.json {
            let env = ResultEnvelope::new(
                "findings",
                request,
                serde_json::json!({
                    "baseline": path,
                    "new": diff.new,
                    "resolved": diff.resolved,
                    "unchanged": diff.unchanged,
                }),
            );
            let _ = writeln!(out, "{}", env.to_json_string_pretty());
        } else {
            let _ = writeln!(
                out,
                "{} new, {} resolved, {} unchanged (baseline: {path})",
                diff.new.len(),
                diff.resolved.len(),
                diff.unchanged
            );
            if !diff.new.is_empty() {
                let _ = writeln!(out, "new findings:");
                for k in &diff.new {
                    let _ = writeln!(out, "  {}", key_line(k));
                }
            }
            if !diff.resolved.is_empty() {
                let _ = writeln!(out, "resolved findings:");
                for k in &diff.resolved {
                    let _ = writeln!(out, "  {}", key_line(k));
                }
            }
        }
        // CI gate: any finding not covered by the baseline fails.
        return if diff.new.is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    if opts.json {
        let env = ResultEnvelope::new(
            "findings",
            request,
            serde_json::json!({"db": db_path, "count": keys.len(), "findings": keys}),
        );
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(out, "{} finding(s) in {db_path}:", keys.len());
        for k in keys {
            let _ = writeln!(out, "  {}", key_line(k));
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::fact_store::{Fact, Provenance};

    fn dead_store(function: &str, variable: &str) -> Fact {
        Fact::DeadStore {
            analysis: "dead-stores".into(),
            function: function.into(),
            variable: variable.into(),
            row: 1,
            col: 1,
            provenance: Provenance::default(),
        }
    }

    fn temp_store(tag: &str) -> (std::path::PathBuf, FactStore) {
        let dir =
            std::env::temp_dir().join(format!("strata-findings-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        (dir, store)
    }

    #[test]
    fn lists_and_filters_findings() {
        let (_dir, store) = temp_store("list");
        store.insert(&dead_store("f", "x")).unwrap();
        store.insert(&dead_store("g", "y")).unwrap();
        store
            .insert(&Fact::File {
                path: "a.rs".into(),
                language: "rust".into(),
                provenance: Provenance::default(),
            })
            .unwrap();

        let keys = collect(&store, &FindingsOptions::default()).unwrap();
        assert_eq!(keys.len(), 2);
        assert!(keys.iter().all(|k| k.fact_type == "dead_store"));

        let keys = collect(
            &store,
            &FindingsOptions {
                types: vec!["dead_store".into()],
                function: Some("f".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].function, "f");

        let opts = FindingsOptions {
            types: vec!["file".into()],
            ..Default::default()
        };
        assert!(collect(&store, &opts).is_err());

        let _ = fs::remove_dir_all(&_dir);
    }

    #[test]
    fn record_then_baseline_gate() {
        let dir = std::env::temp_dir().join(format!("strata-findings-cli-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let db = dir.join("facts.db");
        let store = FactStore::open(&db).unwrap();
        store.insert(&dead_store("f", "x")).unwrap();
        drop(store);

        let db_s = db.to_string_lossy().to_string();
        let baseline = dir.join("baseline.json").to_string_lossy().to_string();

        // Record, then compare: no new findings -> SUCCESS.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &FindingsOptions {
                record: Some(baseline.clone()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let code = run(
            &db_s,
            &FindingsOptions {
                baseline: Some(baseline.clone()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);

        // A new finding -> FAILURE.
        let store = FactStore::open(&db).unwrap();
        store.insert(&dead_store("f", "y")).unwrap();
        drop(store);
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &FindingsOptions {
                baseline: Some(baseline),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::FAILURE);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("1 new"), "{text}");
        assert!(text.contains("dead_store f y"), "{text}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn compare_mode_diffs_two_live_stores() {
        let dir = std::env::temp_dir().join(format!("strata-findings-cmp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let db_a = dir.join("a.db");
        let db_b = dir.join("b.db");
        let store_a = FactStore::open(&db_a).unwrap();
        store_a.insert(&dead_store("f", "x")).unwrap();
        drop(store_a);
        let store_b = FactStore::open(&db_b).unwrap();
        store_b.insert(&dead_store("f", "y")).unwrap();
        drop(store_b);

        // a has {f:x}, b has {f:y}: from a's perspective f:x is
        // resolved and f:y is new -> FAILURE.
        let mut out = Vec::new();
        let code = run(
            &db_a.to_string_lossy(),
            &FindingsOptions {
                compare: Some(db_b.to_string_lossy().to_string()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::FAILURE);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("1 new"), "{text}");
        assert!(text.contains("dead_store f y"), "{text}");
        assert!(text.contains("dead_store f x"), "{text}"); // resolved list

        // Identical stores -> SUCCESS.
        let store_a = FactStore::open(&db_a).unwrap();
        store_a.insert(&dead_store("f", "y")).unwrap();
        drop(store_a);
        let store_b = FactStore::open(&db_b).unwrap();
        store_b.insert(&dead_store("f", "x")).unwrap();
        drop(store_b);
        let mut out = Vec::new();
        let code = run(
            &db_a.to_string_lossy(),
            &FindingsOptions {
                compare: Some(db_b.to_string_lossy().to_string()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);

        // --compare is mutually exclusive with --record/--baseline/--sarif.
        let mut out = Vec::new();
        let code = run(
            &db_a.to_string_lossy(),
            &FindingsOptions {
                compare: Some(db_b.to_string_lossy().to_string()),
                sarif: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::FAILURE);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sarif_mode_emits_log_document() {
        let (dir, store) = temp_store("sarif");
        store.insert(&dead_store("f", "x")).unwrap();
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &FindingsOptions {
                sarif: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let doc: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(doc["version"], "2.1.0");
        let results = doc["runs"][0]["results"].as_array().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["ruleId"], "dead_store");
        // --sarif is mutually exclusive with baseline modes.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &FindingsOptions {
                sarif: true,
                record: Some("x.json".into()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::FAILURE);
        let _ = fs::remove_dir_all(&dir);
    }
}
