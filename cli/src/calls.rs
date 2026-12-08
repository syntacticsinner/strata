//! `strata calls`: call-graph extraction and queries.
//!
//! For `.rs` paths, loads a Rust crate from its root (`lib.rs`/`main.rs`)
//! via `strata_frontends::project::RustProject`. For `.py` paths, loads a
//! Python project from the script's directory via
//! `strata_frontends::python_project::PythonProject`. For `.go` paths,
//! loads the module containing the file via
//! `strata_frontends::go_project::GoProject`. For `.c`/`.h` paths, loads
//! the link cluster and include closure via
//! `strata_frontends::c_project::CProject`. For `.js`/`.jsx`/`.mjs`/`.cjs`
//! paths, loads the module tree via `strata_frontends::js_project::JsProject`.
//! Prints edges,
//! optionally stores them as `call_edge` facts, and supports
//! `--callers-of` traversal queries.

use std::path::Path;

use strata_core::config::ProjectConfig;
use strata_core::fact_store::{Fact, FactStore, Provenance};
use strata_core::variant::Variant;
use strata_frontends::c_project::CProject;
use strata_frontends::callgraph::CallGraph;
use strata_frontends::go_project::GoProject;
use strata_frontends::js_project::JsProject;
use strata_frontends::project::RustProject;
use strata_frontends::python_project::PythonProject;

/// Assumptions attached to stored Rust call-edge facts.
pub const CALL_GRAPH_ASSUMPTIONS: &[&str] = &[
    "syntax-directed resolution, not type-checked",
    "calls inside closures are attributed to the enclosing function",
    "macro invocations are not recorded as calls",
    "glob imports and `use ... as` aliases are not resolved",
    "method calls on receivers other than `self` are unresolved",
    "enum-variant and tuple-struct constructor calls are unresolved",
];

/// Assumptions attached to stored Python call-edge facts.
pub const PYTHON_CALL_GRAPH_ASSUMPTIONS: &[&str] = &[
    "syntax-directed resolution, not type-checked",
    "the script's directory is treated as a single module namespace",
    "dynamic imports (importlib, __import__) are not resolved",
    "star imports are not expanded",
    "calls on receivers other than self/cls or imported modules are unresolved",
    "class constructors and arbitrary attribute calls are unresolved",
    "calls in class bodies outside methods are not recorded",
];

/// Assumptions attached to stored Go call-edge facts.
pub const GO_CALL_GRAPH_ASSUMPTIONS: &[&str] = &[
    "syntax-directed resolution, not type-checked",
    "each directory is treated as a single package",
    "stdlib and external module imports are not resolved",
    "method calls on variables are unresolved (no type information)",
    "dot and blank imports bind no callable name",
    "function values, builtins, and conversions are unresolved",
];

/// Assumptions attached to stored C call-edge facts.
pub const C_CALL_GRAPH_ASSUMPTIONS: &[&str] = &[
    "syntax-directed resolution, not type-checked",
    "the entry directory's .c files form one link cluster; quoted includes add headers",
    "quoted includes resolve relative to the including file, its ancestors, and ancestor include/ dirs",
    "angle-bracket system includes, #include_next, and preprocessor conditionals are not modeled",
    "receiver/field calls (s.f(), p->f()) and function pointers are unresolved",
    "linkage is not modeled: static functions may resolve across translation units; ambiguous names stay unresolved",
];

/// Assumptions attached to stored JavaScript call-edge facts.
pub const JS_CALL_GRAPH_ASSUMPTIONS: &[&str] = &[
    "syntax-directed resolution, not type-checked",
    "the entry file's directory is the project root; the whole tree is one module namespace",
    "bare specifiers (node_modules, package.json exports/imports) are not resolved",
    "dynamic import() and module.exports/exports.x CommonJS exports are not modeled",
    "calls on receivers other than this, classes, and imported namespaces are unresolved",
    "constructor (new) calls are recorded but unresolved",
    "object-literal methods share the bare method name as their entity",
];

/// Load a crate, Go package, Python project, or JavaScript project and
/// build its call graph.
pub fn build_call_graph(root: &Path) -> std::io::Result<CallGraph> {
    match root.extension().and_then(|e| e.to_str()) {
        Some("py") => PythonProject::load(root).map(|p| p.call_graph()),
        Some("go") => GoProject::load(root).map(|p| p.call_graph()),
        Some("c") | Some("h") => CProject::load(root).map(|p| p.call_graph()),
        Some("js") | Some("jsx") | Some("mjs") | Some("cjs") => {
            JsProject::load(root).map(|p| p.call_graph())
        }
        _ => RustProject::load(root).map(|p| p.call_graph()),
    }
}

/// Store every call edge as a `call_edge` fact. Each edge's derived
/// `variant` (e.g. merged Go file build constraints) is conjoined with
/// the invocation `variant`; edges whose constraints conflict with the
/// invocation are skipped. When `config` is present, its path and
/// content fingerprint are recorded in each fact's provenance
/// assumptions.
///
/// Storing is replace-on-rerun (roadmap 2.3 incremental invalidation):
/// prior `call_edge` facts for the same producer and root are deleted
/// first, so re-running `strata calls --db` does not accumulate
/// duplicates.
pub fn store_call_edges(
    store: &FactStore,
    root: &Path,
    graph: &CallGraph,
    producer: &str,
    assumptions: &[&str],
    variant: &Variant,
    config: Option<&ProjectConfig>,
) -> Result<(), rusqlite::Error> {
    store.delete_for_source(producer, &root.display().to_string())?;
    let mut all_assumptions: Vec<String> = assumptions.iter().map(|s| s.to_string()).collect();
    if let Some(cfg) = config {
        all_assumptions.push(cfg.provenance_assumption());
    }
    let provenance = Provenance {
        source: root.display().to_string(),
        producer: producer.to_string(),
        configuration: None,
        assumptions: all_assumptions,
    };
    for edge in &graph.edges {
        let Some(edge_variant) = variant.merge(&edge.variant) else {
            continue;
        };
        store.insert_with_variant(
            &Fact::CallEdge {
                caller: edge.caller.clone(),
                callee_text: edge.callee_text.clone(),
                callee: edge.callee.clone(),
                row: edge.row,
                col: edge.col,
                provenance: provenance.clone(),
            },
            &edge_variant,
        )?;
    }
    Ok(())
}

/// Print `call_edge` facts returned by [`FactStore::callers_of`] or
/// [`FactStore::callees_of`] for the `strata callers`/`strata callees`
/// commands. `callers` selects the "who calls entity" direction.
pub fn print_stored_call_edges(entity: &str, edges: &[Fact], callers: bool) {
    use strata_core::fact_store::Fact;
    let mut lines = Vec::new();
    for fact in edges {
        if let Fact::CallEdge {
            caller,
            callee_text,
            callee,
            row,
            col,
            provenance,
        } = fact
        {
            let pos = format!("{}:{}:{}", provenance.source, row + 1, col + 1);
            if callers {
                lines.push(format!("  {caller}  (calls {callee_text} at {pos})"));
            } else {
                let target = callee.as_deref().unwrap_or(callee_text);
                let marker = if callee.is_some() {
                    ""
                } else {
                    " (unresolved)"
                };
                lines.push(format!("  {caller} -> {target}{marker}  (at {pos})"));
            }
        }
    }
    if lines.is_empty() {
        if callers {
            println!("no resolved callers of {entity}");
        } else {
            println!("no stored call edges from {entity}");
        }
    } else {
        if callers {
            println!("{} caller(s) of {entity}:", lines.len());
        } else {
            println!("{} callee(s) of {entity}:", lines.len());
        }
        for line in lines {
            println!("{line}");
        }
    }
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
