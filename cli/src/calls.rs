//! `strata calls`: crate-level call-graph extraction and queries.
//!
//! Loads a Rust crate from its root (`lib.rs`/`main.rs`), resolves call
//! sites via `strata_frontends::callgraph`, prints edges, optionally
//! stores them as `call_edge` facts, and supports `--callers-of`
//! traversal queries.

use std::path::Path;

use strata_core::fact_store::{Fact, FactStore, Provenance};
use strata_frontends::callgraph::CallGraph;
use strata_frontends::project::RustProject;

/// Assumptions attached to stored call-edge facts.
pub const CALL_GRAPH_ASSUMPTIONS: &[&str] = &[
    "syntax-directed resolution, not type-checked",
    "calls inside closures are attributed to the enclosing function",
    "macro invocations are not recorded as calls",
    "glob imports and `use ... as` aliases are not resolved",
    "method calls on receivers other than `self` are unresolved",
    "enum-variant and tuple-struct constructor calls are unresolved",
];

/// Load a crate and build its call graph.
pub fn build_call_graph(root: &Path) -> std::io::Result<CallGraph> {
    let project = RustProject::load(root)?;
    Ok(project.call_graph())
}

/// Store every call edge as a `call_edge` fact.
pub fn store_call_edges(
    store: &FactStore,
    root: &Path,
    graph: &CallGraph,
) -> Result<(), rusqlite::Error> {
    let provenance = Provenance {
        source: root.display().to_string(),
        producer: "rust-call-graph".to_string(),
        configuration: None,
        assumptions: CALL_GRAPH_ASSUMPTIONS
            .iter()
            .map(|s| s.to_string())
            .collect(),
    };
    for edge in &graph.edges {
        store.insert(&Fact::CallEdge {
            caller: edge.caller.clone(),
            callee_text: edge.callee_text.clone(),
            callee: edge.callee.clone(),
            row: edge.row,
            col: edge.col,
            provenance: provenance.clone(),
        })?;
    }
    Ok(())
}

/// Print the call graph. When `callers_of` is set, print only the
/// resolved callers of that entity instead.
pub fn print_call_graph(root: &Path, graph: &CallGraph, callers_of: Option<&str>) {
    if let Some(target) = callers_of {
        let callers = graph.callers_of(target);
        if callers.is_empty() {
            println!("no resolved callers of {target}");
        } else {
            println!("{} caller(s) of {target}:", callers.len());
            for e in callers {
                println!(
                    "  {}  (calls {} at {}:{})",
                    e.caller,
                    e.callee_text,
                    e.row + 1,
                    e.col + 1
                );
            }
        }
        return;
    }

    let resolved = graph.resolved().count();
    let unresolved = graph.unresolved().count();
    println!("call graph for {}", root.display());
    println!(
        "{} functions, {} call sites ({resolved} resolved, {unresolved} unresolved)",
        graph.functions.len(),
        graph.edges.len()
    );
    for e in &graph.edges {
        match &e.callee {
            Some(callee) => println!(
                "  {} -> {}  ({} at {}:{})",
                e.caller,
                callee,
                e.callee_text,
                e.caller_file.display(),
                e.row + 1
            ),
            None => println!(
                "  {} -> ?{}  (unresolved at {}:{})",
                e.caller,
                e.callee_text,
                e.caller_file.display(),
                e.row + 1
            ),
        }
    }
}
