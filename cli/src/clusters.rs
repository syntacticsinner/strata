//! `strata clusters`: root-cause clustering of `tainted_use` findings
//! by shared source definition (capability catalog X29 first slice —
//! `docs/planning/capability-extensions.md`).
//!
//! Taint sources are CFG-local definition ids, unique per function —
//! clusters are keyed by `(function, def_id)` and list the sink
//! findings each source may taint.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use strata_core::error::ErrorClass;
use strata_core::fact_store::FactStore;
use strata_core::findings::taint_source_clusters;
use strata_core::result::ResultEnvelope;

use crate::cli_error;

/// Parsed `strata clusters` options.
#[derive(Debug, Default)]
pub struct ClustersOptions {
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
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
    let facts = match store.query_by_type("tainted_use") {
        Ok(f) => f,
        Err(e) => {
            return cli_error(
                opts.json,
                "store_error",
                ErrorClass::Internal,
                format!("error querying tainted_use facts: {e}"),
            );
        }
    };
    let clusters = taint_source_clusters(facts.iter().map(|f| (f, "tainted_use")));
    let request = serde_json::json!({"db": db_path});
    if opts.json {
        let env = ResultEnvelope::new(
            "clusters",
            request,
            serde_json::json!({"clusters": clusters}),
        );
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(
            out,
            "{} root-cause cluster(s) in {db_path}:",
            clusters.len()
        );
        for c in &clusters {
            let _ = writeln!(
                out,
                "  {}::def#{} `{}` at {}:{} — {} sink(s)",
                c.function,
                c.def_id,
                c.variable,
                c.row,
                c.col,
                c.members.len()
            );
            for m in &c.members {
                let mut line = format!("    {} {} {}", m.fact_type, m.function, m.subject);
                if !m.qualifier.is_empty() {
                    line.push_str(&format!(" ({})", m.qualifier));
                }
                let _ = writeln!(out, "{line}");
            }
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
        assert!(text.contains("2 sink(s)"), "{text}");
        assert!(text.contains("g::def#1"), "{text}");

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
