//! `strata summaries`: interprocedural parameter/return constant
//! summaries (roadmap 2D/D4).
//!
//! Loads a Rust crate, lowers every function CFG, resolves recorded
//! call sites through the crate call graph, and runs
//! [`strata_core::summaries::compute_summaries`]. Rust only for now —
//! other frontends do not yet record call/return/parameter data in
//! their CFGs.

use std::collections::HashMap;
use std::path::Path;
use std::process::ExitCode;

use serde::Serialize;
use strata_core::entity::function_entity_id;
use strata_core::summaries::{compute_summaries, FunctionSummary, SummaryVal};
use strata_frontends::project::RustProject;
use strata_frontends::rust::cfg::function_graphs;

/// One reported summary paired with its canonical entity id.
#[derive(Serialize)]
struct SummaryReport {
    /// Canonical `function:{file}::{entity}` id.
    entity: String,
    summary: FunctionSummary,
}

/// Compute summaries for the crate rooted at `path` (a `lib.rs` or
/// `main.rs`), returning `(entity id, summary)` pairs in file order.
pub fn compute(path: &Path) -> std::io::Result<Vec<(String, FunctionSummary)>> {
    let project = RustProject::load(path)?;
    let call_graph = project.call_graph();

    // Lower every file's CFGs and index them by canonical entity id.
    let mut graphs = Vec::new();
    let mut entity_ids = Vec::new();
    for (file_path, file) in &project.files {
        for graph in function_graphs(file) {
            let entity = graph
                .qualifier
                .clone()
                .unwrap_or_else(|| graph.name.clone());
            entity_ids.push(function_entity_id(file_path, &entity));
            graphs.push(graph);
        }
    }
    let index: HashMap<&str, usize> = entity_ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();

    // (caller entity id, row, col) -> resolved callee entity id.
    let mut edge_map: HashMap<(String, usize, usize), String> = HashMap::new();
    for edge in &call_graph.edges {
        if let Some(callee) = &edge.callee {
            edge_map.insert((edge.caller.clone(), edge.row, edge.col), callee.clone());
        }
    }

    let summaries = compute_summaries(&graphs, &|caller, call| {
        edge_map
            .get(&(entity_ids[caller].clone(), call.pos.row, call.pos.col))
            .and_then(|callee| index.get(callee.as_str()).copied())
    });

    let reports: Vec<(String, FunctionSummary)> =
        entity_ids.iter().cloned().zip(summaries).collect();
    Ok(reports)
}

/// Build summaries for the crate rooted at `path` (a `lib.rs` or
/// `main.rs`) and print them, or emit JSON with `--json`.
pub fn run(path: &Path, json: bool) -> ExitCode {
    let reports = match compute(path) {
        Ok(r) => r,
        Err(e) => {
            return crate::cli_error(
                json,
                "io_error",
                strata_core::error::ErrorClass::Internal,
                format!("error loading {}: {e}", path.display()),
            );
        }
    };

    if json {
        let docs: Vec<SummaryReport> = reports
            .into_iter()
            .map(|(entity, summary)| SummaryReport { entity, summary })
            .collect();
        let env = strata_core::result::ResultEnvelope::new(
            "summaries",
            serde_json::json!({"root": path.display().to_string()}),
            serde_json::to_value(&docs).unwrap_or_default(),
        )
        .snapshot(strata_core::result::SnapshotInfo::for_path(
            &path.display().to_string(),
            None,
        ));
        println!("{}", env.to_json_string_pretty());
    } else {
        println!("summaries for {}", path.display());
        println!("{} functions", reports.len());
        for (entity, s) in &reports {
            let fmt = |v: &SummaryVal| match v {
                SummaryVal::Unknown => "?".to_string(),
                SummaryVal::Const(c) => format!("{c}"),
                SummaryVal::NonConst => "non-const".to_string(),
            };
            let params = if s.params.is_empty() {
                "()".to_string()
            } else {
                format!(
                    "({})",
                    s.params.iter().map(fmt).collect::<Vec<_>>().join(", ")
                )
            };
            println!("  {entity}  params={params} returns={}", fmt(&s.returns));
        }
    }
    ExitCode::SUCCESS
}
