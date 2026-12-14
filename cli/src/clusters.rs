//! `strata clusters`: root-cause clustering of stored findings by
//! shared cause identity (capability catalog X29 generalized —
//! `docs/planning/capability-extensions.md`).
//!
//! `core::findings::finding_clusters` unions findings sharing a cause:
//! `tainted_use` sinks sharing a source definition, variable findings
//! (`dead_store`, `unused_variable`, `null_use`,
//! `uninitialized_use`) reporting the same variable in one function,
//! and CFG-structure findings (`unreachable_block`, `dead_branch`)
//! sharing a function.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use strata_core::error::ErrorClass;
use strata_core::fact_store::FactStore;
use strata_core::findings::{finding_clusters, ClusterCause, FINDING_FACT_TYPES};
use strata_core::result::ResultEnvelope;

use crate::cli_error;
use crate::page::Page;

/// Parsed `strata clusters` options.
#[derive(Debug, Default)]
pub struct ClustersOptions {
    /// Maximum clusters returned (`--limit`); offset-paginated like
    /// `strata findings`.
    pub limit: Option<usize>,
    /// Offset into the sorted cluster list (`--cursor`, default 0).
    pub cursor: Option<usize>,
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
}

/// Human-readable one-line description of a cluster cause.
fn cause_label(c: &ClusterCause) -> String {
    match c {
        ClusterCause::TaintSource {
            function,
            def_id,
            variable,
            row,
            col,
        } => format!("{function}::def#{def_id} `{variable}` at {row}:{col}"),
        ClusterCause::Variable { function, variable } => {
            format!("{function} variable `{variable}`")
        }
        ClusterCause::Function { function } => format!("function `{function}`"),
    }
}

/// Run `strata clusters <facts.db>`.
pub fn run(db_path: &str, opts: &ClustersOptions, out: &mut dyn Write) -> ExitCode {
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
    let mut facts: Vec<(strata_core::fact_store::Fact, &'static str)> = Vec::new();
    for fact_type in FINDING_FACT_TYPES {
        match store.query_by_type(fact_type) {
            Ok(found) => {
                facts.extend(found.into_iter().map(|f| (f, *fact_type)));
            }
            Err(e) => {
                return cli_error(
                    opts.json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error querying {fact_type} facts: {e}"),
                );
            }
        }
    }
    let clusters = finding_clusters(facts.iter().map(|(f, t)| (f, *t)));
    // Offset pagination over the sorted cluster list.
    let (page, shown) = Page::slice(&clusters, opts.limit, opts.cursor);
    let paginated = Page::requested(opts.limit, opts.cursor);
    let request = serde_json::json!({
        "db": db_path,
        "limit": opts.limit,
        "cursor": opts.cursor,
    });
    if opts.json {
        let mut env = ResultEnvelope::new(
            "clusters",
            request,
            serde_json::json!({
                "count": clusters.len(),
                "returned": page.returned,
                "clusters": shown,
            }),
        );
        if paginated {
            env = env.page(page.info(opts.limit));
        }
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(
            out,
            "{} root-cause cluster(s) in {db_path}{}:",
            clusters.len(),
            page.range_suffix(paginated)
        );
        for c in shown {
            for cause in &c.causes {
                let _ = writeln!(out, "  cause: {}", cause_label(cause));
            }
            let _ = writeln!(out, "    {} finding(s)", c.members.len());
            for m in &c.members {
                let mut line = format!("      {} {} {}", m.fact_type, m.function, m.subject);
                if !m.qualifier.is_empty() {
                    line.push_str(&format!(" ({})", m.qualifier));
                }
                let _ = writeln!(out, "{line}");
            }
        }
        if let Some(line) = page.more_line("cluster(s)") {
            let _ = writeln!(out, "{line}");
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use strata_core::dataflow::TaintSource;
    use strata_core::fact_store::{Fact, Provenance};

    fn temp_store(tag: &str) -> (std::path::PathBuf, FactStore) {
        let dir =
            std::env::temp_dir().join(format!("strata-clusters-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        (dir, store)
    }

    fn tainted(function: &str, variable: &str, def_id: usize, row: usize) -> Fact {
        Fact::TaintedUse {
            analysis: "taint-analysis".into(),
            function: function.into(),
            variable: variable.into(),
            use_row: 9,
            use_col: 1,
            sources: vec![TaintSource {
                def_id,
                variable: "src".into(),
                pos: strata_core::dataflow::SourcePos { row, col: 0 },
            }],
            truncated: false,
            call_context: vec![],
            provenance: Provenance::default(),
        }
    }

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

    #[test]
    fn clusters_group_sinks_by_source() {
        let (dir, store) = temp_store("run");
        // Two sinks sharing source def#0 in f; one sink with its own
        // source in g.
        store.insert(&tainted("f", "a", 0, 2)).unwrap();
        store.insert(&tainted("f", "b", 0, 2)).unwrap();
        store.insert(&tainted("g", "c", 1, 5)).unwrap();
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(&db_s, &ClustersOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("2 root-cause cluster(s)"), "{text}");
        assert!(text.contains("f::def#0"), "{text}");
        assert!(text.contains("2 finding(s)"), "{text}");
        assert!(text.contains("g::def#1"), "{text}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clusters_merge_variable_findings_across_families() {
        let (dir, store) = temp_store("var");
        // A dead_store and a null_use on the same variable in `f`
        // cluster together (X29 generalized); an unrelated variable
        // stays its own cluster.
        store.insert(&dead_store("f", "x")).unwrap();
        store
            .insert(&Fact::NullUse {
                analysis: "null-analysis".into(),
                function: "f".into(),
                variable: "x".into(),
                use_row: 4,
                use_col: 2,
                call_context: vec![],
                provenance: Provenance::default(),
            })
            .unwrap();
        store.insert(&dead_store("f", "y")).unwrap();
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(&db_s, &ClustersOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("2 root-cause cluster(s)"), "{text}");
        assert!(text.contains("variable `x`"), "{text}");
        assert!(text.contains("variable `y`"), "{text}");
        // The x cluster holds both families.
        let x_cluster = text
            .split("cause: f variable `x`")
            .nth(1)
            .and_then(|rest| rest.split("cause:").next())
            .unwrap_or("");
        assert!(x_cluster.contains("dead_store"), "{x_cluster}");
        assert!(x_cluster.contains("null_use"), "{x_cluster}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn list_paginates_with_limit_and_cursor() {
        let (dir, store) = temp_store("page");
        // Three clusters: distinct taint sources in f, g, h.
        for (i, f) in ["f", "g", "h"].iter().enumerate() {
            store.insert(&tainted(f, "v", i, i + 1)).unwrap();
        }
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(
            &db_s,
            &ClustersOptions {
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

        let mut out = Vec::new();
        let code = run(
            &db_s,
            &ClustersOptions {
                limit: Some(2),
                cursor: Some(2),
                json: true,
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
    fn empty_store_reports_zero_clusters() {
        let (dir, _store) = temp_store("empty");
        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(&db_s, &ClustersOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("0 root-cause cluster(s)"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }
}
