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

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use strata_core::error::ErrorClass;
use strata_core::fact_store::FactStore;
use strata_core::findings::{finding_key, FindingBaseline, FindingKey, FINDING_FACT_TYPES};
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
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
}

/// Collect the sorted finding keys of every finding-type fact in the
/// store, honoring the type/function filters.
fn collect(store: &FactStore, opts: &FindingsOptions) -> Result<Vec<FindingKey>, String> {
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
    let mut keys = Vec::new();
    for t in types {
        for fact in store.query_by_type(t).map_err(|e| e.to_string())? {
            if let Some(k) = finding_key(&fact, t) {
                if opts.function.as_deref().is_none_or(|f| k.function == f) {
                    keys.push(k);
                }
            }
        }
    }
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
    let keys = match collect(&store, opts) {
        Ok(k) => k,
        Err(e) => return cli_error(opts.json, "usage", ErrorClass::Usage, e),
    };
    let request = serde_json::json!({
        "db": db_path,
        "types": opts.types,
        "function": opts.function,
        "record": opts.record,
        "baseline": opts.baseline,
    });

    if let Some(path) = &opts.record {
        let baseline = FindingBaseline::record(keys);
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
        let diff = baseline.diff(&keys);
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
        for k in &keys {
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
}
