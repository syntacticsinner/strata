//! Analysis-pass metadata contract and in-process registry
//! (roadmap 2D/D1; `docs/planning/integration-contracts.md` §11).
//!
//! Every fact-producing or report-producing analysis the CLI can
//! run is described by an [`AnalysisPass`] record: stable name and
//! contract version, required inputs, produced fact types, entity
//! scope, precision profile, assumptions, resource budget, cache-key
//! inputs, invalidation dependencies, determinism level, and known
//! limitations. [`PASSES`] is the in-process registry; it is the
//! contract future schedulers, cache layers, and corpus runners
//! consume — the registry matters more than any deployment shape.
//!
//! This first slice registers the passes that exist today: the
//! `dataflow.*` analyses, the `callgraph.*` language frontends,
//! `entities`, `concepts`, `diff`, `versions`, and `deps`. Build-model
//! parsers (`build`/`cargo`/`cmake`/`meson`/`package`/`compile-commands`)
//! are parses rather than analyses and are not registered here.

use serde::Serialize;

/// The entity scope a pass operates over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum PassScope {
    /// Per source file (e.g. symbol/import extraction helpers).
    File,
    /// Per function body lowered to a CFG.
    Function,
    /// Across the whole repository tree.
    Repository,
}

/// The precision/soundness profile a pass provides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Precision {
    /// Syntax-directed extraction only; no flow reasoning.
    SyntaxDirected,
    /// Per-function CFG data-flow reasoning.
    IntraproceduralFlow,
    /// Data-flow reasoning joined across the functions of one
    /// analyzed scope (e.g. context-insensitive summaries, 2D/D4).
    InterproceduralFlow,
    /// Whole-repository graph reasoning.
    RepositoryGraph,
    /// Heuristic classification over extracted evidence.
    Heuristic,
}

/// Determinism guarantee for pass output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Determinism {
    /// Identical inputs always produce identical facts.
    Deterministic,
    /// Output may vary with iteration order or environment.
    BestEffort,
}

/// Resource guidance for a pass. Budgets are advisory metadata for
/// schedulers; passes do not currently enforce them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ResourceBudget {
    /// Soft cap on per-input size in bytes; `None` = unbounded.
    pub max_input_bytes: Option<u64>,
    /// Human-readable budget note.
    pub note: &'static str,
}

/// Metadata contract for one analysis pass.
#[derive(Debug, Clone, Serialize)]
pub struct AnalysisPass {
    /// Stable pass identifier, e.g. `dataflow.reaching-definitions`.
    pub name: &'static str,
    /// Pass contract version; bump on incompatible metadata changes.
    pub version: u32,
    /// Inputs the pass requires (files, models, config).
    pub inputs: &'static [&'static str],
    /// Fact types the pass produces (`[]` for report-only passes).
    pub outputs: &'static [&'static str],
    /// Entity scope the pass operates over.
    pub scope: PassScope,
    /// Precision/soundness profile.
    pub precision: Precision,
    /// Stated assumptions the results rely on.
    pub assumptions: &'static [&'static str],
    /// Advisory resource budget.
    pub resource_budget: ResourceBudget,
    /// Inputs that participate in the cache key when the pass is
    /// cacheable.
    pub cache_key_inputs: &'static [&'static str],
    /// Invalidation dependencies: producer/source scopes whose
    /// changes invalidate this pass's facts.
    pub invalidation_deps: &'static [&'static str],
    /// Determinism guarantee.
    pub determinism: Determinism,
    /// Known limitations.
    pub limitations: &'static [&'static str],
}

const DF_INPUTS: &[&str] = &[
    "source file via language frontend",
    "strata.toml [analysis] enabled",
];
const DF_CACHE: &[&str] = &["language", "file name", "source bytes"];
const DF_LIMITS: &[&str] = &[
    "intraprocedural only",
    "variable identity by name",
    "no path/context sensitivity",
];

const fn dataflow_pass(name: &'static str, outputs: &'static [&'static str]) -> AnalysisPass {
    AnalysisPass {
        name,
        version: 1,
        inputs: DF_INPUTS,
        outputs,
        scope: PassScope::Function,
        precision: Precision::IntraproceduralFlow,
        assumptions: &[
            "frontend CFG lowering is complete for the construct",
            "variable identity by name within a function",
        ],
        resource_budget: ResourceBudget {
            max_input_bytes: Some(4 << 20),
            note: "per-function CFG; linear in CFG size",
        },
        cache_key_inputs: DF_CACHE,
        invalidation_deps: &["producer=dataflow.<analysis>", "source=<file>"],
        determinism: Determinism::Deterministic,
        limitations: DF_LIMITS,
    }
}

const CALLGRAPH_INPUTS: &[&str] = &[
    "source file(s) via language frontend",
    "strata.toml [analysis] enabled",
];

const fn callgraph_pass(name: &'static str) -> AnalysisPass {
    AnalysisPass {
        name,
        version: 1,
        inputs: CALLGRAPH_INPUTS,
        outputs: &["call_edge"],
        scope: PassScope::Repository,
        precision: Precision::RepositoryGraph,
        assumptions: &[
            "syntax-directed name resolution only",
            "stdlib/external calls stay unresolved (callee = null)",
        ],
        resource_budget: ResourceBudget {
            max_input_bytes: None,
            note: "per-file parse plus in-memory graph",
        },
        cache_key_inputs: DF_CACHE,
        invalidation_deps: &["producer=callgraph.<lang>", "source=<file>"],
        determinism: Determinism::Deterministic,
        limitations: &[
            "no type information",
            "dynamic dispatch unresolved",
            "macro/dynamic codegen invisible",
        ],
    }
}

/// The registry of known analysis passes.
pub static PASSES: &[AnalysisPass] = &[
    dataflow_pass("dataflow.reaching-definitions", &["reaching_definition"]),
    dataflow_pass("dataflow.liveness", &["liveness"]),
    dataflow_pass("dataflow.dead-stores", &["dead_store"]),
    dataflow_pass("dataflow.use-def-chains", &["use_def_chain"]),
    dataflow_pass("dataflow.available-variables", &["available_variables"]),
    dataflow_pass("dataflow.available-definitions", &["available_definitions"]),
    dataflow_pass("dataflow.available-expressions", &["available_expressions"]),
    dataflow_pass("dataflow.constant-propagation", &["constant_propagation"]),
    dataflow_pass("dataflow.unused-variables", &["unused_variable"]),
    dataflow_pass("dataflow.unreachable-blocks", &["unreachable_block"]),
    dataflow_pass("dataflow.branch-pruning", &["dead_branch"]),
    dataflow_pass("dataflow.interval-analysis", &["interval_bound"]),
    dataflow_pass("dataflow.taint-analysis", &["tainted_use"]),
    // Interprocedural summaries join call-site evidence across a
    // file's function set, so they are file-scoped rather than
    // per-function like the `dataflow_pass` entries above.
    AnalysisPass {
        name: "dataflow.interprocedural-summaries",
        version: 1,
        inputs: DF_INPUTS,
        outputs: &["function_summary"],
        scope: PassScope::File,
        precision: Precision::InterproceduralFlow,
        assumptions: &[
            "frontend CFG lowering records params/calls/returns (Rust today)",
            "context-insensitive: call-site evidence joined across the file",
            "variable identity by name within a function",
        ],
        resource_budget: ResourceBudget {
            max_input_bytes: Some(4 << 20),
            note: "per-file function set; one seeded const-prop pass per function",
        },
        cache_key_inputs: DF_CACHE,
        invalidation_deps: &[
            "producer=dataflow.interprocedural-summaries",
            "source=<file>",
        ],
        determinism: Determinism::Deterministic,
        limitations: &[
            "context-insensitive; no path or call-site sensitivity",
            "file-local resolution; cross-file calls count as unresolved",
            "only frontends populating params/call/return records contribute",
        ],
    },
    callgraph_pass("callgraph.rust"),
    callgraph_pass("callgraph.python"),
    callgraph_pass("callgraph.go"),
    callgraph_pass("callgraph.c"),
    callgraph_pass("callgraph.cpp"),
    callgraph_pass("callgraph.js"),
    callgraph_pass("callgraph.ts"),
    callgraph_pass("callgraph.java"),
    AnalysisPass {
        name: "entities",
        version: 1,
        inputs: &[
            "source files via language frontends",
            "strata.toml [analysis] enabled",
        ],
        outputs: &["semantic_entity", "symbol", "import", "reference"],
        scope: PassScope::Repository,
        precision: Precision::SyntaxDirected,
        assumptions: &["canonical SemanticFile lowering per file"],
        resource_budget: ResourceBudget {
            max_input_bytes: None,
            note: "one parse per file",
        },
        cache_key_inputs: DF_CACHE,
        invalidation_deps: &["producer=entities", "source=<file>"],
        determinism: Determinism::Deterministic,
        limitations: &[
            "references record occurrences as written; resolution to entities is unmodeled",
            "no cross-file resolution",
        ],
    },
    AnalysisPass {
        name: "concepts",
        version: 1,
        inputs: &[
            "entities pass output",
            "built-in + file-defined concept definitions",
        ],
        outputs: &["concept_classification"],
        scope: PassScope::Repository,
        precision: Precision::Heuristic,
        assumptions: &["entity profiles from extracted facts only"],
        resource_budget: ResourceBudget {
            max_input_bytes: None,
            note: "linear in entity count",
        },
        cache_key_inputs: &["entity facts", "concept definitions", "variant"],
        invalidation_deps: &[
            "producer=concepts",
            "producer=entities",
            "concept definitions",
        ],
        determinism: Determinism::Deterministic,
        limitations: &[
            "heuristic verdicts; human overrides via `strata confirm`",
            "no type information",
        ],
    },
    AnalysisPass {
        name: "diff",
        version: 1,
        inputs: &["two repository revisions", "concept definitions"],
        outputs: &[],
        scope: PassScope::Repository,
        precision: Precision::SyntaxDirected,
        assumptions: &["semantic snapshots compared entity-by-entity"],
        resource_budget: ResourceBudget {
            max_input_bytes: None,
            note: "two full scans",
        },
        cache_key_inputs: &["both revisions' sources", "concept definitions"],
        invalidation_deps: &["producer=diff", "source=<file>"],
        determinism: Determinism::Deterministic,
        limitations: &["report-only; no persisted facts"],
    },
    AnalysisPass {
        name: "versions",
        version: 1,
        inputs: &["repository tree"],
        outputs: &["language_version"],
        scope: PassScope::Repository,
        precision: Precision::SyntaxDirected,
        assumptions: &["declarations parsed from known file formats"],
        resource_budget: ResourceBudget {
            max_input_bytes: None,
            note: "tree walk + per-file parse",
        },
        cache_key_inputs: &["repository tree"],
        invalidation_deps: &["producer=version-detection", "source=<file>"],
        determinism: Determinism::Deterministic,
        limitations: &["declaration detection only; no version-gated semantics"],
    },
    AnalysisPass {
        name: "deps",
        version: 1,
        inputs: &["repository tree"],
        outputs: &["dependency_version"],
        scope: PassScope::Repository,
        precision: Precision::SyntaxDirected,
        assumptions: &["lockfile/requirements formats parsed syntactically"],
        resource_budget: ResourceBudget {
            max_input_bytes: None,
            note: "tree walk + per-file parse",
        },
        cache_key_inputs: &["repository tree"],
        invalidation_deps: &["producer=dependency-detection", "source=<file>"],
        determinism: Determinism::Deterministic,
        limitations: &[
            "versions and provenance only; no dependency-graph resolution",
            "bun.lockb (binary) unsupported",
        ],
    },
];

/// Look up a registered pass by name.
pub fn pass(name: &str) -> Option<&'static AnalysisPass> {
    PASSES.iter().find(|p| p.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_covers_all_dataflow_analyses() {
        for analysis in crate::dataflow::ANALYSES {
            let name = format!("dataflow.{analysis}");
            let p = pass(&name).unwrap_or_else(|| panic!("missing pass {name}"));
            assert!(matches!(p.scope, PassScope::Function | PassScope::File));
            assert!(matches!(
                p.precision,
                Precision::IntraproceduralFlow | Precision::InterproceduralFlow
            ));
            assert!(!p.outputs.is_empty());
        }
    }

    #[test]
    fn pass_names_are_unique() {
        let mut names: Vec<&str> = PASSES.iter().map(|p| p.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), PASSES.len());
    }

    #[test]
    fn every_pass_declares_contract_fields() {
        for p in PASSES {
            assert!(!p.inputs.is_empty(), "{}: no inputs", p.name);
            assert!(!p.assumptions.is_empty(), "{}: no assumptions", p.name);
            assert!(!p.limitations.is_empty(), "{}: no limitations", p.name);
            assert!(
                !p.invalidation_deps.is_empty(),
                "{}: no invalidation",
                p.name
            );
            assert!(p.version >= 1);
        }
    }
}
