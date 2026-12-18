//! Fact store: typed facts with provenance.
//!
//! This is the first increment of roadmap item 1.5's typed fact store.
//! It uses SQLite as the storage backend and provides:
//!
//! - Fact schema (entities, relationships, provenance)
//! - Fact insertion with provenance
//! - Basic query API
//!
//! The schema is designed for the vertical slice and will evolve.

use rusqlite::{params, Connection, Result as SqliteResult};
use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::build::project::{BuildEdge, CanonicalPackage, CanonicalTarget};
use crate::dataflow::{Expr, ExprRecompute, ExprUseResult, TaintSource};
use crate::variant::Variant;

/// Certainty category for a derived fact, per the evidence-first
/// contract (`docs/planning/integration-contracts.md` §2).
///
/// Producers should set the strongest category they can justify:
/// `Certain` for directly observed declarations, `Likely` for
/// syntax-directed approximations, `Possible` for speculative results.
/// `Unknown` is the default for facts whose certainty has not been
/// assessed; `Conflicting`/`NotAnalyzed`/`Failed` are reserved for
/// analyses that detected contradictions, skipped scopes, or errors.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Certainty {
    /// Directly observed or declared; no approximation.
    Certain,
    /// Derived by a documented approximation (e.g. syntax-directed
    /// resolution without type information).
    Likely,
    /// Speculative; may not hold.
    Possible,
    /// Certainty not assessed (default).
    #[default]
    Unknown,
    /// Sources disagree; the fact may be wrong.
    Conflicting,
    /// The producing analysis did not cover this fact's scope.
    NotAnalyzed,
    /// The producing analysis failed for this fact's scope.
    Failed,
}

impl Certainty {
    /// Parse a stored certainty string; unknown values map to
    /// [`Certainty::Unknown`].
    pub fn parse(s: &str) -> Certainty {
        match s {
            "certain" => Certainty::Certain,
            "likely" => Certainty::Likely,
            "possible" => Certainty::Possible,
            "conflicting" => Certainty::Conflicting,
            "not_analyzed" => Certainty::NotAnalyzed,
            "failed" => Certainty::Failed,
            _ => Certainty::Unknown,
        }
    }

    /// Canonical storage/display string.
    pub fn as_str(&self) -> &'static str {
        match self {
            Certainty::Certain => "certain",
            Certainty::Likely => "likely",
            Certainty::Possible => "possible",
            Certainty::Unknown => "unknown",
            Certainty::Conflicting => "conflicting",
            Certainty::NotAnalyzed => "not_analyzed",
            Certainty::Failed => "failed",
        }
    }
}

/// Where a fact's `source` came from (evidence envelope `source_kind`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// A repository source or data file.
    RepositoryFile,
    /// A generated file or build artifact.
    GeneratedFile,
    /// A build manifest or project file (Makefile, Cargo.toml, ...).
    Manifest,
    /// Compiler/toolchain output.
    CompilerOutput,
    /// User-supplied input (config, overrides).
    UserInput,
    /// Plugin-produced data.
    Plugin,
    /// Anything else, stored verbatim.
    Other(String),
}

impl SourceKind {
    /// Parse a stored source-kind string; unrecognized values become
    /// [`SourceKind::Other`].
    pub fn parse(s: &str) -> SourceKind {
        match s {
            "repository_file" => SourceKind::RepositoryFile,
            "generated_file" => SourceKind::GeneratedFile,
            "manifest" => SourceKind::Manifest,
            "compiler_output" => SourceKind::CompilerOutput,
            "user_input" => SourceKind::UserInput,
            "plugin" => SourceKind::Plugin,
            other => SourceKind::Other(other.to_string()),
        }
    }

    /// Canonical storage string.
    pub fn as_str(&self) -> &str {
        match self {
            SourceKind::RepositoryFile => "repository_file",
            SourceKind::GeneratedFile => "generated_file",
            SourceKind::Manifest => "manifest",
            SourceKind::CompilerOutput => "compiler_output",
            SourceKind::UserInput => "user_input",
            SourceKind::Plugin => "plugin",
            SourceKind::Other(s) => s.as_str(),
        }
    }
}

/// Provenance/evidence envelope for a fact.
///
/// Extends the original source/producer/configuration/assumptions core
/// with the evidence-envelope fields from
/// `docs/planning/integration-contracts.md` §2. All added fields are
/// optional and default to "unspecified" so existing producers keep
/// working; databases written before these columns existed read back
/// with defaults.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    /// Source file or origin (e.g., file path, build system).
    pub source: String,
    /// Frontend or analysis pass that produced this fact.
    pub producer: String,
    /// Configuration that affected this fact (e.g., build variant).
    pub configuration: Option<String>,
    /// Assumptions made in deriving this fact.
    pub assumptions: Vec<String>,
    /// Kind of the fact's source, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_kind: Option<SourceKind>,
    /// Revision or content hash the fact was derived under, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    /// Certainty of the derived fact.
    #[serde(default)]
    pub certainty: Certainty,
    /// Version of the producing pass/tool. When `None` at insert time,
    /// [`FactStore`] stamps the strata crate version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub producer_version: Option<String>,
    /// Entity/fact ids this fact was derived from (derivation links for
    /// composed analyses). Stored as a JSON array.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub derived_from: Vec<String>,
}

impl Provenance {
    /// Rebuild provenance from storage columns. `NULL`/missing values
    /// map to the "unspecified" defaults so rows written before the
    /// evidence-envelope columns existed read back cleanly.
    #[allow(clippy::too_many_arguments)]
    fn from_columns(
        source: String,
        producer: String,
        configuration: Option<String>,
        assumptions_json: &str,
        source_kind: Option<String>,
        revision: Option<String>,
        certainty: Option<String>,
        producer_version: Option<String>,
        derived_from_json: Option<&str>,
    ) -> Provenance {
        Provenance {
            source,
            producer,
            configuration,
            assumptions: serde_json::from_str(assumptions_json).unwrap_or_default(),
            source_kind: source_kind.map(|s| SourceKind::parse(&s)),
            revision,
            certainty: certainty.map(|s| Certainty::parse(&s)).unwrap_or_default(),
            producer_version,
            derived_from: derived_from_json
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default(),
        }
    }
}

/// Current schema version for all fact families this build writes.
///
/// Fact payloads are versioned per family: when a family's JSON shape
/// changes incompatibly, bump its entry in
/// [`FactStore::fact_schema_version`] and add a migration rule for old
/// payloads. Version 1 covers every family written so far; rows stored
/// before the `schema_version` column existed read back as 1, which is
/// correct for all pre-versioning payloads.
pub const FACT_SCHEMA_VERSION: u32 = 1;

/// A definition site reported by a data-flow analysis.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct DefSite {
    pub variable: String,
    pub row: usize,
    pub col: usize,
}

/// One statement-granularity liveness entry inside a `liveness` fact.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StmtLive {
    /// Index into the block's statement list.
    pub stmt: usize,
    /// Variables live immediately before the statement.
    pub live_in: Vec<String>,
    /// Variables live immediately after the statement.
    pub live_out: Vec<String>,
}

/// A typed fact with provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fact {
    /// A file in the repository.
    File {
        path: String,
        language: String,
        provenance: Provenance,
    },
    /// A symbol (function, class, etc.). `id` is the canonical entity
    /// id (`core::entity`) when produced by `strata entities`.
    Symbol {
        id: String,
        name: String,
        kind: String,
        file_path: String,
        provenance: Provenance,
    },
    /// A canonical semantic entity for one parsed source file
    /// (planning 2E/E2): the `file:` anchor plus extraction counts so
    /// queries can gauge coverage without reparsing.
    SemanticEntity {
        /// Canonical entity id (`file:{path}`).
        entity_id: String,
        /// Language name (e.g., `python`).
        language: String,
        /// Number of symbol declarations extracted.
        symbol_count: usize,
        /// Number of import declarations extracted.
        import_count: usize,
        /// Number of call sites extracted.
        call_count: usize,
        provenance: Provenance,
    },
    /// An import/include declaration normalized by the semantic model
    /// (planning 2E/E2). Resolution/linkage status is out of scope.
    Import {
        /// Repo-relative path of the file containing the import.
        file_path: String,
        /// Module/package path as written.
        module: String,
        /// Whole-path binding rename, when written.
        alias: Option<String>,
        /// Imported member names, rendered `name` or `name as alias`.
        names: Vec<String>,
        /// Leading-dot count for relative imports (0 = absolute).
        level: usize,
        /// Star/glob import.
        wildcard: bool,
        /// Source position of the declaration (zero-based row/col).
        row: usize,
        col: usize,
        provenance: Provenance,
    },
    /// A non-declaration name occurrence (planning 2E/E2 `reference`
    /// facts): a call target or import target as written, derived from
    /// [`crate::semantic_model::SemanticFile::references`]. Resolution
    /// to concrete entities stays a project-layer concern — these facts
    /// record occurrences, not links.
    Reference {
        /// Reference kind: `call` or `import`.
        kind: String,
        /// The referent as written (`io::stdin`, `crate::format`, ...).
        text: String,
        /// Repo-relative path of the file containing the occurrence.
        file_path: String,
        /// Source position of the occurrence (zero-based row/col).
        row: usize,
        col: usize,
        provenance: Provenance,
    },
    /// A source comment extracted by the semantic model (capability
    /// catalog X18 workaround/suppression archaeology). `entity` is the
    /// qualified name of the innermost enclosing symbol, or the nearest
    /// following symbol for leading doc/annotation comment blocks;
    /// `None` for file-level comments.
    Comment {
        /// Repo-relative path of the file containing the comment.
        file_path: String,
        /// Source position of the comment start (zero-based row/col).
        row: usize,
        col: usize,
        /// Raw comment text including the comment marker(s).
        text: String,
        /// Qualified name of the attributed symbol, when any.
        entity: Option<String>,
        provenance: Provenance,
    },
    /// Syntactic attributes/decorators/annotations recorded on a
    /// symbol declaration (capability X16 test-marker slice; X19
    /// visibility groundwork). `entity_id` is the canonical symbol
    /// entity id; `attributes` holds the normalized written texts
    /// (`test`, `cfg(test)`, `org.junit.Test`, `pytest.mark.skip`).
    /// Emitted only for symbols with at least one attribute.
    SymbolAttribute {
        /// Canonical entity id of the attributed symbol.
        entity_id: String,
        /// Normalized attribute texts, in source order.
        attributes: Vec<String>,
        /// Repo-relative path of the file containing the declaration.
        file_path: String,
        /// Source position of the declaration start (zero-based
        /// row/col).
        row: usize,
        col: usize,
        provenance: Provenance,
    },
    /// Effective visibility recorded on a symbol declaration
    /// (capability X19 first slice). `entity_id` is the canonical
    /// symbol entity id; `visibility` is one of the canonical
    /// vocabulary values documented on
    /// [`crate::semantic_model::Symbol::visibility`] (`public`,
    /// `protected`, `package`, `restricted`, `private`). Emitted only
    /// for symbols where the frontend records a visibility.
    SymbolVisibility {
        /// Canonical entity id of the symbol.
        entity_id: String,
        /// Canonical visibility value.
        visibility: String,
        /// Repo-relative path of the file containing the declaration.
        file_path: String,
        /// Source position of the declaration start (zero-based
        /// row/col).
        row: usize,
        col: usize,
        provenance: Provenance,
    },
    /// A build target.
    BuildTarget {
        name: String,
        makefile: String,
        provenance: Provenance,
    },
    /// A canonical build project lowered from a recognized manifest
    /// (roadmap 2B fact persistence). Carries summary counts only —
    /// the full [`crate::build::project::BuildProject`] is available
    /// via `strata build-model`.
    BuildProject {
        /// Canonical project id (`<kind>:<root>`).
        id: String,
        /// Build system kind (`cargo-workspace`, `make`, ...).
        kind: String,
        /// Manifest file the project was lowered from.
        manifest: String,
        /// Project root directory as provided.
        root: String,
        name: Option<String>,
        version: Option<String>,
        /// Lowered collection sizes.
        members: usize,
        targets: usize,
        edges: usize,
        packages: usize,
        commands: usize,
        variants: usize,
        diagnostics: usize,
        provenance: Provenance,
    },
    /// A canonical build target (roadmap 2B). Shares the
    /// `build_target` fact type with the legacy [`Fact::BuildTarget`]
    /// payload — canonical rows carry `id`/`kind` and are told apart
    /// on deserialize.
    CanonicalTarget {
        /// Canonical project id this target belongs to.
        project: String,
        target: CanonicalTarget,
        provenance: Provenance,
    },
    /// A canonical build-graph edge (roadmap 2B).
    BuildEdge {
        /// Canonical project id this edge belongs to.
        project: String,
        edge: BuildEdge,
        provenance: Provenance,
    },
    /// A canonical declared package dependency (roadmap 2B).
    PackageDependency {
        /// Canonical project id this package belongs to.
        project: String,
        package: CanonicalPackage,
        provenance: Provenance,
    },
    /// A workspace member/subdirectory/nested package (roadmap 2B).
    BuildUnit {
        /// Canonical project id this unit belongs to.
        project: String,
        unit: crate::build::project::BuildUnit,
        provenance: Provenance,
    },
    /// A recorded tool invocation (roadmap 2B).
    BuildCommand {
        /// Canonical project id this command belongs to.
        project: String,
        command: crate::build::project::BuildCommand,
        provenance: Provenance,
    },
    /// A configuration condition and the variant constraint it
    /// contributes (roadmap 2B).
    VariantSourceFact {
        /// Canonical project id this source belongs to.
        project: String,
        source: crate::build::project::VariantSource,
        provenance: Provenance,
    },
    /// A generated artifact.
    GeneratedArtifact {
        output_path: String,
        generator: String,
        inputs: Vec<String>,
        provenance: Provenance,
    },
    /// A reaching-definitions analysis result for one variable use.
    ReachingDefinition {
        /// Analysis that produced this fact (e.g., "reaching-definitions").
        analysis: String,
        /// Function containing the use.
        function: String,
        /// Variable being used.
        variable: String,
        /// Position of the use (zero-based row/col).
        use_row: usize,
        use_col: usize,
        /// Definitions that may reach this use.
        reaching: Vec<DefSite>,
        provenance: Provenance,
    },
    /// A liveness-analysis result for one basic block.
    Liveness {
        /// Analysis that produced this fact (e.g., "liveness").
        analysis: String,
        /// Function containing the block.
        function: String,
        /// Block index within the function CFG.
        block: usize,
        /// Variables live at block entry.
        live_in: Vec<String>,
        /// Variables live at block exit.
        live_out: Vec<String>,
        /// Per-statement live sets within the block (statement
        /// granularity); empty for facts written before statement
        /// liveness was recorded.
        stmts: Vec<StmtLive>,
        provenance: Provenance,
    },
    /// A use-def chain result: a definition and the uses it may reach.
    UseDefChain {
        /// Analysis that produced this fact (e.g., "use-def-chains").
        analysis: String,
        /// Function containing the definition.
        function: String,
        /// Variable being defined.
        variable: String,
        /// Position of the definition (zero-based row/col).
        def_row: usize,
        def_col: usize,
        /// Uses this definition may reach.
        uses: Vec<DefSite>,
        provenance: Provenance,
    },
    /// An available-variables analysis result for one basic block:
    /// variables defined on every path to block entry/exit.
    AvailableVariables {
        /// Analysis that produced this fact (e.g., "available-variables").
        analysis: String,
        /// Function containing the block.
        function: String,
        /// Block index within the function CFG.
        block: usize,
        /// Variables available at block entry.
        available_in: Vec<String>,
        /// Variables available at block exit.
        available_out: Vec<String>,
        provenance: Provenance,
    },
    /// An available-definitions analysis result for one basic block:
    /// definition sites reaching block entry/exit on every path.
    AvailableDefinitions {
        /// Analysis that produced this fact (e.g., "available-definitions").
        analysis: String,
        /// Function containing the block.
        function: String,
        /// Block index within the function CFG.
        block: usize,
        /// Definitions available at block entry.
        available_in: Vec<DefSite>,
        /// Definitions available at block exit.
        available_out: Vec<DefSite>,
        provenance: Provenance,
    },
    /// A dead-store analysis result: a definition whose value is never
    /// used on any path before being overwritten or going out of scope.
    DeadStore {
        /// Analysis that produced this fact (e.g., "dead-stores").
        analysis: String,
        /// Function containing the definition.
        function: String,
        /// Variable being defined.
        variable: String,
        /// Position of the dead definition (zero-based row/col).
        row: usize,
        col: usize,
        provenance: Provenance,
    },
    /// An unused-variable analysis result: a binding (local or
    /// parameter) whose variable is never read in the function.
    UnusedVariable {
        /// Analysis that produced this fact (e.g., "unused-variables").
        analysis: String,
        /// Function containing the binding.
        function: String,
        /// Variable name being bound.
        variable: String,
        /// Position of the definition (zero-based row/col).
        row: usize,
        col: usize,
        provenance: Provenance,
    },
    /// An unreachable-block analysis result: a basic block no path
    /// from the function entry reaches.
    UnreachableBlock {
        /// Analysis that produced this fact (e.g., "unreachable-blocks").
        analysis: String,
        /// Function containing the block.
        function: String,
        /// Block index within the function CFG.
        block: usize,
        /// Variable names used or defined by the dead block's
        /// statements (sorted, deduplicated) — what is dead.
        variables: Vec<String>,
        provenance: Provenance,
    },
    /// A branch-pruning result: a conditional CFG edge whose guard
    /// evaluates to `false` under constant propagation, so the edge
    /// is statically dead (roadmap 2.2).
    DeadBranch {
        /// Analysis that produced this fact (e.g., "branch-pruning").
        analysis: String,
        /// Function containing the edge.
        function: String,
        /// Source block of the pruned edge.
        from: usize,
        /// Destination block unreachable via this edge.
        to: usize,
        /// The guard expression that evaluated to `false`.
        guard: Expr,
        provenance: Provenance,
    },
    /// A constant-propagation result: a variable use whose value is a
    /// single known constant on every path reaching it.
    ConstantPropagation {
        /// Analysis that produced this fact (e.g., "constant-propagation").
        analysis: String,
        /// Function containing the use.
        function: String,
        /// Variable being used.
        variable: String,
        /// Position of the use (zero-based row/col).
        use_row: usize,
        use_col: usize,
        /// Rendered constant value (`42`, `true`, `"abc"`).
        value: String,
        provenance: Provenance,
    },
    /// An interval-analysis result: a variable use whose integer
    /// range is bounded on at least one side on every path reaching
    /// it (roadmap 2.2 abstract interpretation). Point intervals are
    /// omitted — `constant_propagation` covers exact values.
    IntervalBound {
        /// Analysis that produced this fact (e.g., "interval-analysis").
        analysis: String,
        /// Function containing the use.
        function: String,
        /// Variable being used.
        variable: String,
        /// Position of the use (zero-based row/col).
        use_row: usize,
        use_col: usize,
        /// Lower bound of the interval (`None` = unbounded below).
        lo: Option<i64>,
        /// Upper bound of the interval (`None` = unbounded above).
        hi: Option<i64>,
        provenance: Provenance,
    },
    /// A trip-count analysis result: a loop's affine iteration
    /// count when start, end, and step are constant (X10). `exact`
    /// is `true` when the loop guard is the only exit; `false`
    /// marks `count` as an upper bound under early exits.
    TripCount {
        /// Function containing the loop.
        function: String,
        /// Induction variable name.
        variable: String,
        /// Loop position (zero-based row/col).
        row: usize,
        col: usize,
        /// Iteration count (`0` for empty ranges).
        count: i64,
        /// `true` when `count` is exact (guard-only exits); `false`
        /// marks an upper bound. Missing on pre-flag payloads →
        /// `false` (conservative).
        exact: bool,
        provenance: Provenance,
    },
    /// An error-path analysis result: a recorded CFG error edge
    /// classified by where its destination can reach (X9 consumer —
    /// `docs/decisions/error-flow-edges.md`).
    ErrorPath {
        /// Analysis that produced this fact (e.g., "error-path").
        analysis: String,
        /// Function containing the edge.
        function: String,
        /// Source block of the error edge.
        from: usize,
        /// Destination block reached on the error path.
        to: usize,
        /// Whether `to` can reach a sink — the error propagates out
        /// of the function uncaught.
        reaches_exit: bool,
        /// Blocks reachable from `to` that no all-normal path from
        /// the entry reaches.
        error_only_blocks: usize,
        provenance: Provenance,
    },
    /// A taint-analysis result: a variable use that may depend on
    /// unmodeled definitions — call results, parameter bindings, and
    /// any other right-hand side the frontend could not summarize
    /// (roadmap 2D/D6 taint-style source-to-sink tracking; see
    /// `dataflow::taint_analysis` for the documented subset).
    TaintedUse {
        /// Analysis that produced this fact (e.g., "taint-analysis").
        analysis: String,
        /// Function containing the use.
        function: String,
        /// Variable being used.
        variable: String,
        /// Position of the use (zero-based row/col).
        use_row: usize,
        use_col: usize,
        /// Source definitions that may taint this use, bounded and
        /// ordered by position then id.
        sources: Vec<TaintSource>,
        /// Whether `sources` was truncated at the analysis cap.
        truncated: bool,
        /// Callees of calls whose arguments/receiver read the used
        /// variable in the same statement (sink context; empty for
        /// non-call uses). Additive — rows predating the field read
        /// back empty.
        call_context: Vec<String>,
        provenance: Provenance,
    },
    /// A null-analysis result: a variable use whose value is provably
    /// null on every path reaching it (roadmap 2D/D6 item 4 —
    /// null/optional-value reasoning; see `dataflow::null_analysis`
    /// for the documented subset).
    NullUse {
        /// Analysis that produced this fact (e.g., "null-analysis").
        analysis: String,
        /// Function containing the use.
        function: String,
        /// Variable being used.
        variable: String,
        /// Position of the use (zero-based row/col).
        use_row: usize,
        use_col: usize,
        /// Callees of calls whose arguments/receiver read the used
        /// variable in the same statement (sink context; empty for
        /// non-call uses).
        call_context: Vec<String>,
        provenance: Provenance,
    },
    /// An option-none analysis result: a variable use whose value is
    /// provably `Option::None` on every path reaching it (capability
    /// X12 first slice — `dataflow::option_none_analysis` /
    /// `maybe_option_none_analysis`).
    NoneUse {
        /// Analysis that produced this fact
        /// (`option-none-analysis` / `maybe-option-none-analysis`).
        analysis: String,
        /// Function containing the use.
        function: String,
        /// Variable being used.
        variable: String,
        /// Position of the use (zero-based row/col).
        use_row: usize,
        use_col: usize,
        /// Callees of calls whose arguments/receiver read the used
        /// variable in the same statement (sink context; empty for
        /// non-call uses).
        call_context: Vec<String>,
        provenance: Provenance,
    },
    /// A result-err analysis result: a variable use whose value is
    /// provably `Result::Err` on every path reaching it (capability
    /// X12 `Result` slice — `dataflow::result_err_analysis` /
    /// `maybe_result_err_analysis`).
    ErrUse {
        /// Analysis that produced this fact
        /// (`result-err-analysis` / `maybe-result-err-analysis`).
        analysis: String,
        /// Function containing the use.
        function: String,
        /// Variable being used.
        variable: String,
        /// Position of the use (zero-based row/col).
        use_row: usize,
        use_col: usize,
        /// Callees of calls whose arguments/receiver read the used
        /// variable in the same statement (sink context; empty for
        /// non-call uses).
        call_context: Vec<String>,
        provenance: Provenance,
    },
    /// An uninitialized-use analysis result: a use of a
    /// function-local variable that is not definitely assigned at
    /// that program point (roadmap 2.2; see
    /// `dataflow::uninitialized_uses` for the documented subset).
    UninitializedUse {
        /// Analysis that produced this fact
        /// (`uninitialized-uses`).
        analysis: String,
        /// Function containing the use.
        function: String,
        /// Variable being used.
        variable: String,
        /// Position of the use (zero-based row/col).
        use_row: usize,
        use_col: usize,
        /// `true` when no definition may reach the use (uninitialized
        /// on every path); `false` when a definition may reach but
        /// the variable is not assigned on every path.
        definite: bool,
        provenance: Provenance,
    },
    /// An available-expressions analysis result for one basic block:
    /// compound expressions computed on every path to block entry/exit.
    AvailableExpressions {
        /// Analysis that produced this fact (e.g., "available-expressions").
        analysis: String,
        /// Function containing the block.
        function: String,
        /// Block index within the function CFG.
        block: usize,
        /// Expressions available at block entry.
        available_in: Vec<Expr>,
        /// Expressions available at block exit.
        available_out: Vec<Expr>,
        /// Definitions in the block that recompute an already-available
        /// expression (common-subexpression candidates).
        recomputed: Vec<ExprRecompute>,
        /// Recorded expression uses in the block with per-use-site
        /// availability (roadmap 2.2 expression-use recording).
        expr_uses: Vec<ExprUseResult>,
        provenance: Provenance,
    },
    /// A context-insensitive interprocedural constant summary for
    /// one function in the analyzed scope (roadmap 2D/D4): joined
    /// parameter cells, the return cell, and the resolved call-site
    /// count. Scope-level resolution statistics ride along so queries
    /// can gauge how much evidence the summary rests on.
    FunctionSummary {
        /// Analysis that produced this fact
        /// (`interprocedural-summaries`).
        analysis: String,
        /// Function label (`Type::method` or bare name) — duplicated
        /// from `summary.function` for the `function` lookup column.
        function: String,
        /// The per-function summary payload.
        summary: crate::dataflow::InterproceduralSummary,
        /// Call records in scope that resolved to no analyzed
        /// function (external callees, dynamic dispatch).
        unresolved_calls: usize,
        /// Call records whose callee matched more than one analyzed
        /// function — they contributed to no summary.
        ambiguous_calls: usize,
        provenance: Provenance,
    },
    /// A context-insensitive effect summary for one function in the
    /// analyzed scope (roadmap 2D/D6 item 5 first slice — see
    /// `dataflow::effect_analysis` for the documented subset and
    /// vocabulary): I/O, allocation, and lock/synchronization kinds
    /// observed at the function's call sites plus effects propagated
    /// from resolved same-scope callees.
    FunctionEffects {
        /// Analysis that produced this fact (`effect-analysis`).
        analysis: String,
        /// Function label — duplicated from `effects.function` for
        /// the `function` lookup column.
        function: String,
        /// The per-function effect summary payload.
        effects: crate::dataflow::FunctionEffects,
        /// Call records in scope that resolved to no analyzed
        /// function (external callees, dynamic dispatch).
        unresolved_calls: usize,
        /// Call records whose callee matched more than one analyzed
        /// function — they contributed to no summary.
        ambiguous_calls: usize,
        provenance: Provenance,
    },
    /// A call-graph edge: one call site and its resolution.
    CallEdge {
        /// Caller entity id (`function:{file}::{fn}` or
        /// `function:{file}::{Type}::{method}`; canonical form per
        /// `core::entity`).
        caller: String,
        /// Callee as written at the call site.
        callee_text: String,
        /// Resolved callee entity id, if any.
        callee: Option<String>,
        /// Call-site position (zero-based row/col).
        row: usize,
        col: usize,
        provenance: Provenance,
    },
    /// A low-confidence target candidate for an unresolved call edge
    /// (roadmap 2A/A4, 2E/E2): a same-named function entity that might
    /// be the call's target. Candidates are name-match hints recorded
    /// by `CallGraph::attach_unresolved_candidates`, never resolutions.
    CallCandidate {
        /// Caller entity id (same form as `call_edge.caller`).
        caller: String,
        /// Callee as written at the call site.
        callee_text: String,
        /// Candidate target entity id.
        candidate: String,
        /// Call-site position (zero-based row/col).
        row: usize,
        col: usize,
        provenance: Provenance,
    },
    /// A declared language or toolchain version (roadmap 2.7).
    LanguageVersion {
        /// Language or tool name (e.g., `rust`, `python`, `go`).
        name: String,
        /// Declared version requirement as written.
        version: String,
        /// What the version constrains: `language` or `toolchain`.
        kind: String,
        /// File the declaration was found in.
        source_file: String,
        provenance: Provenance,
    },
    /// A dependency version detected in a lockfile or requirements
    /// file (roadmap 2B/B3). Records versions and provenance only —
    /// not a resolved dependency graph.
    DependencyVersion {
        /// Package or module name.
        name: String,
        /// Version or version spec as written in the file.
        version: String,
        /// Ecosystem: `cargo`, `npm`, `python`, or `go`.
        ecosystem: String,
        /// Lockfile/requirements file the record came from.
        source_file: String,
        provenance: Provenance,
    },
    /// A language-capability verdict: whether a version-gated feature
    /// is available under a detected version declaration (audit F3,
    /// `core::capabilities`). `availability` is `available`,
    /// `unavailable`, or `unknown` — ranges and non-version
    /// declarations never guess.
    LanguageCapability {
        /// Language name matching `versions` detection (`rust`, ...).
        language: String,
        /// KB feature id (kebab-case, e.g. `let-else`).
        feature: String,
        /// Minimum version providing the feature.
        since: String,
        /// `available` | `unavailable` | `unknown`.
        availability: String,
        /// File the version declaration was found in.
        source_file: String,
        provenance: Provenance,
    },
    /// A concept classification result for one entity.
    ConceptClassification {
        /// Concept name (e.g., "data-transformer").
        concept: String,
        concept_version: u32,
        entity_kind: String,
        entity_id: String,
        entity_name: String,
        /// "match" | "candidate" | "rejected".
        verdict: String,
        /// JSON-encoded evidence detail (supporting, counterevidence,
        /// absent evidence, alternatives).
        evidence: String,
        provenance: Provenance,
    },
    /// A human confirmation or override of a concept classification
    /// (planning 2F/F5). Stored as a separate fact family — never mixed
    /// with inferred `concept_classification` facts — with user-input
    /// provenance so consumers can distinguish asserted verdicts from
    /// inferred ones.
    ConceptOverride {
        /// Concept name the verdict applies to.
        concept: String,
        /// Canonical entity id the verdict applies to.
        entity_id: String,
        /// User-asserted verdict: "match" | "candidate" | "rejected".
        verdict: String,
        /// Optional free-text rationale.
        note: Option<String>,
        provenance: Provenance,
    },
    /// A structured diagnostic (roadmap 2E/E3): parse errors, missing
    /// tokens, unsupported constructs, analysis findings, or explicit
    /// unknowns. The payload is a serialized
    /// [`crate::diagnostics::Diagnostic`].
    Diagnostic {
        /// The structured diagnostic.
        diagnostic: crate::diagnostics::Diagnostic,
        provenance: Provenance,
    },
}

impl Fact {
    /// The fact's provenance/evidence envelope (every variant carries
    /// one).
    pub fn provenance(&self) -> &Provenance {
        match self {
            Fact::File { provenance, .. }
            | Fact::Symbol { provenance, .. }
            | Fact::SemanticEntity { provenance, .. }
            | Fact::Import { provenance, .. }
            | Fact::Reference { provenance, .. }
            | Fact::Comment { provenance, .. }
            | Fact::SymbolAttribute { provenance, .. }
            | Fact::SymbolVisibility { provenance, .. }
            | Fact::BuildTarget { provenance, .. }
            | Fact::BuildProject { provenance, .. }
            | Fact::CanonicalTarget { provenance, .. }
            | Fact::BuildEdge { provenance, .. }
            | Fact::PackageDependency { provenance, .. }
            | Fact::BuildUnit { provenance, .. }
            | Fact::BuildCommand { provenance, .. }
            | Fact::VariantSourceFact { provenance, .. }
            | Fact::GeneratedArtifact { provenance, .. }
            | Fact::ReachingDefinition { provenance, .. }
            | Fact::Liveness { provenance, .. }
            | Fact::UseDefChain { provenance, .. }
            | Fact::AvailableVariables { provenance, .. }
            | Fact::AvailableDefinitions { provenance, .. }
            | Fact::DeadStore { provenance, .. }
            | Fact::UnusedVariable { provenance, .. }
            | Fact::UnreachableBlock { provenance, .. }
            | Fact::DeadBranch { provenance, .. }
            | Fact::ConstantPropagation { provenance, .. }
            | Fact::IntervalBound { provenance, .. }
            | Fact::TripCount { provenance, .. }
            | Fact::ErrorPath { provenance, .. }
            | Fact::TaintedUse { provenance, .. }
            | Fact::NullUse { provenance, .. }
            | Fact::NoneUse { provenance, .. }
            | Fact::ErrUse { provenance, .. }
            | Fact::UninitializedUse { provenance, .. }
            | Fact::AvailableExpressions { provenance, .. }
            | Fact::FunctionSummary { provenance, .. }
            | Fact::FunctionEffects { provenance, .. }
            | Fact::CallEdge { provenance, .. }
            | Fact::CallCandidate { provenance, .. }
            | Fact::LanguageVersion { provenance, .. }
            | Fact::DependencyVersion { provenance, .. }
            | Fact::LanguageCapability { provenance, .. }
            | Fact::ConceptClassification { provenance, .. }
            | Fact::ConceptOverride { provenance, .. }
            | Fact::Diagnostic { provenance, .. } => provenance,
        }
    }
}

/// An entity reachable through call edges, with its minimum hop
/// depth (roadmap 2E/E5 graph projections).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReachableEntity {
    /// Reachable entity id as stored in the call-edge endpoint column.
    pub entity: String,
    /// Minimum number of call-edge hops from the query entity.
    pub depth: usize,
}

/// One row of [`FactStore::query_index_rows_for_types`]: the normalized
/// index columns plus the stored variant, without the `data` payload.
#[derive(Debug, Clone)]
pub struct FactIndexRow {
    /// Fact family name (`dead_store`, `symbol`, …).
    pub fact_type: String,
    /// Normalized `function` column (`NULL` → `None`).
    pub function: Option<String>,
    /// Provenance source path as stored.
    pub source: String,
    /// Stored canonical variant string (`None` for pre-variant rows).
    pub variant: Option<String>,
}

/// Keyset cursor for [`FactStore::search_keyset_page`] — the
/// `(rank, id)` position of the last returned row in the deterministic
/// `ORDER BY rank, id` ordering. `rank` is the FTS5 bm25 score
/// (deterministic for a fixed query and index state).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SearchCursor {
    /// FTS5 rank of the last returned row.
    pub rank: f64,
    /// Fact rowid of the last returned row.
    pub id: i64,
}

/// Keyset cursor for [`FactStore::reachable_keyset_page`] and
/// [`FactStore::reachable_build_keyset_page`] — the `(depth, entity)`
/// position of the last returned row in the deterministic
/// `ORDER BY depth, entity` ordering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReachCursor {
    /// Depth of the last returned row.
    pub depth: usize,
    /// Entity id of the last returned row.
    pub entity: String,
}

/// Filters for [`FactStore::query_exported`] (roadmap 2E storage/query:
/// structured fact queries without reparsing source).
///
/// All fields are optional and combine with AND semantics. Results are
/// returned as [`ExportedFact`] rows — verbatim payloads — so queries
/// work for fact types this build cannot deserialize.
#[derive(Debug, Clone, Default)]
pub struct FactQuery {
    /// Restrict to one fact type (e.g., `call_edge`).
    pub fact_type: Option<String>,
    /// Restrict to facts produced by this producer.
    pub producer: Option<String>,
    /// Restrict to analysis facts whose normalized `function` column
    /// equals this value.
    pub function: Option<String>,
    /// Restrict to named-entity facts (`symbol`, `build_target`,
    /// `build_project`, `package_dependency`, `language_version`,
    /// `dependency_version`, `language_capability`) whose normalized
    /// `name` column equals this value (roadmap 2.3).
    pub name: Option<String>,
    /// Restrict to `concept_classification`/`concept_override` facts
    /// whose normalized `concept` column equals this value.
    pub concept: Option<String>,
    /// Restrict to `import` facts whose normalized `module` column
    /// equals this value (roadmap 2.3).
    pub module: Option<String>,
    /// Restrict to `dependency_version` facts whose normalized
    /// `ecosystem` column equals this value (roadmap 2.3).
    pub ecosystem: Option<String>,
    /// Restrict to `diagnostic` facts whose normalized `diag_kind`
    /// column equals this value (roadmap 2.3).
    pub diag_kind: Option<String>,
    /// Restrict to `call_edge` rows whose normalized `caller` column
    /// equals this canonical entity id (exact match — capability X40
    /// evidence bundles resolve entities before querying).
    pub caller: Option<String>,
    /// Restrict to `call_edge` rows whose normalized `callee` column
    /// equals this canonical entity id.
    pub callee: Option<String>,
    /// Restrict to facts extracted under this variant (canonical
    /// matching: untagged rows match only the agnostic variant).
    pub variant: Option<Variant>,
    /// Restrict to facts whose provenance `source` equals this path or
    /// lies beneath it as a directory prefix.
    pub source_prefix: Option<String>,
    /// Maximum number of rows returned (insertion order).
    pub limit: Option<usize>,
    /// Keyset cursor (roadmap 2G): only rows with `id > after_id`.
    /// `None` starts from the beginning.
    pub after_id: Option<i64>,
}

/// An [`ExportedFact`] paired with its insertion id (the keyset
/// cursor unit for [`FactStore::query_page_rows`]).
pub type IdTaggedFact = (ExportedFact, i64);

/// A fact row exported for portability (roadmap 2.6).
///
/// Unlike [`Fact`], this preserves the stored JSON payload verbatim, so
/// export/import is lossless even for fact types this build does not know
/// how to deserialize.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedFact {
    /// Fact type discriminator (e.g., `symbol`, `call_edge`).
    pub fact_type: String,
    /// JSON-encoded fact payload, exactly as stored.
    pub data: String,
    /// Canonical variant string the fact was extracted under
    /// (`"{}"` for variant-agnostic). `None` on legacy exports.
    pub variant: Option<String>,
    /// Schema version of the fact family the payload conforms to.
    /// `None` on exports predating schema versioning; treated as
    /// [`FACT_SCHEMA_VERSION`] on import.
    pub schema_version: Option<u32>,
    pub provenance: Provenance,
}

/// Extract the normalized caller/callee endpoint columns from a
/// parsed `call_edge` fact payload. Returns `(None, None)` for
/// payloads lacking the fields.
fn call_edge_columns_value(value: &serde_json::Value) -> (Option<String>, Option<String>) {
    let caller = value["caller"].as_str().map(str::to_string);
    let callee = value["callee"].as_str().map(str::to_string);
    (caller, callee)
}

/// `call_edge_columns` for raw JSON text; `(None, None)` when the
/// payload does not parse.
fn call_edge_columns(data: &str) -> (Option<String>, Option<String>) {
    match serde_json::from_str(data) {
        Ok(v) => call_edge_columns_value(&v),
        Err(_) => (None, None),
    }
}

/// Serialize a canonical build-model value (target/edge/package)
/// flat, injecting the owning `project` id as an extra key.
/// Deserialization reads the typed value and ignores `project`.
fn canonical_payload<T: Serialize>(project: &str, value: &T) -> String {
    let mut v = serde_json::to_value(value).unwrap_or(serde_json::Value::Null);
    if let Some(obj) = v.as_object_mut() {
        obj.insert("project".to_string(), serde_json::json!(project));
    }
    v.to_string()
}

/// Extract the normalized `function` column from a fact's JSON
/// payload. Analysis facts (`reaching_definition`, `liveness`,
/// `use_def_chain`, `available_variables`, `available_definitions`,
/// `dead_store`, `constant_propagation`) all serialize a `function`
/// field naming the analyzed function entity; other fact types return
/// `None`.
fn function_column_value(value: &serde_json::Value) -> Option<String> {
    value["function"].as_str().map(str::to_string)
}

fn function_column(data: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(data).ok()?;
    function_column_value(&value)
}

/// Normalized lookup columns extracted from a fact's JSON payload
/// (roadmap 2.3). `name` is populated for named entity facts
/// (`symbol`, `build_target`, `language_version`, `dependency_version`);
/// `concept` for `concept_classification`/`concept_override` facts;
/// `module` for `import` facts; `ecosystem` for `dependency_version`
/// facts; and `diag_kind` for `diagnostic` facts. Fields are `None`
/// for other types and malformed payloads.
#[derive(Debug, Default)]
struct IndexColumns {
    name: Option<String>,
    concept: Option<String>,
    module: Option<String>,
    ecosystem: Option<String>,
    diag_kind: Option<String>,
}

fn index_columns_value(fact_type: &str, value: &serde_json::Value) -> IndexColumns {
    let str_field = |key: &str| value[key].as_str().map(str::to_string);
    let name = match fact_type {
        // `reference` facts carry the referent in `text`, not `name`.
        "reference" => str_field("text"),
        "symbol"
        | "build_target"
        | "build_project"
        | "build_unit"
        | "package_dependency"
        | "language_version"
        | "dependency_version"
        | "language_capability" => str_field("name"),
        _ => None,
    };
    let concept = if matches!(fact_type, "concept_classification" | "concept_override") {
        str_field("concept")
    } else {
        None
    };
    let module = if fact_type == "import" {
        str_field("module")
    } else {
        None
    };
    let ecosystem = if fact_type == "dependency_version" {
        str_field("ecosystem")
    } else {
        None
    };
    let diag_kind = if fact_type == "diagnostic" {
        str_field("kind")
    } else {
        None
    };
    IndexColumns {
        name,
        concept,
        module,
        ecosystem,
        diag_kind,
    }
}

/// `index_columns` for raw JSON text; all-`None` when the payload does
/// not parse.
fn index_columns(fact_type: &str, data: &str) -> IndexColumns {
    match serde_json::from_str(data) {
        Ok(v) => index_columns_value(fact_type, &v),
        Err(_) => IndexColumns::default(),
    }
}

/// Fact types whose payloads cannot populate any normalized index
/// column (caller/callee, function, name, concept, module, ecosystem,
/// diag_kind). Inserts of these types skip the JSON re-parse used to
/// derive columns. Keep in sync with the column extractors above: a
/// type belongs here only when none of its payload fields are read.
fn skips_index_parse(fact_type: &str) -> bool {
    matches!(
        fact_type,
        "file"
            | "semantic_entity"
            | "comment"
            | "symbol_attribute"
            | "symbol_visibility"
            | "build_edge"
            | "build_command"
            | "variant_source"
            | "generated_artifact"
            | "call_candidate"
    )
}

/// All normalized index columns for one fact payload, derived from a
/// single JSON parse instead of the three separate parses
/// `call_edge_columns`/`function_column`/`index_columns` each performed.
/// Returns `(caller, callee, function, index_columns)`.
fn fact_index_columns(
    fact_type: &str,
    data: &str,
) -> (Option<String>, Option<String>, Option<String>, IndexColumns) {
    if skips_index_parse(fact_type) {
        return (None, None, None, IndexColumns::default());
    }
    let value: serde_json::Value = match serde_json::from_str(data) {
        Ok(v) => v,
        Err(_) => return (None, None, None, IndexColumns::default()),
    };
    let (caller, callee) = if fact_type == "call_edge" {
        call_edge_columns_value(&value)
    } else {
        (None, None)
    };
    (
        caller,
        callee,
        function_column_value(&value),
        index_columns_value(fact_type, &value),
    )
}

/// Column names of the `facts` table.
fn fact_columns(conn: &Connection) -> SqliteResult<Vec<String>> {
    conn.prepare("PRAGMA table_info(facts)")?
        .query_map([], |row| row.get(1))?
        .collect()
}

/// Add `column` to `facts` when missing. Migration steps use this so
/// they stay idempotent for databases that predate `user_version`
/// tracking (they report version 0 and re-run every step).
fn add_column_if_missing(conn: &Connection, column: &str, decl: &str) -> SqliteResult<()> {
    if !fact_columns(conn)?.iter().any(|c| c == column) {
        conn.execute(&format!("ALTER TABLE facts ADD COLUMN {column} {decl}"), [])?;
    }
    Ok(())
}

/// Ordered schema migrations (planning 2E/E1). `PRAGMA user_version`
/// records how many steps have been applied; databases created before
/// version tracking report 0 and re-run every step, so each migration
/// must be idempotent. Append new steps at the end — never reorder or
/// edit applied ones.
type Migration = fn(&Connection) -> SqliteResult<()>;

const MIGRATIONS: &[Migration] = &[
    add_variant_column,
    add_evidence_envelope_columns,
    add_call_edge_endpoint_columns,
    add_function_column,
    create_search_fts,
    add_name_concept_columns,
    add_lookup_columns,
];

/// Migrate stores created before the variant column existed.
fn add_variant_column(conn: &Connection) -> SqliteResult<()> {
    add_column_if_missing(conn, "variant", "TEXT")
}

/// Migrate stores created before the evidence-envelope columns
/// (planning 2A / integration-contracts §2–3) existed. All are additive
/// and nullable/defaulted so old rows read back with "unspecified"
/// provenance.
fn add_evidence_envelope_columns(conn: &Connection) -> SqliteResult<()> {
    for (column, decl) in [
        ("certainty", "TEXT"),
        ("producer_version", "TEXT"),
        ("revision", "TEXT"),
        ("source_kind", "TEXT"),
        ("derived_from", "TEXT"),
        ("schema_version", "INTEGER NOT NULL DEFAULT 1"),
    ] {
        add_column_if_missing(conn, column, decl)?;
    }
    Ok(())
}

/// Migrate stores created before the call-edge endpoint columns
/// existed, then backfill them from the JSON payloads.
fn add_call_edge_endpoint_columns(conn: &Connection) -> SqliteResult<()> {
    let columns = fact_columns(conn)?;
    if columns.iter().any(|c| c == "caller") {
        return Ok(());
    }
    conn.execute("ALTER TABLE facts ADD COLUMN caller TEXT", [])?;
    conn.execute("ALTER TABLE facts ADD COLUMN callee TEXT", [])?;
    let mut stmt = conn.prepare("SELECT id, data FROM facts WHERE fact_type = 'call_edge'")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<SqliteResult<Vec<_>>>()?;
    for (id, data) in rows {
        let (caller, callee) = call_edge_columns(&data);
        conn.execute(
            "UPDATE facts SET caller = ?2, callee = ?3 WHERE id = ?1",
            params![id, caller, callee],
        )?;
    }
    Ok(())
}

/// Migrate stores created before the function column existed, then
/// backfill it from the JSON payloads of analysis facts.
fn add_function_column(conn: &Connection) -> SqliteResult<()> {
    let columns = fact_columns(conn)?;
    if columns.iter().any(|c| c == "function") {
        return Ok(());
    }
    conn.execute("ALTER TABLE facts ADD COLUMN function TEXT", [])?;
    let mut stmt = conn.prepare("SELECT id, data FROM facts")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<SqliteResult<Vec<_>>>()?;
    for (id, data) in rows {
        if let Some(function) = function_column(&data) {
            conn.execute(
                "UPDATE facts SET function = ?2 WHERE id = ?1",
                params![id, function],
            )?;
        }
    }
    Ok(())
}

/// Migrate stores created before the `name`/`concept` index columns
/// existed, then backfill them from the JSON payloads (roadmap 2.3:
/// named-entity and concept-classification lookups).
fn add_name_concept_columns(conn: &Connection) -> SqliteResult<()> {
    let columns = fact_columns(conn)?;
    if columns.iter().any(|c| c == "name") {
        return Ok(());
    }
    conn.execute("ALTER TABLE facts ADD COLUMN name TEXT", [])?;
    conn.execute("ALTER TABLE facts ADD COLUMN concept TEXT", [])?;
    let mut stmt = conn.prepare("SELECT id, fact_type, data FROM facts")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<SqliteResult<Vec<_>>>()?;
    for (id, fact_type, data) in rows {
        let cols = index_columns(&fact_type, &data);
        conn.execute(
            "UPDATE facts SET name = ?2, concept = ?3 WHERE id = ?1",
            params![id, cols.name, cols.concept],
        )?;
    }
    Ok(())
}

/// Migrate stores created before the `module`/`ecosystem`/`diag_kind`
/// lookup columns existed (roadmap 2.3: import-module, dependency
/// ecosystem, and diagnostic-kind queries), then backfill them — and
/// `name` for the fact families that gained name indexing
/// (`build_target`, `language_version`, `dependency_version`) — from
/// the JSON payloads.
fn add_lookup_columns(conn: &Connection) -> SqliteResult<()> {
    for column in ["module", "ecosystem", "diag_kind"] {
        add_column_if_missing(conn, column, "TEXT")?;
    }
    let mut stmt = conn.prepare("SELECT id, fact_type, data FROM facts")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<SqliteResult<Vec<_>>>()?;
    for (id, fact_type, data) in rows {
        let cols = index_columns(&fact_type, &data);
        // `name` fills only NULLs so symbol rows keep their value and
        // the migration stays idempotent on re-run.
        conn.execute(
            "UPDATE facts SET module = ?2, ecosystem = ?3, diag_kind = ?4, name = COALESCE(name, ?5) WHERE id = ?1",
            params![id, cols.module, cols.ecosystem, cols.diag_kind, cols.name],
        )?;
    }
    Ok(())
}

/// Create the FTS5 search index (roadmap 2E/E4). The index is a flat
/// `(rowid = facts.id, text)` table reconciled lazily by
/// [`FactStore::sync_search_index`]; external-content FTS5 is avoided
/// so deletes and backfills stay simple.
fn create_search_fts(conn: &Connection) -> SqliteResult<()> {
    conn.execute(
        "CREATE VIRTUAL TABLE IF NOT EXISTS search_fts USING fts5(text)",
        [],
    )
    .map(|_| ())
}

/// The fact store.
pub struct FactStore {
    conn: Connection,
}

impl FactStore {
    /// Open or create a fact store at the given path.
    pub fn open(path: &Path) -> SqliteResult<Self> {
        let conn = Connection::open(path)?;
        // Derived-facts store pragmas (decision:
        // docs/decisions/fact-store-pragmas.md): WAL lets readers
        // proceed during write transactions and `synchronous=NORMAL`
        // drops the per-commit fsync — safe because every fact family
        // is reproducible by re-running its producer. Best-effort:
        // read-only filesystems or `:memory:` connections keep the
        // defaults.
        let _ = conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;",
        );
        let store = FactStore { conn };
        store.init_schema()?;
        Ok(store)
    }

    /// Initialize the database schema.
    fn init_schema(&self) -> SqliteResult<()> {
        self.conn.execute(
            "CREATE TABLE IF NOT EXISTS facts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                fact_type TEXT NOT NULL,
                data TEXT NOT NULL,
                source TEXT NOT NULL,
                producer TEXT NOT NULL,
                configuration TEXT,
                assumptions TEXT,
                variant TEXT,
                certainty TEXT,
                producer_version TEXT,
                revision TEXT,
                source_kind TEXT,
                derived_from TEXT,
                schema_version INTEGER NOT NULL DEFAULT 1,
                caller TEXT,
                callee TEXT,
                function TEXT,
                name TEXT,
                concept TEXT,
                module TEXT,
                ecosystem TEXT,
                diag_kind TEXT,
                created_at INTEGER NOT NULL
            )",
            [],
        )?;
        self.run_migrations()?;
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_fact_type ON facts(fact_type)",
            [],
        )?;
        self.conn
            .execute("CREATE INDEX IF NOT EXISTS idx_source ON facts(source)", [])?;
        // Composite index backing delete_for_source's producer+source
        // invalidation deletes (roadmap 2.3).
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_producer_source ON facts(producer, source)",
            [],
        )?;
        self.conn
            .execute("CREATE INDEX IF NOT EXISTS idx_caller ON facts(caller)", [])?;
        self.conn
            .execute("CREATE INDEX IF NOT EXISTS idx_callee ON facts(callee)", [])?;
        // Backs per-function analysis-fact lookups
        // (FactStore::facts_for_function; roadmap 2.3).
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_function ON facts(function)",
            [],
        )?;
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_producer ON facts(producer)",
            [],
        )?;
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_configuration ON facts(configuration)",
            [],
        )?;
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_created_at ON facts(created_at)",
            [],
        )?;
        // Backs variant-filtered queries (query_by_type_for_variant /
        // query_by_type_for_configuration) as variant cardinality grows
        // (roadmap 2.3; variant-dimension decision's noted next step).
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_variant ON facts(variant)",
            [],
        )?;
        // Backs named-entity and concept-classification lookups
        // (FactQuery::name / FactQuery::concept; roadmap 2.3).
        self.conn
            .execute("CREATE INDEX IF NOT EXISTS idx_name ON facts(name)", [])?;
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_concept ON facts(concept)",
            [],
        )?;
        // Backs import-module, dependency-ecosystem, and
        // diagnostic-kind lookups (FactQuery::module/::ecosystem/
        // ::diag_kind; roadmap 2.3).
        self.conn
            .execute("CREATE INDEX IF NOT EXISTS idx_module ON facts(module)", [])?;
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_ecosystem ON facts(ecosystem)",
            [],
        )?;
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_diag_kind ON facts(diag_kind)",
            [],
        )?;
        // Per-file input digests for incremental reruns (roadmap 4.1
        // B8): bookkeeping, not facts — never exported or queried as
        // fact rows. `scope` namespaces the digest scheme (e.g.
        // `dataflow.analyze`); `source` is the fact `source` string;
        // `digest` covers every input that can change the facts a run
        // stores for that source. No variant column: fact replacement
        // is variant-agnostic (`delete_for_source` clears every
        // variant), so one digest slot per source is the correct
        // granularity — the digest value itself folds the variant.
        self.conn.execute(
            "CREATE TABLE IF NOT EXISTS input_digests (
                scope TEXT NOT NULL,
                source TEXT NOT NULL,
                digest TEXT NOT NULL,
                PRIMARY KEY (scope, source)
            )",
            [],
        )?;
        Ok(())
    }

    /// Apply pending schema migrations and record the schema version in
    /// `PRAGMA user_version`. Databases that predate version tracking
    /// report 0 and re-run every step; each [`MIGRATIONS`] entry is
    /// idempotent so this is safe. A database stamped with a newer
    /// version than this build knows is left untouched.
    fn run_migrations(&self) -> SqliteResult<()> {
        let current: u32 = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if current as usize >= MIGRATIONS.len() {
            return Ok(());
        }
        for migration in MIGRATIONS.iter().skip(current as usize) {
            migration(&self.conn)?;
        }
        self.conn
            .execute(&format!("PRAGMA user_version = {}", MIGRATIONS.len()), [])?;
        Ok(())
    }

    /// Insert a fact into the store under the agnostic variant.
    pub fn insert(&self, fact: &Fact) -> SqliteResult<i64> {
        self.insert_with_variant(fact, &Variant::agnostic())
    }

    /// Insert a fact into the store tagged with the configuration
    /// [`Variant`] it was extracted under.
    pub fn insert_with_variant(&self, fact: &Fact, variant: &Variant) -> SqliteResult<i64> {
        let (fact_type, data, provenance) = match fact {
            Fact::File {
                path,
                language,
                provenance,
            } => (
                "file",
                serde_json::json!({ "path": path, "language": language }).to_string(),
                provenance,
            ),
            Fact::Symbol {
                id,
                name,
                kind,
                file_path,
                provenance,
            } => (
                "symbol",
                serde_json::json!({
                    "id": id,
                    "name": name,
                    "kind": kind,
                    "file_path": file_path
                })
                .to_string(),
                provenance,
            ),
            Fact::SemanticEntity {
                entity_id,
                language,
                symbol_count,
                import_count,
                call_count,
                provenance,
            } => (
                "semantic_entity",
                serde_json::json!({
                    "entity_id": entity_id,
                    "language": language,
                    "symbol_count": symbol_count,
                    "import_count": import_count,
                    "call_count": call_count
                })
                .to_string(),
                provenance,
            ),
            Fact::Import {
                file_path,
                module,
                alias,
                names,
                level,
                wildcard,
                row,
                col,
                provenance,
            } => (
                "import",
                serde_json::json!({
                    "file_path": file_path,
                    "module": module,
                    "alias": alias,
                    "names": names,
                    "level": level,
                    "wildcard": wildcard,
                    "position": { "row": row, "col": col }
                })
                .to_string(),
                provenance,
            ),
            Fact::Reference {
                kind,
                text,
                file_path,
                row,
                col,
                provenance,
            } => (
                "reference",
                serde_json::json!({
                    "kind": kind,
                    "text": text,
                    "file_path": file_path,
                    "position": { "row": row, "col": col }
                })
                .to_string(),
                provenance,
            ),
            Fact::Comment {
                file_path,
                row,
                col,
                text,
                entity,
                provenance,
            } => (
                "comment",
                serde_json::json!({
                    "file_path": file_path,
                    "text": text,
                    "position": { "row": row, "col": col },
                    "entity": entity
                })
                .to_string(),
                provenance,
            ),
            Fact::SymbolAttribute {
                entity_id,
                attributes,
                file_path,
                row,
                col,
                provenance,
            } => (
                "symbol_attribute",
                serde_json::json!({
                    "entity_id": entity_id,
                    "attributes": attributes,
                    "file_path": file_path,
                    "position": { "row": row, "col": col }
                })
                .to_string(),
                provenance,
            ),
            Fact::SymbolVisibility {
                entity_id,
                visibility,
                file_path,
                row,
                col,
                provenance,
            } => (
                "symbol_visibility",
                serde_json::json!({
                    "entity_id": entity_id,
                    "visibility": visibility,
                    "file_path": file_path,
                    "position": { "row": row, "col": col }
                })
                .to_string(),
                provenance,
            ),
            Fact::BuildTarget {
                name,
                makefile,
                provenance,
            } => (
                "build_target",
                serde_json::json!({ "name": name, "makefile": makefile }).to_string(),
                provenance,
            ),
            Fact::BuildProject {
                id,
                kind,
                manifest,
                root,
                name,
                version,
                members,
                targets,
                edges,
                packages,
                commands,
                variants,
                diagnostics,
                provenance,
            } => (
                "build_project",
                serde_json::json!({
                    "id": id,
                    "kind": kind,
                    "manifest": manifest,
                    "root": root,
                    "name": name,
                    "version": version,
                    "members": members,
                    "targets": targets,
                    "edges": edges,
                    "packages": packages,
                    "commands": commands,
                    "variants": variants,
                    "diagnostics": diagnostics
                })
                .to_string(),
                provenance,
            ),
            Fact::CanonicalTarget {
                project,
                target,
                provenance,
            } => (
                "build_target",
                canonical_payload(project, target),
                provenance,
            ),
            Fact::BuildEdge {
                project,
                edge,
                provenance,
            } => ("build_edge", canonical_payload(project, edge), provenance),
            Fact::PackageDependency {
                project,
                package,
                provenance,
            } => (
                "package_dependency",
                canonical_payload(project, package),
                provenance,
            ),
            Fact::BuildUnit {
                project,
                unit,
                provenance,
            } => ("build_unit", canonical_payload(project, unit), provenance),
            Fact::BuildCommand {
                project,
                command,
                provenance,
            } => (
                "build_command",
                canonical_payload(project, command),
                provenance,
            ),
            Fact::VariantSourceFact {
                project,
                source,
                provenance,
            } => (
                "variant_source",
                canonical_payload(project, source),
                provenance,
            ),
            Fact::GeneratedArtifact {
                output_path,
                generator,
                inputs,
                provenance,
            } => (
                "generated_artifact",
                serde_json::json!({
                    "output_path": output_path,
                    "generator": generator,
                    "inputs": inputs
                })
                .to_string(),
                provenance,
            ),
            Fact::ReachingDefinition {
                analysis,
                function,
                variable,
                use_row,
                use_col,
                reaching,
                provenance,
            } => (
                "reaching_definition",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "variable": variable,
                    "use": { "row": use_row, "col": use_col },
                    "reaching": reaching.iter().map(|d| serde_json::json!({
                        "variable": d.variable,
                        "row": d.row,
                        "col": d.col
                    })).collect::<Vec<_>>()
                })
                .to_string(),
                provenance,
            ),
            Fact::Liveness {
                analysis,
                function,
                block,
                live_in,
                live_out,
                stmts,
                provenance,
            } => (
                "liveness",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "block": block,
                    "live_in": live_in,
                    "live_out": live_out,
                    "stmts": stmts
                })
                .to_string(),
                provenance,
            ),
            Fact::UseDefChain {
                analysis,
                function,
                variable,
                def_row,
                def_col,
                uses,
                provenance,
            } => (
                "use_def_chain",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "definition": {
                        "variable": variable,
                        "row": def_row,
                        "col": def_col
                    },
                    "uses": uses.iter().map(|u| serde_json::json!({
                        "variable": u.variable,
                        "row": u.row,
                        "col": u.col
                    })).collect::<Vec<_>>()
                })
                .to_string(),
                provenance,
            ),
            Fact::AvailableVariables {
                analysis,
                function,
                block,
                available_in,
                available_out,
                provenance,
            } => (
                "available_variables",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "block": block,
                    "available_in": available_in,
                    "available_out": available_out
                })
                .to_string(),
                provenance,
            ),
            Fact::AvailableDefinitions {
                analysis,
                function,
                block,
                available_in,
                available_out,
                provenance,
            } => (
                "available_definitions",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "block": block,
                    "available_in": available_in.iter().map(|d| serde_json::json!({
                        "variable": d.variable,
                        "row": d.row,
                        "col": d.col
                    })).collect::<Vec<_>>(),
                    "available_out": available_out.iter().map(|d| serde_json::json!({
                        "variable": d.variable,
                        "row": d.row,
                        "col": d.col
                    })).collect::<Vec<_>>()
                })
                .to_string(),
                provenance,
            ),
            Fact::DeadStore {
                analysis,
                function,
                variable,
                row,
                col,
                provenance,
            } => (
                "dead_store",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "variable": variable,
                    "position": { "row": row, "col": col }
                })
                .to_string(),
                provenance,
            ),
            Fact::UnusedVariable {
                analysis,
                function,
                variable,
                row,
                col,
                provenance,
            } => (
                "unused_variable",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "variable": variable,
                    "position": { "row": row, "col": col }
                })
                .to_string(),
                provenance,
            ),
            Fact::UnreachableBlock {
                analysis,
                function,
                block,
                variables,
                provenance,
            } => (
                "unreachable_block",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "block": block,
                    "variables": variables
                })
                .to_string(),
                provenance,
            ),
            Fact::DeadBranch {
                analysis,
                function,
                from,
                to,
                guard,
                provenance,
            } => (
                "dead_branch",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "from": from,
                    "to": to,
                    "guard": guard
                })
                .to_string(),
                provenance,
            ),
            Fact::ConstantPropagation {
                analysis,
                function,
                variable,
                use_row,
                use_col,
                value,
                provenance,
            } => (
                "constant_propagation",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "variable": variable,
                    "use": { "row": use_row, "col": use_col },
                    "value": value
                })
                .to_string(),
                provenance,
            ),
            Fact::IntervalBound {
                analysis,
                function,
                variable,
                use_row,
                use_col,
                lo,
                hi,
                provenance,
            } => (
                "interval_bound",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "variable": variable,
                    "use": { "row": use_row, "col": use_col },
                    "lo": lo,
                    "hi": hi
                })
                .to_string(),
                provenance,
            ),
            Fact::TripCount {
                function,
                variable,
                row,
                col,
                count,
                exact,
                provenance,
            } => (
                "trip_count",
                serde_json::json!({
                    "function": function,
                    "variable": variable,
                    "pos": { "row": row, "col": col },
                    "count": count,
                    "exact": exact
                })
                .to_string(),
                provenance,
            ),
            Fact::ErrorPath {
                analysis,
                function,
                from,
                to,
                reaches_exit,
                error_only_blocks,
                provenance,
            } => (
                "error_path",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "from": from,
                    "to": to,
                    "reaches_exit": reaches_exit,
                    "error_only_blocks": error_only_blocks
                })
                .to_string(),
                provenance,
            ),
            Fact::TaintedUse {
                analysis,
                function,
                variable,
                use_row,
                use_col,
                sources,
                truncated,
                call_context,
                provenance,
            } => (
                "tainted_use",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "variable": variable,
                    "use": { "row": use_row, "col": use_col },
                    "sources": sources,
                    "truncated": truncated,
                    "call_context": call_context
                })
                .to_string(),
                provenance,
            ),
            Fact::NullUse {
                analysis,
                function,
                variable,
                use_row,
                use_col,
                call_context,
                provenance,
            } => (
                "null_use",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "variable": variable,
                    "use": { "row": use_row, "col": use_col },
                    "call_context": call_context
                })
                .to_string(),
                provenance,
            ),
            Fact::NoneUse {
                analysis,
                function,
                variable,
                use_row,
                use_col,
                call_context,
                provenance,
            } => (
                "none_use",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "variable": variable,
                    "use": { "row": use_row, "col": use_col },
                    "call_context": call_context
                })
                .to_string(),
                provenance,
            ),
            Fact::ErrUse {
                analysis,
                function,
                variable,
                use_row,
                use_col,
                call_context,
                provenance,
            } => (
                "err_use",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "variable": variable,
                    "use": { "row": use_row, "col": use_col },
                    "call_context": call_context
                })
                .to_string(),
                provenance,
            ),
            Fact::UninitializedUse {
                analysis,
                function,
                variable,
                use_row,
                use_col,
                definite,
                provenance,
            } => (
                "uninitialized_use",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "variable": variable,
                    "use": { "row": use_row, "col": use_col },
                    "definite": definite
                })
                .to_string(),
                provenance,
            ),
            Fact::AvailableExpressions {
                analysis,
                function,
                block,
                available_in,
                available_out,
                recomputed,
                expr_uses,
                provenance,
            } => (
                "available_expressions",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "block": block,
                    "available_in": available_in,
                    "available_out": available_out,
                    "recomputed": recomputed,
                    "expr_uses": expr_uses
                })
                .to_string(),
                provenance,
            ),
            Fact::FunctionSummary {
                analysis,
                function,
                summary,
                unresolved_calls,
                ambiguous_calls,
                provenance,
            } => (
                "function_summary",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "params": summary.params,
                    "returns": summary.returns,
                    "call_sites": summary.call_sites,
                    "entity": summary.entity,
                    "unresolved_calls": unresolved_calls,
                    "ambiguous_calls": ambiguous_calls
                })
                .to_string(),
                provenance,
            ),
            Fact::FunctionEffects {
                analysis,
                function,
                effects,
                unresolved_calls,
                ambiguous_calls,
                provenance,
            } => (
                "function_effects",
                serde_json::json!({
                    "analysis": analysis,
                    "function": function,
                    "effects": effects,
                    "unresolved_calls": unresolved_calls,
                    "ambiguous_calls": ambiguous_calls
                })
                .to_string(),
                provenance,
            ),
            Fact::CallEdge {
                caller,
                callee_text,
                callee,
                row,
                col,
                provenance,
            } => (
                "call_edge",
                serde_json::json!({
                    "caller": caller,
                    "callee_text": callee_text,
                    "callee": callee,
                    "position": { "row": row, "col": col }
                })
                .to_string(),
                provenance,
            ),
            Fact::CallCandidate {
                caller,
                callee_text,
                candidate,
                row,
                col,
                provenance,
            } => (
                "call_candidate",
                serde_json::json!({
                    "caller": caller,
                    "callee_text": callee_text,
                    "candidate": candidate,
                    "position": { "row": row, "col": col }
                })
                .to_string(),
                provenance,
            ),
            Fact::LanguageVersion {
                name,
                version,
                kind,
                source_file,
                provenance,
            } => (
                "language_version",
                serde_json::json!({
                    "name": name,
                    "version": version,
                    "kind": kind,
                    "source_file": source_file
                })
                .to_string(),
                provenance,
            ),
            Fact::DependencyVersion {
                name,
                version,
                ecosystem,
                source_file,
                provenance,
            } => (
                "dependency_version",
                serde_json::json!({
                    "name": name,
                    "version": version,
                    "ecosystem": ecosystem,
                    "source_file": source_file
                })
                .to_string(),
                provenance,
            ),
            Fact::LanguageCapability {
                language,
                feature,
                since,
                availability,
                source_file,
                provenance,
            } => (
                "language_capability",
                serde_json::json!({
                    "name": format!("{language}/{feature}"),
                    "language": language,
                    "feature": feature,
                    "since": since,
                    "availability": availability,
                    "source_file": source_file
                })
                .to_string(),
                provenance,
            ),
            Fact::ConceptClassification {
                concept,
                concept_version,
                entity_kind,
                entity_id,
                entity_name,
                verdict,
                evidence,
                provenance,
            } => (
                "concept_classification",
                serde_json::json!({
                    "concept": concept,
                    "concept_version": concept_version,
                    "entity": {
                        "kind": entity_kind,
                        "id": entity_id,
                        "name": entity_name
                    },
                    "verdict": verdict,
                    "evidence": evidence
                })
                .to_string(),
                provenance,
            ),
            Fact::ConceptOverride {
                concept,
                entity_id,
                verdict,
                note,
                provenance,
            } => (
                "concept_override",
                serde_json::json!({
                    "concept": concept,
                    "entity_id": entity_id,
                    "verdict": verdict,
                    "note": note
                })
                .to_string(),
                provenance,
            ),
            Fact::Diagnostic {
                diagnostic,
                provenance,
            } => (
                "diagnostic",
                serde_json::to_string(diagnostic).unwrap_or_default(),
                provenance,
            ),
        };

        let assumptions_json = serde_json::to_string(&provenance.assumptions).unwrap_or_default();
        let variant = variant.to_canonical_string();
        let created_at = jiff::Timestamp::now().as_second();
        let (caller, callee, function, idx) = fact_index_columns(fact_type, &data);
        let derived_from_json = serde_json::to_string(&provenance.derived_from).unwrap_or_default();
        // Stamp the producing strata version when the producer did not
        // supply one (evidence envelope `producer_version`).
        let producer_version = provenance
            .producer_version
            .clone()
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());

        self.conn
            .prepare_cached(
                "INSERT INTO facts (fact_type, data, source, producer, configuration, assumptions, variant, caller, callee, function, name, concept, module, ecosystem, diag_kind, created_at, certainty, producer_version, revision, source_kind, derived_from, schema_version)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)",
            )?
            .execute(params![
                fact_type,
                data,
                provenance.source,
                provenance.producer,
                provenance.configuration,
                assumptions_json,
                variant,
                caller,
                callee,
                function,
                idx.name,
                idx.concept,
                idx.module,
                idx.ecosystem,
                idx.diag_kind,
                created_at,
                provenance.certainty.as_str(),
                producer_version,
                provenance.revision,
                provenance.source_kind.as_ref().map(|k| k.as_str().to_string()),
                derived_from_json,
                Self::fact_schema_version(fact_type),
            ])?;

        let rowid = self.conn.last_insert_rowid();
        // Best-effort FTS5 entry (roadmap 2E/E4): sync_search_index
        // reconciles the index lazily, so an index failure must not
        // fail the fact write.
        let _ = self
            .conn
            .prepare_cached("INSERT INTO search_fts(rowid, text) VALUES (?1, ?2)")
            .and_then(|mut stmt| {
                stmt.execute(params![
                    rowid,
                    search_text(fact_type, &data, &provenance.source, &provenance.producer)
                ])
            });
        Ok(rowid)
    }

    /// Schema version for a fact family.
    ///
    /// All families this build writes currently share
    /// [`FACT_SCHEMA_VERSION`]; per-family bumps land here as payloads
    /// evolve. See the [`FACT_SCHEMA_VERSION`] docs for the migration
    /// contract (`docs/planning/integration-contracts.md` §3).
    pub fn fact_schema_version(_fact_type: &str) -> u32 {
        FACT_SCHEMA_VERSION
    }

    /// Reconcile the FTS5 search index with the facts table
    /// (roadmap 2E/E4): drop entries whose fact row is gone and index
    /// facts that predate the index or whose eager index write was
    /// skipped. Called automatically by [`FactStore::search`].
    fn sync_search_index(&self) -> SqliteResult<()> {
        self.conn.execute(
            "DELETE FROM search_fts WHERE rowid NOT IN (SELECT id FROM facts)",
            [],
        )?;
        let mut stmt = self.conn.prepare(
            "SELECT id, fact_type, source, producer, data FROM facts
             WHERE id NOT IN (SELECT rowid FROM search_fts)",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })?
            .collect::<SqliteResult<Vec<_>>>()?;
        for (id, fact_type, source, producer, data) in rows {
            self.conn.execute(
                "INSERT INTO search_fts(rowid, text) VALUES (?1, ?2)",
                params![id, search_text(&fact_type, &data, &source, &producer)],
            )?;
        }
        Ok(())
    }

    /// Full-text search over all stored facts (roadmap 2E/E4).
    ///
    /// `query` is an FTS5 `MATCH` expression (bare words, phrases,
    /// `AND`/`OR`/`NOT`, prefixes); results are ranked by bm25 and
    /// capped at `limit`. Returns [`ExportedFact`]s so hits on fact
    /// types this build cannot deserialize are still accessible.
    /// The index is reconciled before querying, so results always
    /// reflect the current facts table.
    pub fn search(&self, query: &str, limit: usize) -> SqliteResult<Vec<ExportedFact>> {
        Ok(self.search_page(query, limit, 0)?.0)
    }

    /// [`FactStore::search`] with offset pagination. Ranked FTS5
    /// results cannot use keyset cursors (rank is a computed score,
    /// not a stored column), so the cursor is an opaque offset into
    /// the deterministic `ORDER BY rank, id` ordering — stable for a
    /// fixed index state, may shift as facts are inserted/deleted.
    /// Returns `(page, next_offset)`; `next_offset` is `Some` only
    /// when the page came back full (possibly more results).
    pub fn search_page(
        &self,
        query: &str,
        limit: usize,
        offset: usize,
    ) -> SqliteResult<(Vec<ExportedFact>, Option<usize>)> {
        self.sync_search_index()?;
        match self.search_rows(query, limit, offset) {
            Ok((rows, next)) => Ok((rows, next)),
            Err(e) => {
                // FTS5 query syntax is strict (`a.rs`, stray quotes, etc.
                // are errors). Fall back to a conservative AND of
                // alphanumeric terms so plain-text queries always work.
                let safe = sanitize_fts5_query(query);
                if safe.is_empty() {
                    return Ok((Vec::new(), None));
                }
                self.search_rows(&safe, limit, offset).map_err(|_| e)
            }
        }
    }

    fn search_rows(
        &self,
        query: &str,
        limit: usize,
        offset: usize,
    ) -> SqliteResult<(Vec<ExportedFact>, Option<usize>)> {
        let mut stmt = self.conn.prepare(
            "SELECT f.fact_type, f.data, f.source, f.producer, f.configuration, f.assumptions,
                    f.variant, f.certainty, f.producer_version, f.revision, f.source_kind,
                    f.derived_from, f.schema_version
             FROM facts f
             JOIN search_fts ON search_fts.rowid = f.id
             WHERE search_fts MATCH ?1
             ORDER BY search_fts.rank, f.id
             LIMIT ?2 OFFSET ?3",
        )?;
        let rows = stmt
            .query_map(params![query, limit as i64, offset as i64], |row| {
                let derived_from: Option<String> = row.get(11)?;
                Ok(ExportedFact {
                    fact_type: row.get(0)?,
                    data: row.get(1)?,
                    variant: row.get(6)?,
                    schema_version: row.get(12)?,
                    provenance: Provenance::from_columns(
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        &row.get::<_, String>(5)?,
                        row.get(10)?,
                        row.get(9)?,
                        row.get(7)?,
                        row.get(8)?,
                        derived_from.as_deref(),
                    ),
                })
            })?
            .collect::<SqliteResult<Vec<_>>>()?;
        let next = if rows.len() == limit && limit > 0 {
            Some(offset + rows.len())
        } else {
            None
        };
        Ok((rows, next))
    }

    /// Build the `facts` query for [`FactQuery`]: SELECT includes the
    /// row `id` (column 13) so callers can derive keyset cursors.
    fn exported_sql(query: &FactQuery) -> (String, Vec<Box<dyn rusqlite::ToSql>>) {
        let mut sql = String::from(
            "SELECT fact_type, data, source, producer, configuration, assumptions, variant,
                    certainty, producer_version, revision, source_kind, derived_from, schema_version,
                    id
             FROM facts WHERE 1 = 1",
        );
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(t) = &query.fact_type {
            sql.push_str(" AND fact_type = ?");
            params.push(Box::new(t.clone()));
        }
        if let Some(p) = &query.producer {
            sql.push_str(" AND producer = ?");
            params.push(Box::new(p.clone()));
        }
        if let Some(f) = &query.function {
            sql.push_str(" AND function = ?");
            params.push(Box::new(f.clone()));
        }
        if let Some(n) = &query.name {
            sql.push_str(" AND name = ?");
            params.push(Box::new(n.clone()));
        }
        if let Some(c) = &query.concept {
            sql.push_str(" AND concept = ?");
            params.push(Box::new(c.clone()));
        }
        if let Some(m) = &query.module {
            sql.push_str(" AND module = ?");
            params.push(Box::new(m.clone()));
        }
        if let Some(e) = &query.ecosystem {
            sql.push_str(" AND ecosystem = ?");
            params.push(Box::new(e.clone()));
        }
        if let Some(k) = &query.diag_kind {
            sql.push_str(" AND diag_kind = ?");
            params.push(Box::new(k.clone()));
        }
        if let Some(c) = &query.caller {
            sql.push_str(" AND caller = ?");
            params.push(Box::new(c.clone()));
        }
        if let Some(c) = &query.callee {
            sql.push_str(" AND callee = ?");
            params.push(Box::new(c.clone()));
        }
        if let Some(v) = &query.variant {
            // NULL-variant rows (pre-variant stores) match only the
            // agnostic variant, mirroring query_fact_rows.
            sql.push_str(" AND (variant = ? OR (variant IS NULL AND ? = ?))");
            let canonical = v.to_canonical_string();
            let agnostic = Variant::agnostic().to_canonical_string();
            params.push(Box::new(canonical.clone()));
            params.push(Box::new(canonical));
            params.push(Box::new(agnostic));
        }
        if let Some(prefix) = &query.source_prefix {
            let (source, pattern) = source_scope_params(prefix);
            sql.push_str(" AND (source = ? OR source LIKE ? ESCAPE '\\')");
            params.push(Box::new(source));
            params.push(Box::new(pattern));
        }
        if let Some(after) = query.after_id {
            sql.push_str(" AND id > ?");
            params.push(Box::new(after));
        }
        sql.push_str(" ORDER BY id");
        if let Some(limit) = query.limit {
            sql.push_str(" LIMIT ?");
            params.push(Box::new(limit as i64));
        }
        (sql, params)
    }

    /// Map a `facts` row (as selected by [`Self::exported_sql`], with
    /// `id` in column 13) to an [`ExportedFact`].
    fn exported_from_row(row: &rusqlite::Row<'_>) -> SqliteResult<ExportedFact> {
        let derived_from: Option<String> = row.get(11)?;
        Ok(ExportedFact {
            fact_type: row.get(0)?,
            data: row.get(1)?,
            variant: row.get(6)?,
            schema_version: row.get(12)?,
            provenance: Provenance::from_columns(
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                &row.get::<_, String>(5)?,
                row.get(10)?,
                row.get(9)?,
                row.get(7)?,
                row.get(8)?,
                derived_from.as_deref(),
            ),
        })
    }

    /// Run an [`exported_sql`] query, returning each fact with its row id.
    fn query_exported_rows(&self, query: &FactQuery) -> SqliteResult<Vec<IdTaggedFact>> {
        let (sql, params) = Self::exported_sql(query);
        let param_refs: Vec<&dyn rusqlite::ToSql> = params
            .iter()
            .map(|p| p.as_ref() as &dyn rusqlite::ToSql)
            .collect();
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map(param_refs.as_slice(), |row| {
                Ok((Self::exported_from_row(row)?, row.get::<_, i64>(13)?))
            })?
            .collect::<SqliteResult<Vec<_>>>()?;
        Ok(rows)
    }

    /// Structured fact query (roadmap 2E): returns stored rows as
    /// [`ExportedFact`]s matching every filter in `query`, in insertion
    /// order, capped by `query.limit`.
    ///
    /// Unlike [`FactStore::query_by_type`], this works for fact types
    /// this build cannot deserialize and can filter on producer,
    /// function, source scope, and variant without loading every row.
    /// Variant matching mirrors [`FactStore::query_by_type_for_variant`]:
    /// untagged (pre-variant) rows match only the agnostic variant.
    pub fn query_exported(&self, query: &FactQuery) -> SqliteResult<Vec<ExportedFact>> {
        Ok(self
            .query_exported_rows(query)?
            .into_iter()
            .map(|(f, _)| f)
            .collect())
    }

    /// Query a page of exported facts plus the keyset cursor for the
    /// next page: the last row's insertion id when the page came back
    /// full (`returned == limit`), else `None`. Pass the cursor back as
    /// [`FactQuery::after_id`] (decimal string via `strata facts
    /// --cursor`) to fetch the following page (roadmap 2G).
    pub fn query_page(&self, query: &FactQuery) -> SqliteResult<(Vec<ExportedFact>, Option<i64>)> {
        let (rows, cursor) = self.query_page_rows(query)?;
        Ok((rows.into_iter().map(|(f, _)| f).collect(), cursor))
    }

    /// [`FactStore::query_page`] retaining each row's insertion id.
    /// Callers that filter rows *after* the SQL `LIMIT` was applied
    /// (e.g., view-layer suppression) need the ids to derive a
    /// truncation-safe keyset cursor (AUDIT-CLI-007).
    pub fn query_page_rows(
        &self,
        query: &FactQuery,
    ) -> SqliteResult<(Vec<IdTaggedFact>, Option<i64>)> {
        let rows = self.query_exported_rows(query)?;
        let cursor = match (query.limit, rows.len()) {
            (Some(limit), n) if n == limit && n > 0 => rows.last().map(|(_, id)| *id),
            _ => None,
        };
        Ok((rows, cursor))
    }

    /// Export every stored fact, ordered by insertion id.
    pub fn export_facts(&self) -> SqliteResult<Vec<ExportedFact>> {
        let mut stmt = self.conn.prepare(
            "SELECT fact_type, data, source, producer, configuration, assumptions, variant,
                    certainty, producer_version, revision, source_kind, derived_from, schema_version
             FROM facts ORDER BY id",
        )?;
        let rows = stmt
            .query_map([], |row| {
                let derived_from: Option<String> = row.get(11)?;
                Ok(ExportedFact {
                    fact_type: row.get(0)?,
                    data: row.get(1)?,
                    variant: row.get(6)?,
                    schema_version: row.get(12)?,
                    provenance: Provenance::from_columns(
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        &row.get::<_, String>(5)?,
                        row.get(10)?,
                        row.get(9)?,
                        row.get(7)?,
                        row.get(8)?,
                        derived_from.as_deref(),
                    ),
                })
            })?
            .collect::<SqliteResult<Vec<_>>>()?;
        Ok(rows)
    }

    /// Import exported facts, preserving payloads verbatim. Returns the
    /// number of facts inserted. `created_at` is set to import time.
    pub fn import_facts(&self, facts: &[ExportedFact]) -> SqliteResult<usize> {
        let created_at = jiff::Timestamp::now().as_second();
        let mut count = 0;
        for fact in facts {
            let assumptions_json =
                serde_json::to_string(&fact.provenance.assumptions).unwrap_or_default();
            // Validate and normalize the variant: reject malformed
            // canonical strings rather than storing them verbatim.
            let variant = match &fact.variant {
                Some(s) => Variant::from_canonical_string(s)
                    .map(|v| v.to_canonical_string())
                    .ok_or_else(|| {
                        rusqlite::Error::ToSqlConversionFailure(
                            std::io::Error::new(
                                std::io::ErrorKind::InvalidInput,
                                format!("invalid variant: {s}"),
                            )
                            .into(),
                        )
                    })?,
                None => Variant::agnostic().to_canonical_string(),
            };
            let (caller, callee, function, idx) = fact_index_columns(&fact.fact_type, &fact.data);
            let derived_from_json =
                serde_json::to_string(&fact.provenance.derived_from).unwrap_or_default();
            self.conn.execute(
                "INSERT INTO facts (fact_type, data, source, producer, configuration, assumptions, variant, caller, callee, function, name, concept, module, ecosystem, diag_kind, created_at, certainty, producer_version, revision, source_kind, derived_from, schema_version)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)",
                params![
                    fact.fact_type,
                    fact.data,
                    fact.provenance.source,
                    fact.provenance.producer,
                    fact.provenance.configuration,
                    assumptions_json,
                    variant,
                    caller,
                    callee,
                    function,
                    idx.name,
                    idx.concept,
                    idx.module,
                    idx.ecosystem,
                    idx.diag_kind,
                    created_at,
                    fact.provenance.certainty.as_str(),
                    fact.provenance.producer_version,
                    fact.provenance.revision,
                    fact.provenance
                        .source_kind
                        .as_ref()
                        .map(|k| k.as_str().to_string()),
                    derived_from_json,
                    fact.schema_version.unwrap_or(FACT_SCHEMA_VERSION),
                ],
            )?;
            count += 1;
        }
        Ok(count)
    }

    /// Delete facts produced by `producer` whose `source` equals `source`
    /// or lies beneath it as a directory prefix.
    ///
    /// This is the first slice of incremental invalidation (roadmap 2.3):
    /// rerunning an analysis pass on the same scope replaces its prior
    /// results instead of accumulating duplicates. Matching is exact for
    /// file sources and prefix-based (`source/...`) for directory sources.
    /// Facts from other producers, other sources, and other fact types
    /// are untouched. Returns the number of rows deleted.
    ///
    /// Deletion is not variant-scoped: rerunning a producer on a source
    /// replaces facts stored under every variant for that scope.
    pub fn delete_for_source(&self, producer: &str, source: &str) -> SqliteResult<usize> {
        let (source, pattern) = source_scope_params(source);
        // Keep the FTS5 index in step (roadmap 2E/E4); sync_search_index
        // would also reconcile lazily, but eager cleanup keeps the index
        // small between searches.
        self.conn
            .prepare_cached(
                "DELETE FROM search_fts WHERE rowid IN (
                SELECT id FROM facts
                WHERE producer = ?1 AND (source = ?2 OR source LIKE ?3 ESCAPE '\\'))",
            )?
            .execute(params![producer, source, pattern])?;
        self.conn
            .prepare_cached(
                "DELETE FROM facts
             WHERE producer = ?1
               AND (source = ?2 OR source LIKE ?3 ESCAPE '\\')",
            )?
            .execute(params![producer, source, pattern])
    }

    /// Variant-scoped counterpart of [`FactStore::delete_for_source`]:
    /// deletes only facts whose stored variant equals `variant`'s
    /// canonical string. Rows with no variant tag (stores written
    /// before the variant column existed) match only the agnostic
    /// variant, mirroring [`FactStore::query_by_type_for_variant`].
    ///
    /// Use this for producers that emit facts under a single variant
    /// per run — e.g. `version-detection` stores under the invocation
    /// variant — so rerunning under one variant preserves facts stored
    /// under others. Producers that regenerate every variant a scope
    /// can produce on each run (data-flow analyses, call graphs,
    /// concept classification) must keep [`FactStore::delete_for_source`],
    /// which also clears variant tags the current run no longer
    /// produces.
    pub fn delete_for_source_and_variant(
        &self,
        producer: &str,
        source: &str,
        variant: &Variant,
    ) -> SqliteResult<usize> {
        let (source, pattern) = source_scope_params(source);
        let canonical = variant.to_canonical_string();
        let agnostic = Variant::agnostic().to_canonical_string();
        self.conn
            .prepare_cached(
                "DELETE FROM search_fts WHERE rowid IN (
                SELECT id FROM facts
                WHERE producer = ?1
                  AND (source = ?2 OR source LIKE ?3 ESCAPE '\\')
                  AND (variant = ?4 OR (variant IS NULL AND ?4 = ?5)))",
            )?
            .execute(params![producer, source, pattern, canonical, agnostic])?;
        self.conn
            .prepare_cached(
                "DELETE FROM facts
             WHERE producer = ?1
               AND (source = ?2 OR source LIKE ?3 ESCAPE '\\')
               AND (variant = ?4 OR (variant IS NULL AND ?4 = ?5))",
            )?
            .execute(params![producer, source, pattern, canonical, agnostic])
    }

    /// Run `f` inside a single SQLite transaction on this store's
    /// connection (roadmap 4.1 lossless write batching).
    ///
    /// Every [`FactStore::insert_with_variant`]/[`FactStore::insert`]
    /// and `delete_for_source*` call inside `f` joins the transaction,
    /// collapsing the per-statement autocommits CLI passes emit into
    /// one commit — identical rows, orders of magnitude fewer fsyncs
    /// on write-heavy runs (`strata analyze`, `entities`, `dataflow
    /// --db`, `concepts --db`, `calls --db`).
    ///
    /// The transaction commits whenever `f` returns, including when
    /// `f`'s result reports a partial failure — matching the previous
    /// per-statement autocommit behavior, where earlier successful
    /// writes stayed committed. If `f` panics, the transaction rolls
    /// back on drop. Nested `transact` calls fail with a SQLite
    /// "cannot start a transaction" error, so callers must not wrap
    /// an outer `transact` around code that transacts itself.
    ///
    /// `unchecked_transaction` is used because `FactStore` methods
    /// take `&self`; the store is `!Sync` (it owns a single
    /// `Connection`), so no concurrent use is possible.
    pub fn transact<T>(&self, f: impl FnOnce(&FactStore) -> T) -> SqliteResult<T> {
        let tx = self.conn.unchecked_transaction()?;
        let out = f(self);
        tx.commit()?;
        Ok(out)
    }

    /// All recorded input digests for `scope`, keyed by fact `source`
    /// (roadmap 4.1 B8). Callers compare against freshly computed
    /// digests to skip recomputation; a missing entry always means
    /// "recompute".
    pub fn input_digests(&self, scope: &str) -> SqliteResult<HashMap<String, String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT source, digest FROM input_digests WHERE scope = ?1")?;
        let rows = stmt.query_map(params![scope], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.collect()
    }

    /// Record (or replace) the input digest for `source` under
    /// `scope`. Callers write this only after the run's facts for the
    /// source were stored successfully, so a matching digest later
    /// guarantees the stored facts reflect the digested inputs.
    pub fn put_input_digest(&self, scope: &str, source: &str, digest: &str) -> SqliteResult<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO input_digests (scope, source, digest)
             VALUES (?1, ?2, ?3)",
            params![scope, source, digest],
        )?;
        Ok(())
    }

    /// Drop the input digest for `source` under `scope`. Fact-writing
    /// paths that bypass the digest-tracked run call this so a stale
    /// digest can never justify skipping a file whose facts were
    /// rewritten under different inputs.
    pub fn delete_input_digest(&self, scope: &str, source: &str) -> SqliteResult<()> {
        self.conn.execute(
            "DELETE FROM input_digests WHERE scope = ?1 AND source = ?2",
            params![scope, source],
        )?;
        Ok(())
    }

    /// Drop every input digest under `scope`. Passes whose stored
    /// facts are not keyed by the digest's `source` (e.g. the analyze
    /// callgraph pass, whose whole-pass row is keyed by the analysis
    /// root while `strata calls --db` rewrites the same per-seed fact
    /// rows from any working directory) call this on every
    /// store-backed rewrite so a stale digest can never justify a
    /// skip over rewritten facts.
    pub fn clear_input_digests(&self, scope: &str) -> SqliteResult<()> {
        self.conn
            .execute("DELETE FROM input_digests WHERE scope = ?1", params![scope])?;
        Ok(())
    }

    /// List the distinct fact types present in the store.
    ///
    /// [`FactStore::query_by_type`] can only deserialize fact types this
    /// build knows; use this to discover what is stored and
    /// [`FactStore::export_facts`] to access rows verbatim (including types
    /// written by newer producers).
    pub fn fact_types(&self) -> SqliteResult<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT fact_type FROM facts ORDER BY fact_type")?;
        let types = stmt
            .query_map([], |row| row.get(0))?
            .collect::<SqliteResult<Vec<String>>>()?;
        Ok(types)
    }

    /// Query facts by type, regardless of the variant they were extracted
    /// under.
    ///
    /// Returns an error for fact types this build does not know how to
    /// deserialize; use [`FactStore::fact_types`] to discover stored types
    /// and [`FactStore::export_facts`] for verbatim access.
    pub fn query_by_type(&self, fact_type: &str) -> SqliteResult<Vec<Fact>> {
        self.query_by_type_and_function(fact_type, None)
    }

    /// [`FactStore::query_by_type`] with an optional `function` filter
    /// pushed into SQL on the normalized `function` column
    /// (`idx_function`). The column is populated from the same payload
    /// field callers read post-deserialization, so filtering in SQL is
    /// equivalent to filtering the deserialized facts — it only avoids
    /// deserializing rows that would be discarded.
    pub fn query_by_type_and_function(
        &self,
        fact_type: &str,
        function: Option<&str>,
    ) -> SqliteResult<Vec<Fact>> {
        self.query_facts(fact_type, None, function)
    }

    /// Query facts of a type across all variants, returning each fact
    /// paired with its stored canonical variant string (`None` for rows
    /// written before the variant column existed — treat as agnostic).
    ///
    /// Unlike [`FactStore::query_by_type`], the variant tag is preserved
    /// so callers can do variant-differential analysis (capability X6).
    pub fn query_by_type_with_variants(
        &self,
        fact_type: &str,
    ) -> SqliteResult<Vec<(Fact, Option<String>)>> {
        self.query_by_type_with_variants_and_function(fact_type, None)
    }

    /// [`FactStore::query_by_type_with_variants`] with an optional
    /// `function` filter pushed into SQL (see
    /// [`FactStore::query_by_type_and_function`]).
    pub fn query_by_type_with_variants_and_function(
        &self,
        fact_type: &str,
        function: Option<&str>,
    ) -> SqliteResult<Vec<(Fact, Option<String>)>> {
        let rows = self.query_fact_rows(fact_type, None, function)?;
        rows.into_iter()
            .map(|(data, provenance, variant)| {
                Self::deserialize_fact(fact_type, &data, provenance)
                    .map(|fact| (fact, variant))
                    .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))
            })
            .collect()
    }

    /// Query facts of a type extracted under the given [`Variant`].
    ///
    /// Matching is by canonical variant string. Facts stored before the
    /// variant column existed have no variant tag and match only
    /// [`Variant::agnostic`]; callers wanting all rows should use
    /// [`FactStore::query_by_type`].
    pub fn query_by_type_for_variant(
        &self,
        fact_type: &str,
        variant: &Variant,
    ) -> SqliteResult<Vec<Fact>> {
        self.query_facts(fact_type, Some(&variant.to_canonical_string()), None)
    }

    /// Query facts of a type whose variant constraints are satisfied by
    /// `configuration`.
    ///
    /// A fact tagged `V` is returned when `V.allows(configuration)` — every
    /// platform/build-type constraint matches exactly, and every required
    /// feature/version is present in `configuration`. Facts stored before
    /// the variant column existed are treated as agnostic and match every
    /// configuration. Unlike [`FactStore::query_by_type_for_variant`], this
    /// is constraint satisfaction rather than canonical-string equality.
    pub fn query_by_type_for_configuration(
        &self,
        fact_type: &str,
        configuration: &Variant,
    ) -> SqliteResult<Vec<Fact>> {
        let rows = self.query_fact_rows(fact_type, None, None)?;
        let mut facts = Vec::new();
        for (data, provenance, stored_variant) in rows {
            let fact_variant = match stored_variant.as_deref() {
                Some(s) => Variant::from_canonical_string(s).ok_or_else(|| {
                    rusqlite::Error::ToSqlConversionFailure(
                        std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!("invalid stored variant: {s}"),
                        )
                        .into(),
                    )
                })?,
                None => Variant::agnostic(),
            };
            if fact_variant.allows(configuration) {
                facts.push(
                    Self::deserialize_fact(fact_type, &data, provenance)
                        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?,
                );
            }
        }
        Ok(facts)
    }

    /// Lightweight `(fact_type, function, source, variant)` projection
    /// for rows whose `fact_type` is in `fact_types` — for evidence
    /// loaders that need only the normalized index columns and the
    /// stored variant, skipping `data` payload transfer and
    /// deserialization entirely (roadmap 4.1 read-path pushdown).
    /// Callers still apply variant-constraint satisfaction in Rust;
    /// this only avoids fetching payloads they would discard.
    pub fn query_index_rows_for_types(
        &self,
        fact_types: &[&str],
    ) -> SqliteResult<Vec<FactIndexRow>> {
        if fact_types.is_empty() {
            return Ok(Vec::new());
        }
        let placeholders = fact_types.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT fact_type, function, source, variant FROM facts WHERE fact_type IN ({placeholders})"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(fact_types.iter()), |row| {
            Ok(FactIndexRow {
                fact_type: row.get(0)?,
                function: row.get(1)?,
                source: row.get(2)?,
                variant: row.get(3)?,
            })
        })?;
        rows.collect()
    }

    /// Whether any fact of `fact_type` has `needle` as a substring of
    /// its stored JSON payload. `strata eval` expectation matching uses
    /// this instead of exporting every fact and scanning in Rust.
    /// `instr` is a case-sensitive byte-substring test, matching
    /// `str::contains` semantics (`LIKE` would be case-insensitive).
    pub fn has_fact_payload_containing(&self, fact_type: &str, needle: &str) -> SqliteResult<bool> {
        self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM facts WHERE fact_type = ?1 AND instr(data, ?2) > 0)",
            params![fact_type, needle],
            |row| row.get(0),
        )
    }

    /// Bounded transitive traversal over `call_edge` facts
    /// (roadmap 2E/E5): returns entities reachable from `entity`
    /// through call edges, with minimum hop depth.
    ///
    /// `callers = true` walks callee→caller edges (who transitively
    /// calls `entity`); `false` walks caller→callee edges (what
    /// `entity` transitively calls). The seed hop uses the same
    /// exact-or-`::{suffix}` matching as [`FactStore::callers_of`];
    /// deeper hops match stored endpoint ids exactly, so suffix
    /// queries only expand fully when ids are canonical.
    ///
    /// Traversal is bounded: recursion stops at `max_depth` hops and
    /// results are capped at `max_results`. Cycles terminate via
    /// `UNION` dedup plus the depth bound. This is the graph-projection
    /// slice of E5 — common graph views are answered by recursive CTEs
    /// over the facts table rather than a materialized graph store.
    pub fn reachable(
        &self,
        entity: &str,
        callers: bool,
        max_depth: usize,
        max_results: usize,
    ) -> SqliteResult<Vec<ReachableEntity>> {
        Ok(self
            .reachable_page(entity, callers, max_depth, max_results, 0)?
            .0)
    }

    /// [`FactStore::reachable`] with offset pagination over the
    /// deterministic `ORDER BY depth, entity` result ordering. The
    /// cursor is an opaque offset (depth-ordered BFS results cannot
    /// use keyset cursors); `next_offset` is `Some` only when the page
    /// came back full.
    pub fn reachable_page(
        &self,
        entity: &str,
        callers: bool,
        max_depth: usize,
        max_results: usize,
        offset: usize,
    ) -> SqliteResult<(Vec<ReachableEntity>, Option<usize>)> {
        // (seed_column, next_column): for callers we start at edges
        // whose callee matches, then follow edges whose callee is the
        // reached caller; for callees the roles swap.
        let (seed_col, next_col, out_col) = if callers {
            ("callee", "callee", "caller")
        } else {
            ("caller", "caller", "callee")
        };
        let mut pattern = String::with_capacity(entity.len() + 3);
        pattern.push_str("%::");
        for ch in entity.chars() {
            if matches!(ch, '%' | '_' | '\\') {
                pattern.push('\\');
            }
            pattern.push(ch);
        }
        let sql = format!(
            "WITH RECURSIVE reach(entity, depth) AS (
                SELECT DISTINCT {out_col}, 1 FROM facts
                WHERE fact_type = 'call_edge'
                  AND {out_col} IS NOT NULL
                  AND ({seed_col} = ?1 OR {seed_col} LIKE ?2 ESCAPE '\\')
                UNION
                SELECT DISTINCT f.{out_col}, r.depth + 1 FROM facts f
                JOIN reach r ON f.{next_col} = r.entity
                WHERE f.fact_type = 'call_edge'
                  AND f.{out_col} IS NOT NULL
                  AND r.depth < ?3
            )
            SELECT entity, MIN(depth) AS depth FROM reach
            GROUP BY entity ORDER BY depth, entity LIMIT ?4 OFFSET ?5"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map(
                params![
                    entity,
                    pattern,
                    max_depth as i64,
                    max_results as i64,
                    offset as i64
                ],
                |row| {
                    Ok(ReachableEntity {
                        entity: row.get(0)?,
                        depth: row.get::<_, i64>(1)? as usize,
                    })
                },
            )?
            .collect::<SqliteResult<Vec<_>>>()?;
        let next = if rows.len() == max_results && max_results > 0 {
            Some(offset + rows.len())
        } else {
            None
        };
        Ok((rows, next))
    }

    /// [`FactStore::reachable`] over persisted `build_edge` facts
    /// (roadmap 2E/E5 build-graph projection; `strata reach --build`).
    ///
    /// Unlike [`FactStore::reachable`], edge endpoints are not indexed
    /// columns — they live in the fact JSON payload — so the walk runs
    /// as a SQL recursive CTE over `json_extract` rather than
    /// materializing every `build_edge`/`build_target` row in Rust
    /// (AUDIT-STORE-002). Seeds are the entity string verbatim plus
    /// canonical `build-target` ids whose `name` column matches.
    /// `forward = true` follows `from`→`to` edges (dependencies,
    /// generated artifacts); `false` follows them in reverse
    /// (dependents, generators). All edge kinds are traversed — this
    /// is a kind-agnostic build-graph neighborhood query.
    pub fn reachable_build(
        &self,
        entity: &str,
        forward: bool,
        max_depth: usize,
        max_results: usize,
    ) -> SqliteResult<Vec<ReachableEntity>> {
        Ok(self
            .reachable_build_page(entity, forward, max_depth, max_results, 0)?
            .0)
    }

    /// [`FactStore::reachable_build`] with offset pagination over the
    /// deterministic `ORDER BY depth, entity` result ordering — same
    /// cursor convention as [`FactStore::reachable_page`].
    pub fn reachable_build_page(
        &self,
        entity: &str,
        forward: bool,
        max_depth: usize,
        max_results: usize,
        offset: usize,
    ) -> SqliteResult<(Vec<ReachableEntity>, Option<usize>)> {
        // (edge-source field, edge-target field): forward walks
        // from→to, reverse walks to→from.
        let (from_field, to_field) = if forward {
            ("from", "to")
        } else {
            ("to", "from")
        };
        let sql = format!(
            "WITH RECURSIVE seeds(entity) AS (
                SELECT ?1
                UNION
                SELECT json_extract(f.data, '$.id')
                FROM facts f
                WHERE f.fact_type = 'build_target'
                  AND f.name = ?2
                  AND json_extract(f.data, '$.id') IS NOT NULL
            ),
            reach(entity, depth) AS (
                SELECT entity, 0 FROM seeds
                UNION
                SELECT DISTINCT json_extract(e.data, '$.{to_field}'), r.depth + 1
                FROM facts e
                JOIN reach r ON json_extract(e.data, '$.{from_field}') = r.entity
                WHERE e.fact_type = 'build_edge' AND r.depth < ?3
            )
            SELECT entity, MIN(depth) AS depth FROM reach
            WHERE depth > 0
            GROUP BY entity ORDER BY depth, entity LIMIT ?4 OFFSET ?5"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map(
                params![
                    entity,
                    entity,
                    max_depth as i64,
                    max_results as i64,
                    offset as i64
                ],
                |row| {
                    Ok(ReachableEntity {
                        entity: row.get(0)?,
                        depth: row.get::<_, i64>(1)? as usize,
                    })
                },
            )?
            .collect::<SqliteResult<Vec<_>>>()?;
        let next = if rows.len() == max_results && max_results > 0 {
            Some(offset + rows.len())
        } else {
            None
        };
        Ok((rows, next))
    }

    /// [`FactStore::reachable_page`] with keyset pagination over the
    /// same deterministic `ORDER BY depth, entity` ordering — stable
    /// under concurrent inserts, unlike the offset cursor. `after`
    /// resumes strictly after the given `(depth, entity)` position;
    /// the returned cursor is the last row's position when the page
    /// came back full.
    pub fn reachable_keyset_page(
        &self,
        entity: &str,
        callers: bool,
        max_depth: usize,
        max_results: usize,
        after: Option<&ReachCursor>,
    ) -> SqliteResult<(Vec<ReachableEntity>, Option<ReachCursor>)> {
        let (seed_col, next_col, out_col) = if callers {
            ("callee", "callee", "caller")
        } else {
            ("caller", "caller", "callee")
        };
        let mut pattern = String::with_capacity(entity.len() + 3);
        pattern.push_str("%::");
        for ch in entity.chars() {
            if matches!(ch, '%' | '_' | '\\') {
                pattern.push('\\');
            }
            pattern.push(ch);
        }
        // The recursive CTE materializes the reachable set either way
        // (LIMIT never reduced its cost); the keyset predicate just
        // filters the grouped rows instead of OFFSET-skipping them.
        let sql = format!(
            "WITH RECURSIVE reach(entity, depth) AS (
                SELECT DISTINCT {out_col}, 1 FROM facts
                WHERE fact_type = 'call_edge'
                  AND {out_col} IS NOT NULL
                  AND ({seed_col} = ?1 OR {seed_col} LIKE ?2 ESCAPE '\\')
                UNION
                SELECT DISTINCT f.{out_col}, r.depth + 1 FROM facts f
                JOIN reach r ON f.{next_col} = r.entity
                WHERE f.fact_type = 'call_edge'
                  AND f.{out_col} IS NOT NULL
                  AND r.depth < ?3
            )
            SELECT entity, depth FROM (
                SELECT entity, MIN(depth) AS depth FROM reach
                GROUP BY entity
            )
            WHERE (?4 IS NULL OR depth > ?4 OR (depth = ?4 AND entity > ?5))
            ORDER BY depth, entity LIMIT ?6"
        );
        let (after_depth, after_entity) = match after {
            Some(c) => (Some(c.depth as i64), Some(c.entity.as_str())),
            None => (None, None),
        };
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map(
                params![
                    entity,
                    pattern,
                    max_depth as i64,
                    after_depth,
                    after_entity,
                    max_results as i64
                ],
                |row| {
                    Ok(ReachableEntity {
                        entity: row.get(0)?,
                        depth: row.get::<_, i64>(1)? as usize,
                    })
                },
            )?
            .collect::<SqliteResult<Vec<_>>>()?;
        let next = if rows.len() == max_results && max_results > 0 {
            let last = rows.last().expect("non-empty page");
            Some(ReachCursor {
                depth: last.depth,
                entity: last.entity.clone(),
            })
        } else {
            None
        };
        Ok((rows, next))
    }

    /// [`FactStore::reachable_build_page`] with keyset pagination —
    /// same `(depth, entity)` cursor convention as
    /// [`FactStore::reachable_keyset_page`].
    pub fn reachable_build_keyset_page(
        &self,
        entity: &str,
        forward: bool,
        max_depth: usize,
        max_results: usize,
        after: Option<&ReachCursor>,
    ) -> SqliteResult<(Vec<ReachableEntity>, Option<ReachCursor>)> {
        let (from_field, to_field) = if forward {
            ("from", "to")
        } else {
            ("to", "from")
        };
        let sql = format!(
            "WITH RECURSIVE seeds(entity) AS (
                SELECT ?1
                UNION
                SELECT json_extract(f.data, '$.id')
                FROM facts f
                WHERE f.fact_type = 'build_target'
                  AND f.name = ?2
                  AND json_extract(f.data, '$.id') IS NOT NULL
            ),
            reach(entity, depth) AS (
                SELECT entity, 0 FROM seeds
                UNION
                SELECT DISTINCT json_extract(e.data, '$.{to_field}'), r.depth + 1
                FROM facts e
                JOIN reach r ON json_extract(e.data, '$.{from_field}') = r.entity
                WHERE e.fact_type = 'build_edge' AND r.depth < ?3
            )
            SELECT entity, depth FROM (
                SELECT entity, MIN(depth) AS depth FROM reach
                WHERE depth > 0
                GROUP BY entity
            )
            WHERE (?4 IS NULL OR depth > ?4 OR (depth = ?4 AND entity > ?5))
            ORDER BY depth, entity LIMIT ?6"
        );
        let (after_depth, after_entity) = match after {
            Some(c) => (Some(c.depth as i64), Some(c.entity.as_str())),
            None => (None, None),
        };
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map(
                params![
                    entity,
                    entity,
                    max_depth as i64,
                    after_depth,
                    after_entity,
                    max_results as i64
                ],
                |row| {
                    Ok(ReachableEntity {
                        entity: row.get(0)?,
                        depth: row.get::<_, i64>(1)? as usize,
                    })
                },
            )?
            .collect::<SqliteResult<Vec<_>>>()?;
        let next = if rows.len() == max_results && max_results > 0 {
            let last = rows.last().expect("non-empty page");
            Some(ReachCursor {
                depth: last.depth,
                entity: last.entity.clone(),
            })
        } else {
            None
        };
        Ok((rows, next))
    }

    /// [`FactStore::search_page`] with keyset pagination over the
    /// deterministic `ORDER BY rank, id` ordering — stable under
    /// concurrent inserts, unlike the offset cursor. `rank` is the
    /// FTS5 bm25 score, deterministic for a fixed query and index
    /// state; `after` resumes strictly after the given `(rank, id)`
    /// position and the returned cursor is the last row's position
    /// when the page came back full.
    pub fn search_keyset_page(
        &self,
        query: &str,
        limit: usize,
        after: Option<SearchCursor>,
    ) -> SqliteResult<(Vec<ExportedFact>, Option<SearchCursor>)> {
        self.sync_search_index()?;
        match self.search_keyset_rows(query, limit, after) {
            Ok((rows, next)) => Ok((rows, next)),
            Err(e) => {
                let safe = sanitize_fts5_query(query);
                if safe.is_empty() {
                    return Ok((Vec::new(), None));
                }
                self.search_keyset_rows(&safe, limit, after).map_err(|_| e)
            }
        }
    }

    fn search_keyset_rows(
        &self,
        query: &str,
        limit: usize,
        after: Option<SearchCursor>,
    ) -> SqliteResult<(Vec<ExportedFact>, Option<SearchCursor>)> {
        // `rank` is an FTS5 computed column — not selectable in WHERE —
        // so the match runs in a subquery exposing it as `srank`.
        let mut stmt = self.conn.prepare(
            "SELECT t.fact_type, t.data, t.source, t.producer, t.configuration, t.assumptions,
                    t.variant, t.certainty, t.producer_version, t.revision, t.source_kind,
                    t.derived_from, t.schema_version, t.srank, t.fid
             FROM (
                SELECT f.id AS fid, f.fact_type, f.data, f.source, f.producer, f.configuration,
                       f.assumptions, f.variant, f.certainty, f.producer_version, f.revision,
                       f.source_kind, f.derived_from, f.schema_version,
                       search_fts.rank AS srank
                FROM facts f
                JOIN search_fts ON search_fts.rowid = f.id
                WHERE search_fts MATCH ?1
             ) t
             WHERE (?2 IS NULL OR t.srank > ?2 OR (t.srank = ?2 AND t.fid > ?3))
             ORDER BY t.srank, t.fid
             LIMIT ?4",
        )?;
        let (after_rank, after_id) = match after {
            Some(c) => (Some(c.rank), Some(c.id)),
            None => (None, None),
        };
        let rows = stmt
            .query_map(params![query, after_rank, after_id, limit as i64], |row| {
                let derived_from: Option<String> = row.get(11)?;
                Ok((
                    ExportedFact {
                        fact_type: row.get(0)?,
                        data: row.get(1)?,
                        variant: row.get(6)?,
                        schema_version: row.get(12)?,
                        provenance: Provenance::from_columns(
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                            &row.get::<_, String>(5)?,
                            row.get(10)?,
                            row.get(9)?,
                            row.get(7)?,
                            row.get(8)?,
                            derived_from.as_deref(),
                        ),
                    },
                    row.get::<_, f64>(13)?,
                    row.get::<_, i64>(14)?,
                ))
            })?
            .collect::<SqliteResult<Vec<_>>>()?;
        let next = if rows.len() == limit && limit > 0 {
            let (_, rank, id) = rows.last().expect("non-empty page");
            Some(SearchCursor {
                rank: *rank,
                id: *id,
            })
        } else {
            None
        };
        let facts = rows.into_iter().map(|(f, _, _)| f).collect();
        Ok((facts, next))
    }

    /// Call edges where `entity` is the resolved callee, across all
    /// variants. `entity` may be a full canonical entity id
    /// (`function:{file}::{name}`) or an entity suffix (`name`,
    /// `Type::method`) matched against the id's `::{suffix}` tail —
    /// the same convention as `CallGraph::callers_of`. Uses the
    /// normalized `callee` column index; edges with unresolved callees
    /// never match. Returns [`Fact::CallEdge`] rows.
    pub fn callers_of(&self, entity: &str) -> SqliteResult<Vec<Fact>> {
        self.call_edges_on_column("callee", entity)
    }

    /// Call edges where `entity` is the caller, across all variants.
    /// Same matching convention as [`FactStore::callers_of`]. Uses the
    /// normalized `caller` column index. Returns [`Fact::CallEdge`] rows.
    pub fn callees_of(&self, entity: &str) -> SqliteResult<Vec<Fact>> {
        self.call_edges_on_column("caller", entity)
    }

    /// Paginated [`FactStore::callers_of`]: rows after insertion id
    /// `after_id`, capped at `limit` (`None` = unbounded). Returns the
    /// page plus the keyset cursor for the next page — the last row's
    /// id when the page came back full, else `None` (same convention
    /// as [`FactStore::query_page`], roadmap 2G).
    pub fn callers_of_page(
        &self,
        entity: &str,
        after_id: Option<i64>,
        limit: Option<usize>,
    ) -> SqliteResult<(Vec<Fact>, Option<i64>)> {
        self.call_edges_page("callee", entity, after_id, limit)
    }

    /// Paginated [`FactStore::callees_of`]; see
    /// [`FactStore::callers_of_page`].
    pub fn callees_of_page(
        &self,
        entity: &str,
        after_id: Option<i64>,
        limit: Option<usize>,
    ) -> SqliteResult<(Vec<Fact>, Option<i64>)> {
        self.call_edges_page("caller", entity, after_id, limit)
    }

    /// Facts of `fact_type` produced for `function` (the normalized
    /// `function` column populated for analysis facts), across all
    /// variants. Uses the `idx_function` index; returns an empty vec
    /// for fact types that carry no function column.
    pub fn facts_for_function(&self, fact_type: &str, function: &str) -> SqliteResult<Vec<Fact>> {
        let mut stmt = self.conn.prepare(
            "SELECT data, source, producer, configuration, assumptions, variant,
                    certainty, producer_version, revision, source_kind, derived_from
             FROM facts
             WHERE fact_type = ?1 AND function = ?2",
        )?;
        let rows = stmt
            .query_map(params![fact_type, function], |row| {
                let data: String = row.get(0)?;
                let derived_from: Option<String> = row.get(10)?;
                Ok((
                    data,
                    Provenance::from_columns(
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        &row.get::<_, String>(4)?,
                        row.get(9)?,
                        row.get(8)?,
                        row.get(6)?,
                        row.get(7)?,
                        derived_from.as_deref(),
                    ),
                ))
            })?
            .collect::<SqliteResult<Vec<_>>>()?;
        rows.into_iter()
            .map(|(data, provenance)| {
                Self::deserialize_fact(fact_type, &data, provenance)
                    .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))
            })
            .collect()
    }

    /// Shared implementation for [`FactStore::callers_of`] /
    /// [`FactStore::callees_of`]: exact canonical-id match OR
    /// `::{entity}` suffix match on the given endpoint column. The
    /// column name is a fixed internal literal, never user input.
    fn call_edges_on_column(&self, column: &str, entity: &str) -> SqliteResult<Vec<Fact>> {
        let mut pattern = String::with_capacity(entity.len() + 3);
        pattern.push_str("%::");
        for ch in entity.chars() {
            if matches!(ch, '%' | '_' | '\\') {
                pattern.push('\\');
            }
            pattern.push(ch);
        }
        let condition = format!("{column} = ?1 OR {column} LIKE ?2 ESCAPE '\\'");
        let sql = format!(
            "SELECT data, source, producer, configuration, assumptions, variant,
                    certainty, producer_version, revision, source_kind, derived_from
             FROM facts
             WHERE fact_type = 'call_edge' AND {condition}"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map(params![entity, pattern], |row| {
                let data: String = row.get(0)?;
                let derived_from: Option<String> = row.get(10)?;
                Ok((
                    data,
                    Provenance::from_columns(
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        &row.get::<_, String>(4)?,
                        row.get(9)?,
                        row.get(8)?,
                        row.get(6)?,
                        row.get(7)?,
                        derived_from.as_deref(),
                    ),
                ))
            })?
            .collect::<SqliteResult<Vec<_>>>()?;
        rows.into_iter()
            .map(|(data, provenance)| {
                Self::deserialize_fact("call_edge", &data, provenance)
                    .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))
            })
            .collect()
    }

    /// Paginated variant of [`FactStore::call_edges_on_column`]: same
    /// endpoint matching plus `id > after_id` keyset and `LIMIT`,
    /// ordered by insertion id. Returns the page and next-page cursor.
    fn call_edges_page(
        &self,
        column: &str,
        entity: &str,
        after_id: Option<i64>,
        limit: Option<usize>,
    ) -> SqliteResult<(Vec<Fact>, Option<i64>)> {
        let mut pattern = String::with_capacity(entity.len() + 3);
        pattern.push_str("%::");
        for ch in entity.chars() {
            if matches!(ch, '%' | '_' | '\\') {
                pattern.push('\\');
            }
            pattern.push(ch);
        }
        let condition = format!("{column} = ?1 OR {column} LIKE ?2 ESCAPE '\\'");
        let mut sql = format!(
            "SELECT id, data, source, producer, configuration, assumptions, variant,
                    certainty, producer_version, revision, source_kind, derived_from
             FROM facts
             WHERE fact_type = 'call_edge' AND ({condition})"
        );
        let mut sql_params: Vec<Box<dyn rusqlite::ToSql>> =
            vec![Box::new(entity.to_string()), Box::new(pattern)];
        if let Some(after) = after_id {
            sql.push_str(" AND id > ?");
            sql_params.push(Box::new(after));
        }
        sql.push_str(" ORDER BY id");
        if let Some(limit) = limit {
            // `usize::MAX` pages are effectively unbounded for any
            // real store; clamp to i64 range for the binding.
            sql.push_str(" LIMIT ?");
            sql_params.push(Box::new(limit.min(i64::MAX as usize) as i64));
        }
        let param_refs: Vec<&dyn rusqlite::ToSql> = sql_params.iter().map(|p| p.as_ref()).collect();
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map(param_refs.as_slice(), |row| {
                let id: i64 = row.get(0)?;
                let data: String = row.get(1)?;
                let derived_from: Option<String> = row.get(11)?;
                Ok((
                    id,
                    data,
                    Provenance::from_columns(
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        &row.get::<_, String>(5)?,
                        row.get(10)?,
                        row.get(9)?,
                        row.get(7)?,
                        row.get(8)?,
                        derived_from.as_deref(),
                    ),
                ))
            })?
            .collect::<SqliteResult<Vec<_>>>()?;
        let cursor = match (limit, rows.len()) {
            (Some(l), n) if n == l && n > 0 => rows.last().map(|(id, _, _)| *id),
            _ => None,
        };
        let facts = rows
            .into_iter()
            .map(|(_, data, provenance)| {
                Self::deserialize_fact("call_edge", &data, provenance)
                    .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))
            })
            .collect::<SqliteResult<Vec<_>>>()?;
        Ok((facts, cursor))
    }

    fn query_facts(
        &self,
        fact_type: &str,
        variant: Option<&str>,
        function: Option<&str>,
    ) -> SqliteResult<Vec<Fact>> {
        let rows = self.query_fact_rows(fact_type, variant, function)?;
        rows.into_iter()
            .map(|(data, provenance, _)| {
                Self::deserialize_fact(fact_type, &data, provenance)
                    .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))
            })
            .collect()
    }

    fn query_fact_rows(
        &self,
        fact_type: &str,
        variant: Option<&str>,
        function: Option<&str>,
    ) -> SqliteResult<Vec<(String, Provenance, Option<String>)>> {
        let mut stmt = self.conn.prepare(
            "SELECT data, source, producer, configuration, assumptions, variant,
                    certainty, producer_version, revision, source_kind, derived_from
             FROM facts
             WHERE fact_type = ?1
               AND (?2 IS NULL OR variant = ?2
                    OR (variant IS NULL AND ?2 = ?3))
               AND (?4 IS NULL OR function = ?4)",
        )?;

        let agnostic = Variant::agnostic().to_canonical_string();
        let facts = stmt
            .query_map(params![fact_type, variant, agnostic, function], |row| {
                let data: String = row.get(0)?;
                let stored_variant: Option<String> = row.get(5)?;
                let derived_from: Option<String> = row.get(10)?;
                let provenance = Provenance::from_columns(
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    &row.get::<_, String>(4)?,
                    row.get(9)?,
                    row.get(8)?,
                    row.get(6)?,
                    row.get(7)?,
                    derived_from.as_deref(),
                );

                Ok((data, provenance, stored_variant))
            })?
            .collect::<SqliteResult<Vec<_>>>()?;

        Ok(facts)
    }

    /// Deserialize a fact from JSON.
    fn deserialize_fact(
        fact_type: &str,
        data: &str,
        provenance: Provenance,
    ) -> Result<Fact, String> {
        match fact_type {
            "file" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse file fact: {}", e))?;
                Ok(Fact::File {
                    path: value["path"].as_str().ok_or("missing path")?.to_string(),
                    language: value["language"]
                        .as_str()
                        .ok_or("missing language")?
                        .to_string(),
                    provenance,
                })
            }
            "symbol" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse symbol fact: {}", e))?;
                Ok(Fact::Symbol {
                    id: value["id"].as_str().ok_or("missing id")?.to_string(),
                    name: value["name"].as_str().ok_or("missing name")?.to_string(),
                    kind: value["kind"].as_str().ok_or("missing kind")?.to_string(),
                    file_path: value["file_path"]
                        .as_str()
                        .ok_or("missing file_path")?
                        .to_string(),
                    provenance,
                })
            }
            "semantic_entity" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse semantic_entity fact: {}", e))?;
                Ok(Fact::SemanticEntity {
                    entity_id: value["entity_id"]
                        .as_str()
                        .ok_or("missing entity_id")?
                        .to_string(),
                    language: value["language"]
                        .as_str()
                        .ok_or("missing language")?
                        .to_string(),
                    symbol_count: value["symbol_count"]
                        .as_u64()
                        .ok_or("missing symbol_count")? as usize,
                    import_count: value["import_count"]
                        .as_u64()
                        .ok_or("missing import_count")? as usize,
                    call_count: value["call_count"].as_u64().ok_or("missing call_count")? as usize,
                    provenance,
                })
            }
            "import" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse import fact: {}", e))?;
                let names: Vec<String> = value["names"]
                    .as_array()
                    .ok_or("missing names")?
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .ok_or("names entry is not a string")
                            .map(str::to_string)
                    })
                    .collect::<Result<_, _>>()?;
                Ok(Fact::Import {
                    file_path: value["file_path"]
                        .as_str()
                        .ok_or("missing file_path")?
                        .to_string(),
                    module: value["module"]
                        .as_str()
                        .ok_or("missing module")?
                        .to_string(),
                    alias: value["alias"].as_str().map(str::to_string),
                    names,
                    level: value["level"].as_u64().ok_or("missing level")? as usize,
                    wildcard: value["wildcard"].as_bool().ok_or("missing wildcard")?,
                    row: value["position"]["row"]
                        .as_u64()
                        .ok_or("missing position row")? as usize,
                    col: value["position"]["col"]
                        .as_u64()
                        .ok_or("missing position col")? as usize,
                    provenance,
                })
            }
            "reference" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse reference fact: {}", e))?;
                Ok(Fact::Reference {
                    kind: value["kind"].as_str().ok_or("missing kind")?.to_string(),
                    text: value["text"].as_str().ok_or("missing text")?.to_string(),
                    file_path: value["file_path"]
                        .as_str()
                        .ok_or("missing file_path")?
                        .to_string(),
                    row: value["position"]["row"]
                        .as_u64()
                        .ok_or("missing position row")? as usize,
                    col: value["position"]["col"]
                        .as_u64()
                        .ok_or("missing position col")? as usize,
                    provenance,
                })
            }
            "comment" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse comment fact: {}", e))?;
                Ok(Fact::Comment {
                    file_path: value["file_path"]
                        .as_str()
                        .ok_or("missing file_path")?
                        .to_string(),
                    row: value["position"]["row"]
                        .as_u64()
                        .ok_or("missing position row")? as usize,
                    col: value["position"]["col"]
                        .as_u64()
                        .ok_or("missing position col")? as usize,
                    text: value["text"].as_str().ok_or("missing text")?.to_string(),
                    entity: value["entity"].as_str().map(str::to_string),
                    provenance,
                })
            }
            "symbol_attribute" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse symbol_attribute fact: {}", e))?;
                let attributes: Vec<String> = value["attributes"]
                    .as_array()
                    .ok_or("missing attributes")?
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .ok_or("attributes entry is not a string")
                            .map(str::to_string)
                    })
                    .collect::<Result<_, _>>()?;
                Ok(Fact::SymbolAttribute {
                    entity_id: value["entity_id"]
                        .as_str()
                        .ok_or("missing entity_id")?
                        .to_string(),
                    attributes,
                    file_path: value["file_path"]
                        .as_str()
                        .ok_or("missing file_path")?
                        .to_string(),
                    row: value["position"]["row"]
                        .as_u64()
                        .ok_or("missing position row")? as usize,
                    col: value["position"]["col"]
                        .as_u64()
                        .ok_or("missing position col")? as usize,
                    provenance,
                })
            }
            "symbol_visibility" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse symbol_visibility fact: {}", e))?;
                Ok(Fact::SymbolVisibility {
                    entity_id: value["entity_id"]
                        .as_str()
                        .ok_or("missing entity_id")?
                        .to_string(),
                    visibility: value["visibility"]
                        .as_str()
                        .ok_or("missing visibility")?
                        .to_string(),
                    file_path: value["file_path"]
                        .as_str()
                        .ok_or("missing file_path")?
                        .to_string(),
                    row: value["position"]["row"]
                        .as_u64()
                        .ok_or("missing position row")? as usize,
                    col: value["position"]["col"]
                        .as_u64()
                        .ok_or("missing position col")? as usize,
                    provenance,
                })
            }
            "build_target" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse build_target fact: {}", e))?;
                // Canonical build-model targets carry `id`/`kind`;
                // the legacy Phase-1 payload is `{name, makefile}`.
                if value.get("id").is_some() {
                    let project = value["project"]
                        .as_str()
                        .ok_or("missing project")?
                        .to_string();
                    let target: CanonicalTarget = serde_json::from_value(value.clone())
                        .map_err(|e| format!("failed to parse canonical target: {}", e))?;
                    Ok(Fact::CanonicalTarget {
                        project,
                        target,
                        provenance,
                    })
                } else {
                    Ok(Fact::BuildTarget {
                        name: value["name"].as_str().ok_or("missing name")?.to_string(),
                        makefile: value["makefile"]
                            .as_str()
                            .ok_or("missing makefile")?
                            .to_string(),
                        provenance,
                    })
                }
            }
            "build_project" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse build_project fact: {}", e))?;
                let count = |key: &str| {
                    value[key]
                        .as_u64()
                        .ok_or_else(|| format!("missing {key}"))
                        .map(|n| n as usize)
                };
                Ok(Fact::BuildProject {
                    id: value["id"].as_str().ok_or("missing id")?.to_string(),
                    kind: value["kind"].as_str().ok_or("missing kind")?.to_string(),
                    manifest: value["manifest"]
                        .as_str()
                        .ok_or("missing manifest")?
                        .to_string(),
                    root: value["root"].as_str().ok_or("missing root")?.to_string(),
                    name: value["name"].as_str().map(str::to_string),
                    version: value["version"].as_str().map(str::to_string),
                    members: count("members")?,
                    targets: count("targets")?,
                    edges: count("edges")?,
                    packages: count("packages")?,
                    commands: count("commands")?,
                    variants: count("variants")?,
                    diagnostics: count("diagnostics")?,
                    provenance,
                })
            }
            "build_edge" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse build_edge fact: {}", e))?;
                let project = value["project"]
                    .as_str()
                    .ok_or("missing project")?
                    .to_string();
                let edge: BuildEdge = serde_json::from_value(value.clone())
                    .map_err(|e| format!("failed to parse build edge: {}", e))?;
                Ok(Fact::BuildEdge {
                    project,
                    edge,
                    provenance,
                })
            }
            "package_dependency" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse package_dependency fact: {}", e))?;
                let project = value["project"]
                    .as_str()
                    .ok_or("missing project")?
                    .to_string();
                let package: CanonicalPackage = serde_json::from_value(value.clone())
                    .map_err(|e| format!("failed to parse package dependency: {}", e))?;
                Ok(Fact::PackageDependency {
                    project,
                    package,
                    provenance,
                })
            }
            "build_unit" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse build_unit fact: {}", e))?;
                let project = value["project"]
                    .as_str()
                    .ok_or("missing project")?
                    .to_string();
                let unit: crate::build::project::BuildUnit = serde_json::from_value(value.clone())
                    .map_err(|e| format!("failed to parse build unit: {}", e))?;
                Ok(Fact::BuildUnit {
                    project,
                    unit,
                    provenance,
                })
            }
            "build_command" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse build_command fact: {}", e))?;
                let project = value["project"]
                    .as_str()
                    .ok_or("missing project")?
                    .to_string();
                let command: crate::build::project::BuildCommand =
                    serde_json::from_value(value.clone())
                        .map_err(|e| format!("failed to parse build command: {}", e))?;
                Ok(Fact::BuildCommand {
                    project,
                    command,
                    provenance,
                })
            }
            "variant_source" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse variant_source fact: {}", e))?;
                let project = value["project"]
                    .as_str()
                    .ok_or("missing project")?
                    .to_string();
                let source: crate::build::project::VariantSource =
                    serde_json::from_value(value.clone())
                        .map_err(|e| format!("failed to parse variant source: {}", e))?;
                Ok(Fact::VariantSourceFact {
                    project,
                    source,
                    provenance,
                })
            }
            "generated_artifact" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse generated_artifact fact: {}", e))?;
                let inputs: Vec<String> = value["inputs"]
                    .as_array()
                    .ok_or("missing inputs")?
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .ok_or("input is not a string")
                            .map(|s| s.to_string())
                    })
                    .collect::<Result<_, _>>()
                    .map_err(|e| format!("failed to parse inputs: {}", e))?;
                Ok(Fact::GeneratedArtifact {
                    output_path: value["output_path"]
                        .as_str()
                        .ok_or("missing output_path")?
                        .to_string(),
                    generator: value["generator"]
                        .as_str()
                        .ok_or("missing generator")?
                        .to_string(),
                    inputs,
                    provenance,
                })
            }
            "reaching_definition" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse reaching_definition fact: {}", e))?;
                let reaching: Vec<DefSite> = value["reaching"]
                    .as_array()
                    .ok_or("missing reaching")?
                    .iter()
                    .map(|v| {
                        Ok(DefSite {
                            variable: v["variable"]
                                .as_str()
                                .ok_or("reaching entry missing variable")?
                                .to_string(),
                            row: v["row"].as_u64().ok_or("reaching entry missing row")? as usize,
                            col: v["col"].as_u64().ok_or("reaching entry missing col")? as usize,
                        })
                    })
                    .collect::<Result<_, String>>()?;
                Ok(Fact::ReachingDefinition {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    variable: value["variable"]
                        .as_str()
                        .ok_or("missing variable")?
                        .to_string(),
                    use_row: value["use"]["row"].as_u64().ok_or("missing use row")? as usize,
                    use_col: value["use"]["col"].as_u64().ok_or("missing use col")? as usize,
                    reaching,
                    provenance,
                })
            }
            "liveness" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse liveness fact: {}", e))?;
                let vars = |key: &str| -> Result<Vec<String>, String> {
                    value[key]
                        .as_array()
                        .ok_or_else(|| format!("missing {key}"))?
                        .iter()
                        .map(|v| {
                            v.as_str()
                                .map(|s| s.to_string())
                                .ok_or_else(|| format!("{key} entry is not a string"))
                        })
                        .collect()
                };
                // `stmts` is optional: facts written before
                // statement-granularity liveness lack the key.
                let stmts = value["stmts"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| {
                                Some(StmtLive {
                                    stmt: v["stmt"].as_u64()? as usize,
                                    live_in: v["live_in"]
                                        .as_array()?
                                        .iter()
                                        .filter_map(|s| s.as_str().map(str::to_string))
                                        .collect(),
                                    live_out: v["live_out"]
                                        .as_array()?
                                        .iter()
                                        .filter_map(|s| s.as_str().map(str::to_string))
                                        .collect(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Ok(Fact::Liveness {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    block: value["block"].as_u64().ok_or("missing block")? as usize,
                    live_in: vars("live_in")?,
                    live_out: vars("live_out")?,
                    stmts,
                    provenance,
                })
            }
            "use_def_chain" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse use_def_chain fact: {}", e))?;
                let site = |v: &serde_json::Value| -> Result<DefSite, String> {
                    Ok(DefSite {
                        variable: v["variable"]
                            .as_str()
                            .ok_or("site missing variable")?
                            .to_string(),
                        row: v["row"].as_u64().ok_or("site missing row")? as usize,
                        col: v["col"].as_u64().ok_or("site missing col")? as usize,
                    })
                };
                let uses: Vec<DefSite> = value["uses"]
                    .as_array()
                    .ok_or("missing uses")?
                    .iter()
                    .map(site)
                    .collect::<Result<_, _>>()?;
                let definition = site(&value["definition"])?;
                Ok(Fact::UseDefChain {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    variable: definition.variable,
                    def_row: definition.row,
                    def_col: definition.col,
                    uses,
                    provenance,
                })
            }
            "available_variables" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse available_variables fact: {}", e))?;
                let vars = |key: &str| -> Result<Vec<String>, String> {
                    value[key]
                        .as_array()
                        .ok_or_else(|| format!("missing {key}"))?
                        .iter()
                        .map(|v| {
                            v.as_str()
                                .map(|s| s.to_string())
                                .ok_or_else(|| format!("{key} entry is not a string"))
                        })
                        .collect()
                };
                Ok(Fact::AvailableVariables {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    block: value["block"].as_u64().ok_or("missing block")? as usize,
                    available_in: vars("available_in")?,
                    available_out: vars("available_out")?,
                    provenance,
                })
            }
            "available_definitions" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse available_definitions fact: {}", e))?;
                let sites = |key: &str| -> Result<Vec<DefSite>, String> {
                    value[key]
                        .as_array()
                        .ok_or_else(|| format!("missing {key}"))?
                        .iter()
                        .map(|v| {
                            Ok(DefSite {
                                variable: v["variable"]
                                    .as_str()
                                    .ok_or("site missing variable")?
                                    .to_string(),
                                row: v["row"].as_u64().ok_or("site missing row")? as usize,
                                col: v["col"].as_u64().ok_or("site missing col")? as usize,
                            })
                        })
                        .collect()
                };
                Ok(Fact::AvailableDefinitions {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    block: value["block"].as_u64().ok_or("missing block")? as usize,
                    available_in: sites("available_in")?,
                    available_out: sites("available_out")?,
                    provenance,
                })
            }
            "dead_store" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse dead_store fact: {}", e))?;
                Ok(Fact::DeadStore {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    variable: value["variable"]
                        .as_str()
                        .ok_or("missing variable")?
                        .to_string(),
                    row: value["position"]["row"]
                        .as_u64()
                        .ok_or("missing position row")? as usize,
                    col: value["position"]["col"]
                        .as_u64()
                        .ok_or("missing position col")? as usize,
                    provenance,
                })
            }
            "unused_variable" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse unused_variable fact: {}", e))?;
                Ok(Fact::UnusedVariable {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    variable: value["variable"]
                        .as_str()
                        .ok_or("missing variable")?
                        .to_string(),
                    row: value["position"]["row"]
                        .as_u64()
                        .ok_or("missing position row")? as usize,
                    col: value["position"]["col"]
                        .as_u64()
                        .ok_or("missing position col")? as usize,
                    provenance,
                })
            }
            "unreachable_block" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse unreachable_block fact: {}", e))?;
                Ok(Fact::UnreachableBlock {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    block: value["block"].as_u64().ok_or("missing block")? as usize,
                    variables: value["variables"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default(),
                    provenance,
                })
            }
            "dead_branch" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse dead_branch fact: {}", e))?;
                let guard: Expr = serde_json::from_value(value["guard"].clone())
                    .map_err(|e| format!("dead_branch guard is not an expression: {}", e))?;
                Ok(Fact::DeadBranch {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    from: value["from"].as_u64().ok_or("missing from")? as usize,
                    to: value["to"].as_u64().ok_or("missing to")? as usize,
                    guard,
                    provenance,
                })
            }
            "constant_propagation" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse constant_propagation fact: {}", e))?;
                Ok(Fact::ConstantPropagation {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    variable: value["variable"]
                        .as_str()
                        .ok_or("missing variable")?
                        .to_string(),
                    use_row: value["use"]["row"].as_u64().ok_or("missing use row")? as usize,
                    use_col: value["use"]["col"].as_u64().ok_or("missing use col")? as usize,
                    value: value["value"].as_str().ok_or("missing value")?.to_string(),
                    provenance,
                })
            }
            "interval_bound" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse interval_bound fact: {}", e))?;
                Ok(Fact::IntervalBound {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    variable: value["variable"]
                        .as_str()
                        .ok_or("missing variable")?
                        .to_string(),
                    use_row: value["use"]["row"].as_u64().ok_or("missing use row")? as usize,
                    use_col: value["use"]["col"].as_u64().ok_or("missing use col")? as usize,
                    lo: value["lo"].as_i64(),
                    hi: value["hi"].as_i64(),
                    provenance,
                })
            }
            "trip_count" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse trip_count fact: {}", e))?;
                Ok(Fact::TripCount {
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    variable: value["variable"]
                        .as_str()
                        .ok_or("missing variable")?
                        .to_string(),
                    row: value["pos"]["row"].as_u64().ok_or("missing pos row")? as usize,
                    col: value["pos"]["col"].as_u64().ok_or("missing pos col")? as usize,
                    count: value["count"].as_i64().ok_or("missing count")?,
                    exact: value["exact"].as_bool().unwrap_or(false),
                    provenance,
                })
            }
            "error_path" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse error_path fact: {}", e))?;
                Ok(Fact::ErrorPath {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    from: value["from"].as_u64().ok_or("missing from")? as usize,
                    to: value["to"].as_u64().ok_or("missing to")? as usize,
                    reaches_exit: value["reaches_exit"]
                        .as_bool()
                        .ok_or("missing reaches_exit")?,
                    error_only_blocks: value["error_only_blocks"]
                        .as_u64()
                        .ok_or("missing error_only_blocks")?
                        as usize,
                    provenance,
                })
            }
            "tainted_use" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse tainted_use fact: {}", e))?;
                let sources = value["sources"]
                    .as_array()
                    .ok_or("missing sources")?
                    .iter()
                    .map(|v| {
                        serde_json::from_value(v.clone())
                            .map_err(|e| format!("sources entry is invalid: {e}"))
                    })
                    .collect::<Result<Vec<TaintSource>, String>>()?;
                Ok(Fact::TaintedUse {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    variable: value["variable"]
                        .as_str()
                        .ok_or("missing variable")?
                        .to_string(),
                    use_row: value["use"]["row"].as_u64().ok_or("missing use row")? as usize,
                    use_col: value["use"]["col"].as_u64().ok_or("missing use col")? as usize,
                    sources,
                    truncated: value["truncated"].as_bool().unwrap_or(false),
                    call_context: value["call_context"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default(),
                    provenance,
                })
            }
            "null_use" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse null_use fact: {}", e))?;
                Ok(Fact::NullUse {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    variable: value["variable"]
                        .as_str()
                        .ok_or("missing variable")?
                        .to_string(),
                    use_row: value["use"]["row"].as_u64().ok_or("missing use row")? as usize,
                    use_col: value["use"]["col"].as_u64().ok_or("missing use col")? as usize,
                    call_context: value["call_context"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default(),
                    provenance,
                })
            }
            "none_use" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse none_use fact: {}", e))?;
                Ok(Fact::NoneUse {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    variable: value["variable"]
                        .as_str()
                        .ok_or("missing variable")?
                        .to_string(),
                    use_row: value["use"]["row"].as_u64().ok_or("missing use row")? as usize,
                    use_col: value["use"]["col"].as_u64().ok_or("missing use col")? as usize,
                    call_context: value["call_context"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default(),
                    provenance,
                })
            }
            "err_use" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse err_use fact: {}", e))?;
                Ok(Fact::ErrUse {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    variable: value["variable"]
                        .as_str()
                        .ok_or("missing variable")?
                        .to_string(),
                    use_row: value["use"]["row"].as_u64().ok_or("missing use row")? as usize,
                    use_col: value["use"]["col"].as_u64().ok_or("missing use col")? as usize,
                    call_context: value["call_context"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default(),
                    provenance,
                })
            }
            "uninitialized_use" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse uninitialized_use fact: {}", e))?;
                Ok(Fact::UninitializedUse {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    variable: value["variable"]
                        .as_str()
                        .ok_or("missing variable")?
                        .to_string(),
                    use_row: value["use"]["row"].as_u64().ok_or("missing use row")? as usize,
                    use_col: value["use"]["col"].as_u64().ok_or("missing use col")? as usize,
                    // Rows predating the field read back as definite —
                    // the conservative (stronger) classification.
                    definite: value["definite"].as_bool().unwrap_or(true),
                    provenance,
                })
            }
            "available_expressions" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse available_expressions fact: {}", e))?;
                let exprs = |key: &str| -> Result<Vec<Expr>, String> {
                    value[key]
                        .as_array()
                        .ok_or_else(|| format!("missing {key}"))?
                        .iter()
                        .map(|v| {
                            serde_json::from_value(v.clone())
                                .map_err(|e| format!("{key} entry is not an expression: {e}"))
                        })
                        .collect()
                };
                let recomputed = value["recomputed"]
                    .as_array()
                    .ok_or("missing recomputed")?
                    .iter()
                    .map(|v| {
                        serde_json::from_value(v.clone())
                            .map_err(|e| format!("recomputed entry is invalid: {e}"))
                    })
                    .collect::<Result<Vec<ExprRecompute>, String>>()?;
                // `expr_uses` is optional so facts stored before
                // expression-use recording still parse.
                let expr_uses = match value.get("expr_uses") {
                    Some(v) => v
                        .as_array()
                        .ok_or("expr_uses is not an array")?
                        .iter()
                        .map(|e| {
                            serde_json::from_value(e.clone())
                                .map_err(|e| format!("expr_uses entry is invalid: {e}"))
                        })
                        .collect::<Result<Vec<ExprUseResult>, String>>()?,
                    None => Vec::new(),
                };
                Ok(Fact::AvailableExpressions {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function: value["function"]
                        .as_str()
                        .ok_or("missing function")?
                        .to_string(),
                    block: value["block"].as_u64().ok_or("missing block")? as usize,
                    available_in: exprs("available_in")?,
                    available_out: exprs("available_out")?,
                    recomputed,
                    expr_uses,
                    provenance,
                })
            }
            "function_summary" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse function_summary fact: {}", e))?;
                let params = value["params"]
                    .as_array()
                    .ok_or("missing params")?
                    .iter()
                    .map(|v| {
                        serde_json::from_value(v.clone())
                            .map_err(|e| format!("params entry is invalid: {e}"))
                    })
                    .collect::<Result<Vec<crate::dataflow::SummaryParam>, String>>()?;
                let returns: crate::dataflow::SummaryCell =
                    serde_json::from_value(value["returns"].clone())
                        .map_err(|e| format!("returns cell is invalid: {e}"))?;
                let function = value["function"]
                    .as_str()
                    .ok_or("missing function")?
                    .to_string();
                Ok(Fact::FunctionSummary {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    summary: crate::dataflow::InterproceduralSummary {
                        function: function.clone(),
                        entity: value["entity"].as_str().map(str::to_string),
                        params,
                        returns,
                        call_sites: value["call_sites"].as_u64().ok_or("missing call_sites")?
                            as usize,
                    },
                    function,
                    unresolved_calls: value["unresolved_calls"].as_u64().unwrap_or(0) as usize,
                    ambiguous_calls: value["ambiguous_calls"].as_u64().unwrap_or(0) as usize,
                    provenance,
                })
            }
            "function_effects" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse function_effects fact: {}", e))?;
                let effects: crate::dataflow::FunctionEffects =
                    serde_json::from_value(value["effects"].clone())
                        .map_err(|e| format!("effects payload is invalid: {e}"))?;
                let function = value["function"]
                    .as_str()
                    .ok_or("missing function")?
                    .to_string();
                Ok(Fact::FunctionEffects {
                    analysis: value["analysis"]
                        .as_str()
                        .ok_or("missing analysis")?
                        .to_string(),
                    function,
                    effects,
                    unresolved_calls: value["unresolved_calls"].as_u64().unwrap_or(0) as usize,
                    ambiguous_calls: value["ambiguous_calls"].as_u64().unwrap_or(0) as usize,
                    provenance,
                })
            }
            "call_edge" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse call_edge fact: {}", e))?;
                Ok(Fact::CallEdge {
                    caller: value["caller"]
                        .as_str()
                        .ok_or("missing caller")?
                        .to_string(),
                    callee_text: value["callee_text"]
                        .as_str()
                        .ok_or("missing callee_text")?
                        .to_string(),
                    callee: value["callee"].as_str().map(|s| s.to_string()),
                    row: value["position"]["row"]
                        .as_u64()
                        .ok_or("missing position row")? as usize,
                    col: value["position"]["col"]
                        .as_u64()
                        .ok_or("missing position col")? as usize,
                    provenance,
                })
            }
            "call_candidate" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse call_candidate fact: {}", e))?;
                Ok(Fact::CallCandidate {
                    caller: value["caller"]
                        .as_str()
                        .ok_or("missing caller")?
                        .to_string(),
                    callee_text: value["callee_text"]
                        .as_str()
                        .ok_or("missing callee_text")?
                        .to_string(),
                    candidate: value["candidate"]
                        .as_str()
                        .ok_or("missing candidate")?
                        .to_string(),
                    row: value["position"]["row"]
                        .as_u64()
                        .ok_or("missing position row")? as usize,
                    col: value["position"]["col"]
                        .as_u64()
                        .ok_or("missing position col")? as usize,
                    provenance,
                })
            }
            "language_version" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse language_version fact: {}", e))?;
                Ok(Fact::LanguageVersion {
                    name: value["name"].as_str().ok_or("missing name")?.to_string(),
                    version: value["version"]
                        .as_str()
                        .ok_or("missing version")?
                        .to_string(),
                    kind: value["kind"].as_str().ok_or("missing kind")?.to_string(),
                    source_file: value["source_file"]
                        .as_str()
                        .ok_or("missing source_file")?
                        .to_string(),
                    provenance,
                })
            }
            "dependency_version" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse dependency_version fact: {}", e))?;
                Ok(Fact::DependencyVersion {
                    name: value["name"].as_str().ok_or("missing name")?.to_string(),
                    version: value["version"]
                        .as_str()
                        .ok_or("missing version")?
                        .to_string(),
                    ecosystem: value["ecosystem"]
                        .as_str()
                        .ok_or("missing ecosystem")?
                        .to_string(),
                    source_file: value["source_file"]
                        .as_str()
                        .ok_or("missing source_file")?
                        .to_string(),
                    provenance,
                })
            }
            "language_capability" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse language_capability fact: {}", e))?;
                Ok(Fact::LanguageCapability {
                    language: value["language"]
                        .as_str()
                        .ok_or("missing language")?
                        .to_string(),
                    feature: value["feature"]
                        .as_str()
                        .ok_or("missing feature")?
                        .to_string(),
                    since: value["since"].as_str().ok_or("missing since")?.to_string(),
                    availability: value["availability"]
                        .as_str()
                        .ok_or("missing availability")?
                        .to_string(),
                    source_file: value["source_file"]
                        .as_str()
                        .ok_or("missing source_file")?
                        .to_string(),
                    provenance,
                })
            }
            "concept_classification" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse concept_classification fact: {}", e))?;
                Ok(Fact::ConceptClassification {
                    concept: value["concept"]
                        .as_str()
                        .ok_or("missing concept")?
                        .to_string(),
                    concept_version: value["concept_version"]
                        .as_u64()
                        .ok_or("missing concept_version")?
                        as u32,
                    entity_kind: value["entity"]["kind"]
                        .as_str()
                        .ok_or("missing entity kind")?
                        .to_string(),
                    entity_id: value["entity"]["id"]
                        .as_str()
                        .ok_or("missing entity id")?
                        .to_string(),
                    entity_name: value["entity"]["name"]
                        .as_str()
                        .ok_or("missing entity name")?
                        .to_string(),
                    verdict: value["verdict"]
                        .as_str()
                        .ok_or("missing verdict")?
                        .to_string(),
                    evidence: value["evidence"]
                        .as_str()
                        .ok_or("missing evidence")?
                        .to_string(),
                    provenance,
                })
            }
            "concept_override" => {
                let value: serde_json::Value = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse concept_override fact: {}", e))?;
                Ok(Fact::ConceptOverride {
                    concept: value["concept"]
                        .as_str()
                        .ok_or("missing concept")?
                        .to_string(),
                    entity_id: value["entity_id"]
                        .as_str()
                        .ok_or("missing entity_id")?
                        .to_string(),
                    verdict: value["verdict"]
                        .as_str()
                        .ok_or("missing verdict")?
                        .to_string(),
                    note: value["note"].as_str().map(str::to_string),
                    provenance,
                })
            }
            "diagnostic" => {
                let diagnostic: crate::diagnostics::Diagnostic = serde_json::from_str(data)
                    .map_err(|e| format!("failed to parse diagnostic fact: {}", e))?;
                Ok(Fact::Diagnostic {
                    diagnostic,
                    provenance,
                })
            }
            _ => Err(format!("unknown fact type: {}", fact_type)),
        }
    }
}

/// Text indexed into `search_fts` for one fact (roadmap 2E/E4). The
/// FTS5 unicode61 tokenizer splits on punctuation, so the raw JSON
/// payload is searchable without a schema-aware extractor; fact type,
/// source, and producer are prepended as plain terms.
fn search_text(fact_type: &str, data: &str, source: &str, producer: &str) -> String {
    format!("{fact_type} {source} {producer} {data}")
}

/// Rewrite a free-text query into a conservative FTS5 MATCH
/// expression: each whitespace-separated term is stripped to
/// alphanumeric/underscore characters and ANDed as a quoted token.
/// Returns an empty string when nothing searchable remains.
fn sanitize_fts5_query(query: &str) -> String {
    query
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|term| !term.is_empty())
        .map(|term| format!("\"{term}\""))
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// `(exact source, LIKE pattern)` pair for source-scoped deletes:
/// exact match for file sources, `source/%` prefix match for
/// directory sources, with LIKE wildcards escaped.
fn source_scope_params(source: &str) -> (String, String) {
    let source = source.trim_end_matches('/');
    let mut pattern = String::with_capacity(source.len() + 2);
    for ch in source.chars() {
        if matches!(ch, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(ch);
    }
    pattern.push_str("/%");
    (source.to_string(), pattern)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dataflow::SourcePos;

    fn temp_store() -> FactStore {
        let path = Path::new(":memory:");
        FactStore::open(path).unwrap()
    }

    #[test]
    fn inserts_and_queries_file_facts() {
        let store = temp_store();
        let provenance = Provenance {
            source: "scan".to_string(),
            producer: "strata scan".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };

        store
            .insert(&Fact::File {
                path: "src/main.rs".to_string(),
                language: "Rust".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();

        let files = store.query_by_type("file").unwrap();
        assert_eq!(files.len(), 1);
        match &files[0] {
            Fact::File { path, language, .. } => {
                assert_eq!(path, "src/main.rs");
                assert_eq!(language, "Rust");
            }
            _ => panic!("expected file fact"),
        }
    }

    #[test]
    fn transact_commits_writes_and_rejects_nesting() {
        let store = temp_store();
        let provenance = Provenance {
            source: "src/lib.rs".to_string(),
            producer: "test".to_string(),
            ..Default::default()
        };
        let file_fact = Fact::File {
            path: "src/lib.rs".to_string(),
            language: "Rust".to_string(),
            provenance: provenance.clone(),
        };
        let symbol_fact = Fact::Symbol {
            id: "function:src/lib.rs::f".to_string(),
            name: "f".to_string(),
            kind: "function".to_string(),
            file_path: "src/lib.rs".to_string(),
            provenance,
        };
        let variant = Variant::agnostic();
        let inserted = store
            .transact(|s| {
                s.insert_with_variant(&file_fact, &variant).unwrap();
                s.insert_with_variant(&symbol_fact, &variant).unwrap();
                // A nested transact must fail rather than silently
                // joining the outer transaction.
                assert!(s.transact(|_| ()).is_err());
                2usize
            })
            .unwrap();
        assert_eq!(inserted, 2);
        assert_eq!(store.query_by_type("file").unwrap().len(), 1);
        assert_eq!(store.query_by_type("symbol").unwrap().len(), 1);
        // FTS entries written inside the transaction are visible too.
        assert_eq!(store.search("src/lib.rs", 10).unwrap().len(), 2);
    }

    #[test]
    fn search_finds_facts_by_text() {
        let store = temp_store();
        let provenance = Provenance {
            source: "src/main.rs".to_string(),
            producer: "rust-frontend".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        store
            .insert(&Fact::Symbol {
                id: "src/main.rs::main".to_string(),
                name: "main".to_string(),
                kind: "function".to_string(),
                file_path: "src/main.rs".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::File {
                path: "src/lib.rs".to_string(),
                language: "Rust".to_string(),
                provenance: Provenance {
                    source: "src/lib.rs".to_string(),
                    ..provenance
                },
            })
            .unwrap();

        let hits = store.search("main", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].fact_type, "symbol");
        assert!(hits[0].data.contains("\"main\""));

        // Producer/source terms are indexed too.
        assert_eq!(store.search("rust-frontend", 10).unwrap().len(), 2);
        assert!(store.search("nonexistentterm", 10).unwrap().is_empty());
    }

    #[test]
    fn search_index_survives_delete_and_backfill() {
        let store = temp_store();
        let provenance = Provenance {
            source: "a.rs".to_string(),
            producer: "p".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        store
            .insert(&Fact::File {
                path: "a.rs".to_string(),
                language: "Rust".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        // Simulate a pre-index row: remove its fts entry, then confirm
        // sync_search_index backfills it on the next search.
        store.conn.execute("DELETE FROM search_fts", []).unwrap();
        assert_eq!(store.search("a.rs", 10).unwrap().len(), 1);
        // Deletion removes the index entry eagerly.
        store.delete_for_source("p", "a.rs").unwrap();
        assert!(store.search("a.rs", 10).unwrap().is_empty());
    }

    #[test]
    fn reachable_walks_call_edges_with_depth_bounds() {
        let store = temp_store();
        let provenance = Provenance {
            source: "a.rs".to_string(),
            producer: "rust-call-graph".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        // Chain: main -> helper -> leaf (caller -> callee).
        for (caller, callee) in [
            ("function:a.rs::main", "function:a.rs::helper"),
            ("function:a.rs::helper", "function:a.rs::leaf"),
        ] {
            store
                .insert(&Fact::CallEdge {
                    caller: caller.to_string(),
                    callee_text: callee.rsplit("::").next().unwrap().to_string(),
                    callee: Some(callee.to_string()),
                    row: 0,
                    col: 0,
                    provenance: provenance.clone(),
                })
                .unwrap();
        }

        // Transitive callers of leaf: helper (1), main (2).
        let callers = store
            .reachable("function:a.rs::leaf", true, 8, 100)
            .unwrap();
        assert_eq!(callers.len(), 2);
        assert_eq!(callers[0].entity, "function:a.rs::helper");
        assert_eq!(callers[0].depth, 1);
        assert_eq!(callers[1].entity, "function:a.rs::main");
        assert_eq!(callers[1].depth, 2);

        // Transitive callees of main: helper (1), leaf (2).
        let callees = store
            .reachable("function:a.rs::main", false, 8, 100)
            .unwrap();
        assert_eq!(callees.len(), 2);
        assert_eq!(callees[1].entity, "function:a.rs::leaf");
        assert_eq!(callees[1].depth, 2);

        // Depth bound truncates the walk.
        let shallow = store
            .reachable("function:a.rs::leaf", true, 1, 100)
            .unwrap();
        assert_eq!(shallow.len(), 1);
        assert_eq!(shallow[0].entity, "function:a.rs::helper");

        // Suffix seed matching works like callers_of.
        let by_suffix = store.reachable("leaf", true, 8, 100).unwrap();
        assert_eq!(by_suffix.len(), 2);
    }

    #[test]
    fn reachable_page_paginates_by_offset() {
        let store = temp_store();
        let provenance = Provenance {
            source: "a.rs".to_string(),
            producer: "rust-call-graph".to_string(),
            ..Default::default()
        };
        // Star: hub calls a, b, c — callees of hub in entity order.
        for name in ["a", "b", "c"] {
            store
                .insert(&Fact::CallEdge {
                    caller: "function:a.rs::hub".to_string(),
                    callee_text: name.to_string(),
                    callee: Some(format!("function:a.rs::{name}")),
                    row: 0,
                    col: 0,
                    provenance: provenance.clone(),
                })
                .unwrap();
        }

        let (page1, next1) = store
            .reachable_page("function:a.rs::hub", false, 8, 2, 0)
            .unwrap();
        assert_eq!(page1.len(), 2);
        assert_eq!(next1, Some(2));
        let (page2, next2) = store
            .reachable_page("function:a.rs::hub", false, 8, 2, next1.unwrap())
            .unwrap();
        assert_eq!(page2.len(), 1);
        assert_eq!(next2, None);
        // Pages are disjoint and cover the full result set.
        let all = store
            .reachable("function:a.rs::hub", false, 8, 100)
            .unwrap();
        assert_eq!(all.len(), 3);
        let paged: Vec<_> = page1
            .iter()
            .chain(page2.iter())
            .map(|r| r.entity.as_str())
            .collect();
        let expected: Vec<_> = all.iter().map(|r| r.entity.as_str()).collect();
        assert_eq!(paged, expected);
    }

    #[test]
    fn reachable_build_walks_persisted_edges_both_directions() {
        // Roadmap 2E/E5 build-graph projection (AUDIT-STORE-002):
        // `strata reach --build` traverses persisted `build_edge`
        // facts in SQL; target names seed the walk through the
        // `name` column on `build_target` facts.
        use crate::build::project::{CanonicalTargetKind, EdgeKind};

        let store = temp_store();
        let provenance = Provenance {
            source: "Makefile".to_string(),
            producer: "build-model".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        let target = |name: &str| CanonicalTarget {
            id: format!("build-target:test:phony:{name}"),
            name: name.to_string(),
            kind: CanonicalTargetKind::Phony,
            sources: vec![],
            outputs: vec![],
            required_features: vec![],
            conditions: None,
            commands: vec![],
        };
        for name in ["a", "b", "c"] {
            store
                .insert(&Fact::CanonicalTarget {
                    project: "test".to_string(),
                    target: target(name),
                    provenance: provenance.clone(),
                })
                .unwrap();
        }
        let edge = |from: &str, to: &str| BuildEdge {
            kind: EdgeKind::DependsOn,
            from: format!("build-target:test:phony:{from}"),
            to: format!("build-target:test:phony:{to}"),
            conditions: None,
        };
        for (from, to) in [("a", "b"), ("b", "c")] {
            store
                .insert(&Fact::BuildEdge {
                    project: "test".to_string(),
                    edge: edge(from, to),
                    provenance: provenance.clone(),
                })
                .unwrap();
        }

        // Forward (dependencies): a -> b -> c, seeded by target name.
        let fwd = store.reachable_build("a", true, 8, 100).unwrap();
        assert_eq!(fwd.len(), 2);
        assert_eq!(fwd[0].entity, "build-target:test:phony:b");
        assert_eq!(fwd[0].depth, 1);
        assert_eq!(fwd[1].entity, "build-target:test:phony:c");
        assert_eq!(fwd[1].depth, 2);
        // Depth bound truncates the chain.
        let shallow = store.reachable_build("a", true, 1, 100).unwrap();
        assert_eq!(shallow.len(), 1);
        assert!(shallow.iter().all(|h| h.depth <= 1));
        // Reverse (dependents): c -> b -> a.
        let rev = store.reachable_build("c", false, 8, 100).unwrap();
        assert_eq!(rev.len(), 2);
        assert_eq!(rev[0].entity, "build-target:test:phony:b");
        assert_eq!(rev[0].depth, 1);
        assert_eq!(rev[1].entity, "build-target:test:phony:a");
        assert_eq!(rev[1].depth, 2);
        // Unknown entity seeds still return an empty (not error) walk.
        assert!(store
            .reachable_build("no-such-target", true, 8, 100)
            .unwrap()
            .is_empty());
        // Pagination matches `reachable_page`'s offset convention.
        let (page, next) = store.reachable_build_page("a", true, 8, 1, 0).unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(next, Some(1));
    }

    #[test]
    fn search_page_paginates_ranked_results() {
        let store = temp_store();
        let provenance = Provenance {
            source: "a.rs".to_string(),
            producer: "test".to_string(),
            ..Default::default()
        };
        for i in 0..5 {
            store
                .insert(&Fact::Symbol {
                    id: format!("sym{i}"),
                    name: "needle".to_string(),
                    kind: "function".to_string(),
                    file_path: "a.rs".to_string(),
                    provenance: provenance.clone(),
                })
                .unwrap();
        }
        let (p1, n1) = store.search_page("needle", 2, 0).unwrap();
        assert_eq!(p1.len(), 2);
        assert_eq!(n1, Some(2));
        let (p2, n2) = store.search_page("needle", 2, n1.unwrap()).unwrap();
        assert_eq!(p2.len(), 2);
        assert_eq!(n2, Some(4));
        let (p3, n3) = store.search_page("needle", 2, n2.unwrap()).unwrap();
        assert_eq!(p3.len(), 1);
        assert_eq!(n3, None);
        // `search` still returns the unpaginated prefix.
        assert_eq!(store.search("needle", 3).unwrap().len(), 3);
    }

    #[test]
    fn reachable_keyset_page_paginates() {
        let store = temp_store();
        let provenance = Provenance {
            source: "a.rs".to_string(),
            producer: "rust-call-graph".to_string(),
            ..Default::default()
        };
        for name in ["a", "b", "c"] {
            store
                .insert(&Fact::CallEdge {
                    caller: "function:a.rs::hub".to_string(),
                    callee_text: name.to_string(),
                    callee: Some(format!("function:a.rs::{name}")),
                    row: 0,
                    col: 0,
                    provenance: provenance.clone(),
                })
                .unwrap();
        }

        let (page1, cursor1) = store
            .reachable_keyset_page("function:a.rs::hub", false, 8, 2, None)
            .unwrap();
        assert_eq!(page1.len(), 2);
        let cursor1 = cursor1.expect("full page yields a cursor");
        let (page2, cursor2) = store
            .reachable_keyset_page("function:a.rs::hub", false, 8, 2, Some(&cursor1))
            .unwrap();
        assert_eq!(page2.len(), 1);
        assert!(cursor2.is_none());
        // Keyset pages cover the same ordered set as the unpaginated walk.
        let all = store
            .reachable("function:a.rs::hub", false, 8, 100)
            .unwrap();
        let paged: Vec<_> = page1
            .iter()
            .chain(page2.iter())
            .map(|r| r.entity.as_str())
            .collect();
        let expected: Vec<_> = all.iter().map(|r| r.entity.as_str()).collect();
        assert_eq!(paged, expected);
    }

    #[test]
    fn reachable_build_keyset_page_paginates() {
        use crate::build::project::{CanonicalTargetKind, EdgeKind};

        let store = temp_store();
        let provenance = Provenance {
            source: "Makefile".to_string(),
            producer: "build-model".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        let target = |name: &str| CanonicalTarget {
            id: format!("build-target:test:phony:{name}"),
            name: name.to_string(),
            kind: CanonicalTargetKind::Phony,
            sources: vec![],
            outputs: vec![],
            required_features: vec![],
            conditions: None,
            commands: vec![],
        };
        for name in ["a", "b", "c"] {
            store
                .insert(&Fact::CanonicalTarget {
                    project: "test".to_string(),
                    target: target(name),
                    provenance: provenance.clone(),
                })
                .unwrap();
        }
        let edge = |from: &str, to: &str| BuildEdge {
            kind: EdgeKind::DependsOn,
            from: format!("build-target:test:phony:{from}"),
            to: format!("build-target:test:phony:{to}"),
            conditions: None,
        };
        for (from, to) in [("a", "b"), ("b", "c")] {
            store
                .insert(&Fact::BuildEdge {
                    project: "test".to_string(),
                    edge: edge(from, to),
                    provenance: provenance.clone(),
                })
                .unwrap();
        }

        let (page1, cursor1) = store
            .reachable_build_keyset_page("a", true, 8, 1, None)
            .unwrap();
        assert_eq!(page1.len(), 1);
        assert_eq!(page1[0].entity, "build-target:test:phony:b");
        let (page2, cursor2) = store
            .reachable_build_keyset_page("a", true, 8, 1, cursor1.as_ref())
            .unwrap();
        assert_eq!(page2.len(), 1);
        assert_eq!(page2[0].entity, "build-target:test:phony:c");
        // A full page always emits a cursor; the page after the last
        // row comes back empty.
        let (page3, cursor3) = store
            .reachable_build_keyset_page("a", true, 8, 1, cursor2.as_ref())
            .unwrap();
        assert!(page3.is_empty());
        assert!(cursor3.is_none());
    }

    #[test]
    fn search_keyset_page_paginates_ranked_results() {
        let store = temp_store();
        let provenance = Provenance {
            source: "a.rs".to_string(),
            producer: "test".to_string(),
            ..Default::default()
        };
        for i in 0..5 {
            store
                .insert(&Fact::Symbol {
                    id: format!("sym{i}"),
                    name: "needle".to_string(),
                    kind: "function".to_string(),
                    file_path: "a.rs".to_string(),
                    provenance: provenance.clone(),
                })
                .unwrap();
        }
        let mut cursor = None;
        let mut seen = Vec::new();
        loop {
            let (page, next) = store.search_keyset_page("needle", 2, cursor).unwrap();
            assert!(page.len() <= 2);
            seen.extend(page.iter().map(|f| f.fact_type.clone()));
            match next {
                Some(c) => cursor = Some(c),
                None => break,
            }
        }
        assert_eq!(seen.len(), 5);
        // Keyset pages return the same set as the offset path.
        let offset_hits = store.search_page("needle", 10, 0).unwrap().0;
        assert_eq!(offset_hits.len(), 5);
    }

    #[test]
    fn inserts_and_queries_symbol_facts() {
        let store = temp_store();
        let provenance = Provenance {
            source: "src/main.rs".to_string(),
            producer: "rust-frontend".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };

        store
            .insert(&Fact::Symbol {
                id: "src/main.rs::main".to_string(),
                name: "main".to_string(),
                kind: "function".to_string(),
                file_path: "src/main.rs".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();

        let symbols = store.query_by_type("symbol").unwrap();
        assert_eq!(symbols.len(), 1);
        match &symbols[0] {
            Fact::Symbol { name, kind, .. } => {
                assert_eq!(name, "main");
                assert_eq!(kind, "function");
            }
            _ => panic!("expected symbol fact"),
        }
    }

    #[test]
    fn tracks_provenance() {
        let store = temp_store();
        let provenance = Provenance {
            source: "Makefile".to_string(),
            producer: "build-parser".to_string(),
            configuration: Some("PROFILE=debug".to_string()),
            assumptions: vec!["make variables expanded".to_string()],
            ..Default::default()
        };

        store
            .insert(&Fact::BuildTarget {
                name: "build".to_string(),
                makefile: "Makefile".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();

        let targets = store.query_by_type("build_target").unwrap();
        assert_eq!(targets.len(), 1);
        match &targets[0] {
            Fact::BuildTarget { provenance: p, .. } => {
                assert_eq!(p.source, "Makefile");
                assert_eq!(p.producer, "build-parser");
                assert_eq!(p.configuration, Some("PROFILE=debug".to_string()));
                assert_eq!(p.assumptions, vec!["make variables expanded".to_string()]);
            }
            _ => panic!("expected build_target fact"),
        }
    }

    #[test]
    fn inserts_and_queries_reaching_definition_facts() {
        let store = temp_store();
        let provenance = Provenance {
            source: "app/src/main.rs".to_string(),
            producer: "reaching-definitions".to_string(),
            configuration: None,
            assumptions: vec!["field accesses excluded".to_string()],
            ..Default::default()
        };

        store
            .insert(&Fact::ReachingDefinition {
                analysis: "reaching-definitions".to_string(),
                function: "main".to_string(),
                variable: "line".to_string(),
                use_row: 10,
                use_col: 12,
                reaching: vec![DefSite {
                    variable: "line".to_string(),
                    row: 9,
                    col: 13,
                }],
                provenance: provenance.clone(),
            })
            .unwrap();

        let facts = store.query_by_type("reaching_definition").unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::ReachingDefinition {
                analysis,
                function,
                variable,
                use_row,
                reaching,
                provenance: p,
                ..
            } => {
                assert_eq!(analysis, "reaching-definitions");
                assert_eq!(function, "main");
                assert_eq!(variable, "line");
                assert_eq!(*use_row, 10);
                assert_eq!(reaching.len(), 1);
                assert_eq!(reaching[0].row, 9);
                assert_eq!(p.producer, "reaching-definitions");
            }
            _ => panic!("expected reaching_definition fact"),
        }
    }

    #[test]
    fn inserts_and_queries_concept_classification_facts() {
        let store = temp_store();
        let provenance = Provenance {
            source: "data-transformer".to_string(),
            producer: "concept-engine".to_string(),
            configuration: None,
            assumptions: vec!["heuristic rules".to_string()],
            ..Default::default()
        };

        store
            .insert(&Fact::ConceptClassification {
                concept: "data-transformer".to_string(),
                concept_version: 1,
                entity_kind: "function".to_string(),
                entity_id: "function:app/src/lib.rs::transform_record".to_string(),
                entity_name: "transform_record".to_string(),
                verdict: "match".to_string(),
                evidence: "{\"supporting_hits\":3}".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();

        let facts = store.query_by_type("concept_classification").unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::ConceptClassification {
                concept,
                concept_version,
                entity_id,
                verdict,
                provenance: p,
                ..
            } => {
                assert_eq!(concept, "data-transformer");
                assert_eq!(*concept_version, 1);
                assert!(entity_id.contains("transform_record"));
                assert_eq!(verdict, "match");
                assert_eq!(p.producer, "concept-engine");
            }
            _ => panic!("expected concept_classification fact"),
        }
    }

    #[test]
    fn inserts_and_queries_concept_override_facts() {
        let store = temp_store();
        store
            .insert(&Fact::ConceptOverride {
                concept: "data-transformer".to_string(),
                entity_id: "function:app/src/lib.rs::transform_record".to_string(),
                verdict: "match".to_string(),
                note: Some("confirmed by maintainer".to_string()),
                provenance: Provenance {
                    source: "function:app/src/lib.rs::transform_record".to_string(),
                    producer: "human-confirmation".to_string(),
                    source_kind: Some(SourceKind::UserInput),
                    certainty: Certainty::Certain,
                    ..Default::default()
                },
            })
            .unwrap();

        let facts = store.query_by_type("concept_override").unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::ConceptOverride {
                concept,
                entity_id,
                verdict,
                note,
                provenance: p,
            } => {
                assert_eq!(concept, "data-transformer");
                assert!(entity_id.contains("transform_record"));
                assert_eq!(verdict, "match");
                assert_eq!(note.as_deref(), Some("confirmed by maintainer"));
                assert_eq!(p.producer, "human-confirmation");
                assert_eq!(p.source_kind, Some(SourceKind::UserInput));
                assert_eq!(p.certainty, Certainty::Certain);
            }
            _ => panic!("expected concept_override fact"),
        }
    }

    #[test]
    fn inserts_and_queries_use_def_chain_facts() {
        let store = temp_store();
        let provenance = Provenance {
            source: "app/src/lib.rs".to_string(),
            producer: "use-def-chains".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };

        store
            .insert(&Fact::UseDefChain {
                analysis: "use-def-chains".to_string(),
                function: "transform_record".to_string(),
                variable: "record".to_string(),
                def_row: 9,
                def_col: 4,
                uses: vec![
                    DefSite {
                        variable: "record".to_string(),
                        row: 12,
                        col: 20,
                    },
                    DefSite {
                        variable: "record".to_string(),
                        row: 15,
                        col: 8,
                    },
                ],
                provenance: provenance.clone(),
            })
            .unwrap();

        let facts = store.query_by_type("use_def_chain").unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::UseDefChain {
                analysis,
                function,
                variable,
                def_row,
                def_col,
                uses,
                provenance: p,
            } => {
                assert_eq!(analysis, "use-def-chains");
                assert_eq!(function, "transform_record");
                assert_eq!(variable, "record");
                assert_eq!(*def_row, 9);
                assert_eq!(*def_col, 4);
                assert_eq!(uses.len(), 2);
                assert_eq!(uses[0].row, 12);
                assert_eq!(uses[1].row, 15);
                assert_eq!(p.producer, "use-def-chains");
            }
            _ => panic!("expected use_def_chain fact"),
        }
    }

    #[test]
    fn inserts_and_queries_dead_store_facts() {
        let store = temp_store();
        let provenance = Provenance {
            source: "app/src/lib.rs".to_string(),
            producer: "dead-stores".to_string(),
            configuration: None,
            assumptions: vec!["may-liveness over CFG subset".to_string()],
            ..Default::default()
        };

        store
            .insert(&Fact::DeadStore {
                analysis: "dead-stores".to_string(),
                function: "transform_record".to_string(),
                variable: "tmp".to_string(),
                row: 14,
                col: 8,
                provenance: provenance.clone(),
            })
            .unwrap();

        let facts = store.query_by_type("dead_store").unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::DeadStore {
                analysis,
                function,
                variable,
                row,
                col,
                provenance: p,
            } => {
                assert_eq!(analysis, "dead-stores");
                assert_eq!(function, "transform_record");
                assert_eq!(variable, "tmp");
                assert_eq!(*row, 14);
                assert_eq!(*col, 8);
                assert_eq!(p.producer, "dead-stores");
            }
            _ => panic!("expected dead_store fact"),
        }
    }

    #[test]
    fn liveness_facts_round_trip_statement_sets() {
        let store = temp_store();
        let provenance = Provenance {
            source: "app/src/lib.rs".to_string(),
            producer: "liveness".to_string(),
            ..Default::default()
        };
        store
            .insert(&Fact::Liveness {
                analysis: "liveness".to_string(),
                function: "f".to_string(),
                block: 0,
                live_in: vec!["x".to_string()],
                live_out: vec![],
                stmts: vec![
                    StmtLive {
                        stmt: 0,
                        live_in: vec!["x".to_string()],
                        live_out: vec![],
                    },
                    StmtLive {
                        stmt: 1,
                        live_in: vec![],
                        live_out: vec![],
                    },
                ],
                provenance,
            })
            .unwrap();
        let facts = store.query_by_type("liveness").unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::Liveness { stmts, block, .. } => {
                assert_eq!(*block, 0);
                assert_eq!(stmts.len(), 2);
                assert_eq!(stmts[0].stmt, 0);
                assert_eq!(stmts[0].live_in, vec!["x".to_string()]);
            }
            _ => panic!("expected liveness fact"),
        }
    }

    #[test]
    fn liveness_fact_without_stmts_still_parses() {
        // Payloads written before statement-granularity liveness lack
        // the `stmts` key; import must tolerate them.
        let store = temp_store();
        store
            .import_facts(&[ExportedFact {
                fact_type: "liveness".to_string(),
                data: serde_json::json!({
                    "analysis": "liveness",
                    "function": "f",
                    "block": 3,
                    "live_in": ["a"],
                    "live_out": []
                })
                .to_string(),
                variant: None,
                schema_version: None,
                provenance: Provenance::default(),
            }])
            .unwrap();
        let facts = store.query_by_type("liveness").unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::Liveness { stmts, block, .. } => {
                assert_eq!(*block, 3);
                assert!(stmts.is_empty());
            }
            _ => panic!("expected liveness fact"),
        }
    }

    #[test]
    fn inserts_and_queries_available_variable_facts() {
        let store = temp_store();
        let provenance = Provenance {
            source: "app/src/lib.rs".to_string(),
            producer: "available-variables".to_string(),
            configuration: None,
            assumptions: vec!["must-analysis over CFG subset".to_string()],
            ..Default::default()
        };

        store
            .insert(&Fact::AvailableVariables {
                analysis: "available-variables".to_string(),
                function: "transform_record".to_string(),
                block: 2,
                available_in: vec!["record".to_string(), "raw".to_string()],
                available_out: vec!["record".to_string(), "raw".to_string(), "tmp".to_string()],
                provenance: provenance.clone(),
            })
            .unwrap();

        let facts = store.query_by_type("available_variables").unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::AvailableVariables {
                analysis,
                function,
                block,
                available_in,
                available_out,
                provenance: p,
            } => {
                assert_eq!(analysis, "available-variables");
                assert_eq!(function, "transform_record");
                assert_eq!(*block, 2);
                assert_eq!(available_in, &vec!["record".to_string(), "raw".to_string()]);
                assert_eq!(available_out.len(), 3);
                assert_eq!(p.producer, "available-variables");
            }
            _ => panic!("expected available_variables fact"),
        }
    }

    #[test]
    fn inserts_and_queries_available_definitions_facts() {
        let store = temp_store();
        let provenance = Provenance {
            source: "app/src/lib.rs".to_string(),
            producer: "available-definitions".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        store
            .insert(&Fact::AvailableDefinitions {
                analysis: "available-definitions".to_string(),
                function: "transform_record".to_string(),
                block: 1,
                available_in: vec![DefSite {
                    variable: "record".to_string(),
                    row: 4,
                    col: 8,
                }],
                available_out: vec![
                    DefSite {
                        variable: "record".to_string(),
                        row: 4,
                        col: 8,
                    },
                    DefSite {
                        variable: "raw".to_string(),
                        row: 9,
                        col: 12,
                    },
                ],
                provenance: provenance.clone(),
            })
            .unwrap();

        let facts = store.query_by_type("available_definitions").unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::AvailableDefinitions {
                analysis,
                function,
                block,
                available_in,
                available_out,
                provenance: p,
            } => {
                assert_eq!(analysis, "available-definitions");
                assert_eq!(function, "transform_record");
                assert_eq!(*block, 1);
                assert_eq!(available_in.len(), 1);
                assert_eq!(available_in[0].variable, "record");
                assert_eq!(available_out.len(), 2);
                assert_eq!(p.producer, "available-definitions");
            }
            _ => panic!("expected available_definitions fact"),
        }
    }

    #[test]
    fn inserts_and_queries_available_expression_facts() {
        let store = temp_store();
        let provenance = Provenance {
            source: "app/src/lib.rs".to_string(),
            producer: "available-expressions".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        let expr = crate::dataflow::Expr::Binary {
            op: crate::dataflow::BinOp::Add,
            lhs: Box::new(crate::dataflow::Expr::Var("x".to_string())),
            rhs: Box::new(crate::dataflow::Expr::Var("y".to_string())),
        };
        store
            .insert(&Fact::AvailableExpressions {
                analysis: "available-expressions".to_string(),
                function: "transform_record".to_string(),
                block: 2,
                available_in: vec![expr.clone()],
                available_out: vec![expr.clone()],
                recomputed: vec![crate::dataflow::ExprRecompute {
                    expr: expr.clone(),
                    row: 7,
                    col: 4,
                }],
                expr_uses: vec![crate::dataflow::ExprUseResult {
                    expr,
                    row: 3,
                    col: 1,
                    available: true,
                }],
                provenance: provenance.clone(),
            })
            .unwrap();

        let facts = store.query_by_type("available_expressions").unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::AvailableExpressions {
                analysis,
                function,
                block,
                available_in,
                available_out,
                recomputed,
                expr_uses,
                provenance: p,
            } => {
                assert_eq!(analysis, "available-expressions");
                assert_eq!(function, "transform_record");
                assert_eq!(*block, 2);
                assert_eq!(available_in.len(), 1);
                assert_eq!(available_out.len(), 1);
                assert_eq!(recomputed.len(), 1);
                assert_eq!(recomputed[0].row, 7);
                assert_eq!(expr_uses.len(), 1);
                assert!(expr_uses[0].available);
                assert_eq!(p.producer, "available-expressions");
            }
            _ => panic!("expected available_expressions fact"),
        }
    }

    #[test]
    fn inserts_and_queries_language_version_facts() {
        let store = temp_store();
        let provenance = Provenance {
            source: "Cargo.toml".to_string(),
            producer: "version-detection".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };

        store
            .insert(&Fact::LanguageVersion {
                name: "rust".to_string(),
                version: "2021".to_string(),
                kind: "language".to_string(),
                source_file: "Cargo.toml".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::LanguageVersion {
                name: "rust".to_string(),
                version: "1.80.0".to_string(),
                kind: "toolchain".to_string(),
                source_file: "rust-toolchain.toml".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();

        let facts = store.query_by_type("language_version").unwrap();
        assert_eq!(facts.len(), 2);
        match &facts[0] {
            Fact::LanguageVersion {
                name,
                version,
                kind,
                source_file,
                provenance: p,
            } => {
                assert_eq!(name, "rust");
                assert_eq!(version, "2021");
                assert_eq!(kind, "language");
                assert_eq!(source_file, "Cargo.toml");
                assert_eq!(p.producer, "version-detection");
            }
            _ => panic!("expected language_version fact"),
        }
        match &facts[1] {
            Fact::LanguageVersion { kind, version, .. } => {
                assert_eq!(kind, "toolchain");
                assert_eq!(version, "1.80.0");
            }
            _ => panic!("expected language_version fact"),
        }
    }

    #[test]
    fn inserts_and_queries_language_capability_facts() {
        let store = temp_store();
        let provenance = Provenance {
            source: "Cargo.toml".to_string(),
            producer: "version-detection".to_string(),
            ..Default::default()
        };
        store
            .insert(&Fact::LanguageCapability {
                language: "rust".to_string(),
                feature: "let-else".to_string(),
                since: "1.65".to_string(),
                availability: "available".to_string(),
                source_file: "Cargo.toml".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::LanguageCapability {
                language: "rust".to_string(),
                feature: "gen-blocks".to_string(),
                since: "1.88".to_string(),
                availability: "unknown".to_string(),
                source_file: "Cargo.toml".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();

        let facts = store.query_by_type("language_capability").unwrap();
        assert_eq!(facts.len(), 2);
        match &facts[0] {
            Fact::LanguageCapability {
                language,
                feature,
                since,
                availability,
                source_file,
                provenance: p,
            } => {
                assert_eq!(language, "rust");
                assert_eq!(feature, "let-else");
                assert_eq!(since, "1.65");
                assert_eq!(availability, "available");
                assert_eq!(source_file, "Cargo.toml");
                assert_eq!(p.producer, "version-detection");
            }
            _ => panic!("expected language_capability fact"),
        }
        // `name` index column carries "<language>/<feature>".
        let named = store
            .query_exported(&FactQuery {
                name: Some("rust/gen-blocks".to_string()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(named.len(), 1);
    }

    #[test]
    fn inserts_and_queries_dependency_version_facts() {
        let store = temp_store();
        let provenance = Provenance {
            source: "Cargo.lock".to_string(),
            producer: "dependency-detection".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        store
            .insert(&Fact::DependencyVersion {
                name: "serde".to_string(),
                version: "1.0.0".to_string(),
                ecosystem: "cargo".to_string(),
                source_file: "Cargo.lock".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();

        let facts = store.query_by_type("dependency_version").unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::DependencyVersion {
                name,
                version,
                ecosystem,
                source_file,
                provenance: p,
            } => {
                assert_eq!(name, "serde");
                assert_eq!(version, "1.0.0");
                assert_eq!(ecosystem, "cargo");
                assert_eq!(source_file, "Cargo.lock");
                assert_eq!(p.producer, "dependency-detection");
            }
            _ => panic!("expected dependency_version fact"),
        }
    }

    #[test]
    fn export_import_round_trips_all_fact_types() {
        let store = temp_store();
        let provenance = Provenance {
            source: "src/lib.rs".to_string(),
            producer: "rust-call-graph".to_string(),
            configuration: Some("PROFILE=debug".to_string()),
            assumptions: vec!["syntax-directed".to_string()],
            ..Default::default()
        };
        store
            .insert(&Fact::Symbol {
                id: "src/lib.rs::f".to_string(),
                name: "f".to_string(),
                kind: "function".to_string(),
                file_path: "src/lib.rs".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::CallEdge {
                caller: "src/lib.rs::f".to_string(),
                callee_text: "g".to_string(),
                callee: None,
                row: 1,
                col: 2,
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::CallCandidate {
                caller: "src/lib.rs::f".to_string(),
                callee_text: "g".to_string(),
                candidate: "src/lib.rs::g".to_string(),
                row: 1,
                col: 2,
                provenance: provenance.clone(),
            })
            .unwrap();

        let exported = store.export_facts().unwrap();
        assert_eq!(exported.len(), 3);
        assert_eq!(exported[0].fact_type, "symbol");
        assert_eq!(exported[1].fact_type, "call_edge");
        assert_eq!(exported[2].fact_type, "call_candidate");
        assert_eq!(
            exported[0].provenance.configuration,
            Some("PROFILE=debug".to_string())
        );

        // Import into a fresh store and verify identical query results.
        let other = temp_store();
        let n = other.import_facts(&exported).unwrap();
        assert_eq!(n, 3);
        assert_eq!(other.export_facts().unwrap(), exported);
        assert_eq!(other.query_by_type("symbol").unwrap().len(), 1);
        assert_eq!(other.query_by_type("call_edge").unwrap().len(), 1);
        assert_eq!(other.query_by_type("call_candidate").unwrap().len(), 1);
    }

    #[test]
    fn inserts_and_queries_call_edge_facts() {
        let store = temp_store();
        let provenance = Provenance {
            source: "app/src/lib.rs".to_string(),
            producer: "rust-call-graph".to_string(),
            configuration: None,
            assumptions: vec!["syntax-directed resolution".to_string()],
            ..Default::default()
        };

        store
            .insert(&Fact::CallEdge {
                caller: "app/src/lib.rs::transform_record".to_string(),
                callee_text: "crate::format::format_name".to_string(),
                callee: Some("app/src/format.rs::format_name".to_string()),
                row: 12,
                col: 13,
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::CallEdge {
                caller: "app/src/main.rs::main".to_string(),
                callee_text: "io::stdin".to_string(),
                callee: None,
                row: 8,
                col: 17,
                provenance: provenance.clone(),
            })
            .unwrap();

        let facts = store.query_by_type("call_edge").unwrap();
        assert_eq!(facts.len(), 2);
        match &facts[0] {
            Fact::CallEdge {
                caller,
                callee_text,
                callee,
                row,
                ..
            } => {
                assert!(caller.ends_with("transform_record"));
                assert_eq!(callee_text, "crate::format::format_name");
                assert!(callee.as_deref().unwrap().ends_with("format_name"));
                assert_eq!(*row, 12);
            }
            _ => panic!("expected call_edge fact"),
        }
        match &facts[1] {
            Fact::CallEdge { callee, .. } => assert_eq!(*callee, None),
            _ => panic!("expected call_edge fact"),
        }
    }

    #[test]
    fn queries_call_edges_by_endpoint() {
        let store = temp_store();
        let provenance = Provenance {
            source: "app/src/lib.rs".to_string(),
            producer: "rust-call-graph".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        store
            .insert(&Fact::CallEdge {
                caller: "app/src/lib.rs::f".to_string(),
                callee_text: "g".to_string(),
                callee: Some("app/src/lib.rs::g".to_string()),
                row: 1,
                col: 2,
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::CallEdge {
                caller: "app/src/lib.rs::h".to_string(),
                callee_text: "g".to_string(),
                callee: Some("app/src/lib.rs::g".to_string()),
                row: 3,
                col: 4,
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::CallEdge {
                caller: "app/src/lib.rs::f".to_string(),
                callee_text: "external".to_string(),
                callee: None,
                row: 5,
                col: 6,
                provenance: provenance.clone(),
            })
            .unwrap();

        let callers = store.callers_of("app/src/lib.rs::g").unwrap();
        assert_eq!(callers.len(), 2);
        assert!(callers.iter().all(|f| matches!(f, Fact::CallEdge { .. })));

        let callees = store.callees_of("app/src/lib.rs::f").unwrap();
        assert_eq!(callees.len(), 2);
        // Unresolved edges have no callee endpoint and never appear
        // in callers_of results.
        assert!(store
            .callers_of("app/src/lib.rs::external")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn call_edge_pages_paginate_by_keyset() {
        let store = temp_store();
        let provenance = Provenance {
            source: "app/src/lib.rs".to_string(),
            producer: "rust-call-graph".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        for caller in [
            "app/src/lib.rs::a",
            "app/src/lib.rs::b",
            "app/src/lib.rs::c",
        ] {
            store
                .insert(&Fact::CallEdge {
                    caller: caller.to_string(),
                    callee_text: "g".to_string(),
                    callee: Some("app/src/lib.rs::g".to_string()),
                    row: 1,
                    col: 2,
                    provenance: provenance.clone(),
                })
                .unwrap();
        }

        // Unbounded page returns everything, no cursor.
        let (all, cursor) = store
            .callers_of_page("app/src/lib.rs::g", None, None)
            .unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(cursor, None);

        // First limited page returns one row + cursor; following the
        // cursor walks the remaining rows in insertion order.
        let (page1, c1) = store
            .callers_of_page("app/src/lib.rs::g", None, Some(1))
            .unwrap();
        assert_eq!(page1.len(), 1);
        let c1 = c1.expect("full page emits cursor");
        let (page2, c2) = store
            .callers_of_page("app/src/lib.rs::g", Some(c1), Some(1))
            .unwrap();
        assert_eq!(page2.len(), 1);
        let c2 = c2.expect("full page emits cursor");
        let (page3, c3) = store
            .callers_of_page("app/src/lib.rs::g", Some(c2), Some(1))
            .unwrap();
        assert_eq!(page3.len(), 1);
        // The third page is also full (3 rows, limit 1), so it emits
        // a cursor; a fourth page is empty.
        let c3 = c3.expect("full page emits cursor");
        let (page4, _) = store
            .callers_of_page("app/src/lib.rs::g", Some(c3), Some(1))
            .unwrap();
        assert!(page4.is_empty());

        // Distinct callers across pages preserve insertion order.
        let names: Vec<String> = [page1, page2, page3]
            .into_iter()
            .flatten()
            .map(|f| match f {
                Fact::CallEdge { caller, .. } => caller,
                _ => panic!("expected call_edge"),
            })
            .collect();
        assert_eq!(
            names,
            vec![
                "app/src/lib.rs::a".to_string(),
                "app/src/lib.rs::b".to_string(),
                "app/src/lib.rs::c".to_string()
            ]
        );
    }

    #[test]
    fn migrates_and_backfills_call_edge_endpoints() {
        // Build a store with the pre-endpoint-columns schema, then
        // reopen through FactStore::open to exercise the migration.
        let path = std::env::temp_dir().join(format!(
            "strata-facts-migrate-{}-{}.db",
            std::process::id(),
            jiff::Timestamp::now().as_nanosecond()
        ));
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute(
                "CREATE TABLE facts (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    fact_type TEXT NOT NULL,
                    data TEXT NOT NULL,
                    source TEXT NOT NULL,
                    producer TEXT NOT NULL,
                    configuration TEXT,
                    assumptions TEXT,
                    variant TEXT,
                    created_at INTEGER NOT NULL
                )",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO facts (fact_type, data, source, producer, configuration, assumptions, variant, created_at)
                 VALUES ('call_edge', ?1, 'src/lib.rs', 'rust-call-graph', NULL, '[]', '{}', 0)",
                params![serde_json::json!({
                    "caller": "src/lib.rs::f",
                    "callee_text": "g",
                    "callee": "src/lib.rs::g",
                    "position": { "row": 1, "col": 2 }
                })
                .to_string()],
            )
            .unwrap();
        }

        let store = FactStore::open(&path).unwrap();
        let callers = store.callers_of("src/lib.rs::g").unwrap();
        assert_eq!(callers.len(), 1);
        let callees = store.callees_of("src/lib.rs::f").unwrap();
        assert_eq!(callees.len(), 1);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn import_populates_call_edge_endpoints() {
        let store = temp_store();
        let other = temp_store();
        let provenance = Provenance {
            source: "src/lib.rs".to_string(),
            producer: "rust-call-graph".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        other
            .insert(&Fact::CallEdge {
                caller: "src/lib.rs::f".to_string(),
                callee_text: "g".to_string(),
                callee: Some("src/lib.rs::g".to_string()),
                row: 1,
                col: 2,
                provenance,
            })
            .unwrap();
        let exported = other.export_facts().unwrap();
        store.import_facts(&exported).unwrap();
        assert_eq!(store.callers_of("src/lib.rs::g").unwrap().len(), 1);
        assert_eq!(store.callees_of("src/lib.rs::f").unwrap().len(), 1);
    }

    #[test]
    fn insert_and_query_filter_by_name_and_concept() {
        let store = temp_store();
        let provenance = Provenance {
            source: "src/lib.rs".to_string(),
            producer: "test".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        store
            .insert(&Fact::Symbol {
                id: "src/lib.rs::foo".to_string(),
                name: "foo".to_string(),
                kind: "function".to_string(),
                file_path: "src/lib.rs".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::Symbol {
                id: "src/lib.rs::bar".to_string(),
                name: "bar".to_string(),
                kind: "function".to_string(),
                file_path: "src/lib.rs".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::ConceptClassification {
                concept: "data-transformer".to_string(),
                concept_version: 1,
                entity_kind: "function".to_string(),
                entity_id: "src/lib.rs::foo".to_string(),
                entity_name: "foo".to_string(),
                verdict: "match".to_string(),
                evidence: "{}".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::ConceptOverride {
                concept: "data-transformer".to_string(),
                entity_id: "src/lib.rs::bar".to_string(),
                verdict: "rejected".to_string(),
                note: None,
                provenance: provenance.clone(),
            })
            .unwrap();
        // Non-indexed fact types leave both columns NULL.
        store
            .insert(&Fact::CallEdge {
                caller: "src/lib.rs::f".to_string(),
                callee_text: "g".to_string(),
                callee: Some("src/lib.rs::g".to_string()),
                row: 1,
                col: 2,
                provenance,
            })
            .unwrap();

        let by_name = store
            .query_exported(&FactQuery {
                name: Some("foo".to_string()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(by_name.len(), 1);
        assert_eq!(by_name[0].fact_type, "symbol");
        assert!(by_name[0].data.contains("\"foo\""));

        let by_concept = store
            .query_exported(&FactQuery {
                concept: Some("data-transformer".to_string()),
                ..Default::default()
            })
            .unwrap();
        // Classification + override share the concept column.
        assert_eq!(by_concept.len(), 2);
        assert!(by_concept.iter().all(|f| matches!(
            f.fact_type.as_str(),
            "concept_classification" | "concept_override"
        )));

        // Combined filters still apply.
        let both = store
            .query_exported(&FactQuery {
                fact_type: Some("symbol".to_string()),
                name: Some("bar".to_string()),
                concept: Some("data-transformer".to_string()),
                ..Default::default()
            })
            .unwrap();
        assert!(both.is_empty());
    }

    #[test]
    fn import_populates_name_and_concept_columns() {
        let store = temp_store();
        let other = temp_store();
        let provenance = Provenance {
            source: "src/lib.rs".to_string(),
            producer: "test".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        other
            .insert(&Fact::Symbol {
                id: "src/lib.rs::foo".to_string(),
                name: "foo".to_string(),
                kind: "function".to_string(),
                file_path: "src/lib.rs".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        other
            .insert(&Fact::ConceptClassification {
                concept: "io-handler".to_string(),
                concept_version: 1,
                entity_kind: "function".to_string(),
                entity_id: "src/lib.rs::foo".to_string(),
                entity_name: "foo".to_string(),
                verdict: "candidate".to_string(),
                evidence: "{}".to_string(),
                provenance,
            })
            .unwrap();
        store.import_facts(&other.export_facts().unwrap()).unwrap();
        assert_eq!(
            store
                .query_exported(&FactQuery {
                    name: Some("foo".to_string()),
                    ..Default::default()
                })
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            store
                .query_exported(&FactQuery {
                    concept: Some("io-handler".to_string()),
                    ..Default::default()
                })
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn name_concept_columns_backfill_on_open() {
        // A store predating the name/concept columns gets them added
        // and backfilled from JSON payloads on open.
        let path = std::env::temp_dir().join(format!(
            "strata-facts-nameconcept-{}-{}.db",
            std::process::id(),
            jiff::Timestamp::now().as_nanosecond()
        ));
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute(
                "CREATE TABLE facts (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    fact_type TEXT NOT NULL,
                    data TEXT NOT NULL,
                    source TEXT NOT NULL,
                    producer TEXT NOT NULL,
                    configuration TEXT,
                    assumptions TEXT,
                    variant TEXT,
                    created_at INTEGER NOT NULL
                )",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO facts (fact_type, data, source, producer, configuration, assumptions, variant, created_at)
                 VALUES ('symbol', ?1, 'src/lib.rs', 'test', NULL, '[]', '{}', 0)",
                params![serde_json::json!({
                    "id": "src/lib.rs::foo",
                    "name": "foo",
                    "kind": "function",
                    "file_path": "src/lib.rs"
                })
                .to_string()],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO facts (fact_type, data, source, producer, configuration, assumptions, variant, created_at)
                 VALUES ('concept_classification', ?1, 'src/lib.rs', 'concept-engine', NULL, '[]', '{}', 0)",
                params![serde_json::json!({
                    "concept": "retry-policy",
                    "concept_version": 1,
                    "entity": { "kind": "function", "id": "src/lib.rs::foo", "name": "foo" },
                    "verdict": "match",
                    "evidence": {}
                })
                .to_string()],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO facts (fact_type, data, source, producer, configuration, assumptions, variant, created_at)
                 VALUES ('import', ?1, 'src/lib.rs', 'entities', NULL, '[]', '{}', 0)",
                params![serde_json::json!({
                    "file_path": "src/lib.rs",
                    "module": "std::fmt",
                    "names": ["Debug"],
                    "level": 0,
                    "wildcard": false,
                    "position": { "row": 0, "col": 0 }
                })
                .to_string()],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO facts (fact_type, data, source, producer, configuration, assumptions, variant, created_at)
                 VALUES ('dependency_version', ?1, 'Cargo.lock', 'versions', NULL, '[]', '{}', 0)",
                params![serde_json::json!({
                    "name": "serde",
                    "version": "1.0.0",
                    "ecosystem": "cargo",
                    "source_file": "Cargo.lock"
                })
                .to_string()],
            )
            .unwrap();
        }

        let store = FactStore::open(&path).unwrap();
        assert_eq!(
            store
                .query_exported(&FactQuery {
                    name: Some("foo".to_string()),
                    ..Default::default()
                })
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            store
                .query_exported(&FactQuery {
                    concept: Some("retry-policy".to_string()),
                    ..Default::default()
                })
                .unwrap()
                .len(),
            1
        );
        // The module/ecosystem/diag_kind migration backfills the new
        // lookup columns (and `name` for version facts) on open.
        assert_eq!(
            store
                .query_exported(&FactQuery {
                    module: Some("std::fmt".to_string()),
                    ..Default::default()
                })
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            store
                .query_exported(&FactQuery {
                    ecosystem: Some("cargo".to_string()),
                    ..Default::default()
                })
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            store
                .query_exported(&FactQuery {
                    name: Some("serde".to_string()),
                    ..Default::default()
                })
                .unwrap()
                .len(),
            1
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn lookup_columns_cover_import_version_build_and_diagnostic_facts() {
        // Roadmap 2.3: normalized lookup columns beyond symbol/concept —
        // import module, dependency ecosystem, diagnostic kind, and
        // name indexing for build targets and version facts.
        let store = temp_store();
        let provenance = Provenance {
            source: "src/lib.rs".to_string(),
            producer: "test".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        store
            .insert(&Fact::Import {
                file_path: "src/lib.rs".to_string(),
                module: "std::fmt".to_string(),
                alias: None,
                names: vec!["Debug".to_string()],
                level: 0,
                wildcard: false,
                row: 0,
                col: 0,
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::Import {
                file_path: "src/lib.rs".to_string(),
                module: "serde".to_string(),
                alias: None,
                names: vec!["Serialize".to_string()],
                level: 0,
                wildcard: false,
                row: 1,
                col: 0,
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::DependencyVersion {
                name: "serde".to_string(),
                version: "1.0.0".to_string(),
                ecosystem: "cargo".to_string(),
                source_file: "Cargo.lock".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::LanguageVersion {
                name: "rust".to_string(),
                version: "1.85".to_string(),
                kind: "language".to_string(),
                source_file: "Cargo.toml".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::BuildTarget {
                name: "build".to_string(),
                makefile: "Makefile".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::Diagnostic {
                diagnostic: crate::diagnostics::Diagnostic::new(
                    crate::diagnostics::DiagnosticKind::ParseError,
                    crate::diagnostics::Severity::Error,
                    "unexpected token",
                    "src/lib.rs",
                    3,
                    4,
                    "test",
                ),
                provenance,
            })
            .unwrap();

        let count = |q: FactQuery| store.query_exported(&q).unwrap().len();
        assert_eq!(
            count(FactQuery {
                module: Some("std::fmt".to_string()),
                ..Default::default()
            }),
            1
        );
        assert_eq!(
            count(FactQuery {
                fact_type: Some("import".to_string()),
                module: Some("serde".to_string()),
                ..Default::default()
            }),
            1
        );
        assert_eq!(
            count(FactQuery {
                ecosystem: Some("cargo".to_string()),
                ..Default::default()
            }),
            1
        );
        assert_eq!(
            count(FactQuery {
                diag_kind: Some("parse_error".to_string()),
                ..Default::default()
            }),
            1
        );
        // `name` now indexes build targets and version facts too.
        for (name, fact_type) in [
            ("serde", "dependency_version"),
            ("rust", "language_version"),
            ("build", "build_target"),
        ] {
            let rows = store
                .query_exported(&FactQuery {
                    name: Some(name.to_string()),
                    ..Default::default()
                })
                .unwrap();
            assert_eq!(rows.len(), 1, "name={name}");
            assert_eq!(rows[0].fact_type, fact_type);
        }
        // Filters combine with AND semantics.
        assert_eq!(
            count(FactQuery {
                name: Some("serde".to_string()),
                ecosystem: Some("npm".to_string()),
                ..Default::default()
            }),
            0
        );
    }

    #[test]
    fn inserts_and_queries_reference_facts() {
        // Roadmap 2E/E2: `reference` facts record non-declaration name
        // occurrences; `text` is indexed under the `name` column.
        let store = temp_store();
        let provenance = Provenance {
            source: "src/lib.rs".to_string(),
            producer: "strata entities".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        store
            .insert(&Fact::Reference {
                kind: "call".to_string(),
                text: "format".to_string(),
                file_path: "src/lib.rs".to_string(),
                row: 3,
                col: 4,
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::Reference {
                kind: "import".to_string(),
                text: "std::fmt".to_string(),
                file_path: "src/lib.rs".to_string(),
                row: 0,
                col: 0,
                provenance,
            })
            .unwrap();

        let rows = store
            .query_exported(&FactQuery {
                fact_type: Some("reference".to_string()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(rows.len(), 2);
        // `name` indexes the referent text.
        let by_name = store
            .query_exported(&FactQuery {
                name: Some("format".to_string()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(by_name.len(), 1);
        assert_eq!(by_name[0].fact_type, "reference");
        // Round-trip through typed deserialization.
        let facts = store.query_by_type("reference").unwrap();
        assert!(facts.iter().any(|f| matches!(
            f,
            Fact::Reference {
                kind,
                text,
                row: 3,
                ..
            } if kind == "call" && text == "format"
        )));
    }

    #[test]
    fn inserts_and_queries_comment_facts() {
        // Capability catalog X18: `comment` facts carry raw comment
        // text plus the attributed entity for archaeology queries.
        let store = temp_store();
        let provenance = Provenance {
            source: "src/lib.rs".to_string(),
            producer: "strata entities".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        store
            .insert(&Fact::Comment {
                file_path: "src/lib.rs".to_string(),
                row: 3,
                col: 4,
                text: "// TODO: fix later".to_string(),
                entity: Some("foo".to_string()),
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::Comment {
                file_path: "src/lib.rs".to_string(),
                row: 9,
                col: 0,
                text: "/* file note */".to_string(),
                entity: None,
                provenance,
            })
            .unwrap();

        let facts = store.query_by_type("comment").unwrap();
        assert_eq!(facts.len(), 2);
        assert!(facts.iter().any(|f| matches!(
            f,
            Fact::Comment {
                row: 3,
                entity: Some(e),
                ..
            } if e == "foo"
        )));
        assert!(facts.iter().any(|f| matches!(
            f,
            Fact::Comment {
                row: 9,
                entity: None,
                ..
            }
        )));
    }

    #[test]
    fn function_summary_facts_round_trip() {
        // Roadmap 2D/D4: `function_summary` facts persist
        // interprocedural constant summaries; `function` feeds the
        // function lookup column.
        use crate::dataflow::{ConstValue, InterproceduralSummary, SummaryCell, SummaryParam};

        let store = temp_store();
        let provenance = Provenance {
            source: "src/lib.rs".to_string(),
            producer: "interprocedural-summaries".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        let summary = InterproceduralSummary {
            function: "T::m".to_string(),
            entity: Some("function:t.rs::T::m".to_string()),
            params: vec![
                SummaryParam {
                    name: "self".to_string(),
                    cell: SummaryCell::Const(ConstValue::Int(1)),
                },
                SummaryParam {
                    name: "a".to_string(),
                    cell: SummaryCell::Overdefined,
                },
            ],
            returns: SummaryCell::Const(ConstValue::Int(2)),
            call_sites: 3,
        };
        store
            .insert(&Fact::FunctionSummary {
                analysis: "interprocedural-summaries".to_string(),
                function: "T::m".to_string(),
                summary,
                unresolved_calls: 4,
                ambiguous_calls: 1,
                provenance,
            })
            .unwrap();

        let facts = store.query_by_type("function_summary").unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::FunctionSummary {
                analysis,
                function,
                summary,
                unresolved_calls,
                ambiguous_calls,
                ..
            } => {
                assert_eq!(analysis, "interprocedural-summaries");
                assert_eq!(function, "T::m");
                assert_eq!(summary.params.len(), 2);
                assert_eq!(
                    summary.params[0].cell,
                    SummaryCell::Const(ConstValue::Int(1))
                );
                assert_eq!(summary.returns, SummaryCell::Const(ConstValue::Int(2)));
                assert_eq!(summary.call_sites, 3);
                assert_eq!(*unresolved_calls, 4);
                assert_eq!(*ambiguous_calls, 1);
            }
            other => panic!("expected function_summary fact, got {other:?}"),
        }
    }

    #[test]
    fn function_effects_facts_round_trip() {
        // Roadmap 2D/D6 item 5: `function_effects` facts persist
        // effect-analysis summaries; `function` feeds the function
        // lookup column.
        use crate::dataflow::{EffectKind, EffectSite, FunctionEffects};

        let store = temp_store();
        let provenance = Provenance {
            source: "src/lib.rs".to_string(),
            producer: "effect-analysis".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        let effects = FunctionEffects {
            function: "T::m".to_string(),
            entity: Some("function:t.rs::T::m".to_string()),
            deferred: false,
            effects: vec![EffectKind::Io, EffectKind::Lock],
            direct: vec![EffectKind::Io],
            sites: vec![EffectSite {
                callee: "open".to_string(),
                kinds: vec![EffectKind::Io],
                pos: crate::dataflow::SourcePos { row: 3, col: 5 },
            }],
            sites_truncated: false,
            propagated_from: vec!["helper".to_string()],
        };
        store
            .insert(&Fact::FunctionEffects {
                analysis: "effect-analysis".to_string(),
                function: "T::m".to_string(),
                effects,
                unresolved_calls: 4,
                ambiguous_calls: 1,
                provenance,
            })
            .unwrap();

        let facts = store.query_by_type("function_effects").unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::FunctionEffects {
                analysis,
                function,
                effects,
                unresolved_calls,
                ambiguous_calls,
                ..
            } => {
                assert_eq!(analysis, "effect-analysis");
                assert_eq!(function, "T::m");
                assert_eq!(effects.function, "T::m");
                assert_eq!(effects.entity.as_deref(), Some("function:t.rs::T::m"));
                assert_eq!(effects.effects, vec![EffectKind::Io, EffectKind::Lock]);
                assert_eq!(effects.direct, vec![EffectKind::Io]);
                assert_eq!(effects.sites.len(), 1);
                assert_eq!(effects.sites[0].callee, "open");
                assert_eq!(effects.sites[0].pos.row, 3);
                assert!(!effects.sites_truncated);
                assert_eq!(effects.propagated_from, vec!["helper".to_string()]);
                assert_eq!(*unresolved_calls, 4);
                assert_eq!(*ambiguous_calls, 1);
            }
            other => panic!("expected function_effects fact, got {other:?}"),
        }
    }

    #[test]
    fn tags_and_queries_facts_by_variant() {
        let store = temp_store();
        let provenance = Provenance {
            source: "src/lib.rs".to_string(),
            producer: "rust-frontend".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        let linux = Variant::platform("x86_64-unknown-linux-gnu").with_feature("serde");
        let windows = Variant::platform("x86_64-pc-windows-msvc");

        for variant in [&linux, &windows] {
            store
                .insert_with_variant(
                    &Fact::Symbol {
                        id: format!("{}::f", variant.to_canonical_string()),
                        name: "f".to_string(),
                        kind: "function".to_string(),
                        file_path: "src/lib.rs".to_string(),
                        provenance: provenance.clone(),
                    },
                    variant,
                )
                .unwrap();
        }
        store
            .insert(&Fact::Symbol {
                id: "agnostic::g".to_string(),
                name: "g".to_string(),
                kind: "function".to_string(),
                file_path: "src/lib.rs".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();

        assert_eq!(store.query_by_type("symbol").unwrap().len(), 3);
        assert_eq!(
            store
                .query_by_type_for_variant("symbol", &linux)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            store
                .query_by_type_for_variant("symbol", &windows)
                .unwrap()
                .len(),
            1
        );
        // The agnostic query matches only the agnostic row: the
        // platform-constrained rows are stored under their own variants.
        assert_eq!(
            store
                .query_by_type_for_variant("symbol", &Variant::agnostic())
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn query_by_type_for_configuration_uses_variant_satisfaction() {
        let store = temp_store();
        let provenance = Provenance {
            source: "src/lib.rs".to_string(),
            producer: "rust-frontend".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        let insert = |name: &str, variant: &Variant| {
            store
                .insert_with_variant(
                    &Fact::Symbol {
                        id: format!("src/lib.rs::{name}"),
                        name: name.to_string(),
                        kind: "function".to_string(),
                        file_path: "src/lib.rs".to_string(),
                        provenance: provenance.clone(),
                    },
                    variant,
                )
                .unwrap();
        };

        insert(
            "linux_serde",
            &Variant::platform("linux").with_feature("serde"),
        );
        insert("linux_any", &Variant::platform("linux"));
        insert("windows", &Variant::platform("windows"));
        insert(
            "debug_only",
            &Variant::platform("linux").with_build_type("debug"),
        );
        insert("agnostic", &Variant::agnostic());

        // Simulate a row written before the variant column existed.
        let legacy_id = store
            .insert_with_variant(
                &Fact::Symbol {
                    id: "src/lib.rs::legacy".to_string(),
                    name: "legacy".to_string(),
                    kind: "function".to_string(),
                    file_path: "src/lib.rs".to_string(),
                    provenance: provenance.clone(),
                },
                &Variant::agnostic(),
            )
            .unwrap();
        store
            .conn
            .execute(
                "UPDATE facts SET variant = NULL WHERE id = ?1",
                rusqlite::params![legacy_id],
            )
            .unwrap();

        let configuration = Variant::platform("linux")
            .with_build_type("release")
            .with_feature("serde")
            .with_feature("extra")
            .with_version("rust", "1.85");
        let names: Vec<String> = store
            .query_by_type_for_configuration("symbol", &configuration)
            .unwrap()
            .into_iter()
            .map(|fact| match fact {
                Fact::Symbol { name, .. } => name,
                _ => panic!("expected symbol fact"),
            })
            .collect();

        assert!(names.contains(&"linux_serde".to_string()));
        assert!(names.contains(&"linux_any".to_string()));
        assert!(names.contains(&"agnostic".to_string()));
        assert!(names.contains(&"legacy".to_string()));
        assert!(!names.contains(&"windows".to_string()));
        assert!(!names.contains(&"debug_only".to_string()));

        // An agnostic configuration only admits facts that hold everywhere.
        let names: Vec<String> = store
            .query_by_type_for_configuration("symbol", &Variant::agnostic())
            .unwrap()
            .into_iter()
            .map(|fact| match fact {
                Fact::Symbol { name, .. } => name,
                _ => panic!("expected symbol fact"),
            })
            .collect();
        assert_eq!(names, vec!["agnostic".to_string(), "legacy".to_string()]);
    }

    #[test]
    fn query_by_type_for_configuration_rejects_malformed_variant() {
        let store = temp_store();
        let id = store
            .insert_with_variant(
                &Fact::Symbol {
                    id: "src/lib.rs::f".to_string(),
                    name: "f".to_string(),
                    kind: "function".to_string(),
                    file_path: "src/lib.rs".to_string(),
                    provenance: Provenance {
                        source: "src/lib.rs".to_string(),
                        producer: "rust-frontend".to_string(),
                        configuration: None,
                        assumptions: vec![],
                        ..Default::default()
                    },
                },
                &Variant::agnostic(),
            )
            .unwrap();
        store
            .conn
            .execute(
                "UPDATE facts SET variant = 'not json' WHERE id = ?1",
                rusqlite::params![id],
            )
            .unwrap();

        assert!(store
            .query_by_type_for_configuration("symbol", &Variant::agnostic())
            .is_err());
    }

    #[test]
    fn migrates_stores_without_variant_column() {
        // Simulate a store created before the variant column existed.
        let path = std::env::temp_dir().join(format!("strata-migrate-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute(
                "CREATE TABLE facts (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    fact_type TEXT NOT NULL,
                    data TEXT NOT NULL,
                    source TEXT NOT NULL,
                    producer TEXT NOT NULL,
                    configuration TEXT,
                    assumptions TEXT,
                    created_at INTEGER NOT NULL
                )",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO facts (fact_type, data, source, producer, configuration, assumptions, created_at)
                 VALUES ('file', '{\"path\":\"a.rs\",\"language\":\"Rust\"}', 'scan', 'strata scan', NULL, '[]', 0)",
                [],
            )
            .unwrap();
        }

        let store = FactStore::open(&path).unwrap();
        // Legacy rows have no variant tag: the unfiltered query sees them,
        // and the agnostic variant query matches them.
        assert_eq!(store.query_by_type("file").unwrap().len(), 1);
        assert_eq!(
            store
                .query_by_type_for_variant("file", &Variant::agnostic())
                .unwrap()
                .len(),
            1
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn migrates_stores_without_evidence_envelope_columns() {
        // Simulate a store created before the evidence-envelope columns
        // (certainty/producer_version/revision/source_kind/derived_from/
        // schema_version) existed: it has variant + endpoint columns but
        // none of the envelope fields.
        let path =
            std::env::temp_dir().join(format!("strata-migrate-env-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute(
                "CREATE TABLE facts (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    fact_type TEXT NOT NULL,
                    data TEXT NOT NULL,
                    source TEXT NOT NULL,
                    producer TEXT NOT NULL,
                    configuration TEXT,
                    assumptions TEXT,
                    variant TEXT,
                    caller TEXT,
                    callee TEXT,
                    function TEXT,
                    created_at INTEGER NOT NULL
                )",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO facts (fact_type, data, source, producer, configuration, assumptions, variant, created_at)
                 VALUES ('file', '{\"path\":\"a.rs\",\"language\":\"Rust\"}', 'scan', 'strata scan', NULL, '[]', '{}', 0)",
                [],
            )
            .unwrap();
        }

        let store = FactStore::open(&path).unwrap();
        let facts = store.query_by_type("file").unwrap();
        assert_eq!(facts.len(), 1);
        let Fact::File { provenance, .. } = &facts[0] else {
            panic!("expected file fact");
        };
        // Legacy rows read back with unspecified envelope fields.
        assert_eq!(provenance.certainty, Certainty::Unknown);
        assert_eq!(provenance.producer_version, None);
        assert_eq!(provenance.revision, None);
        assert_eq!(provenance.source_kind, None);
        assert!(provenance.derived_from.is_empty());
        // New inserts stamp the strata version and current schema.
        store
            .insert(&Fact::File {
                path: "b.rs".to_string(),
                language: "Rust".to_string(),
                provenance: Provenance {
                    source: "scan".to_string(),
                    producer: "strata scan".to_string(),
                    configuration: None,
                    assumptions: vec![],
                    certainty: Certainty::Likely,
                    ..Default::default()
                },
            })
            .unwrap();
        let exported = store.export_facts().unwrap();
        let new_row = exported
            .iter()
            .find(|f| f.fact_type == "file" && f.data.contains("b.rs"))
            .unwrap();
        assert_eq!(new_row.schema_version, Some(FACT_SCHEMA_VERSION));
        assert_eq!(new_row.provenance.certainty, Certainty::Likely);
        assert!(new_row.provenance.producer_version.is_some());
        // Export/import round-trips the envelope fields.
        let dst = FactStore::open(std::path::Path::new(":memory:")).unwrap();
        dst.import_facts(&exported).unwrap();
        let re = dst.export_facts().unwrap();
        assert_eq!(re.len(), exported.len());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn stamps_user_version_after_migrations() {
        let store = temp_store();
        let version: u32 = store
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version as usize, MIGRATIONS.len());
        // Reopening is a no-op: the stamped version short-circuits.
        drop(store);
    }

    #[test]
    fn fact_types_lists_distinct_types() {
        let store = temp_store();
        assert!(store.fact_types().unwrap().is_empty());
        let provenance = Provenance {
            source: "src/lib.rs".to_string(),
            producer: "rust-frontend".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        store
            .insert(&Fact::File {
                path: "a.rs".to_string(),
                language: "Rust".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::File {
                path: "b.rs".to_string(),
                language: "Rust".to_string(),
                provenance,
            })
            .unwrap();
        assert_eq!(store.fact_types().unwrap(), vec!["file".to_string()]);
    }

    #[test]
    fn import_rejects_malformed_variant() {
        let store = temp_store();
        let bad = ExportedFact {
            fact_type: "file".to_string(),
            data: r#"{"path":"a.rs","language":"Rust"}"#.to_string(),
            variant: Some("not json".to_string()),
            schema_version: None,
            provenance: Provenance {
                source: "s".to_string(),
                producer: "p".to_string(),
                configuration: None,
                assumptions: vec![],
                ..Default::default()
            },
        };
        assert!(store.import_facts(&[bad]).is_err());
        assert!(store.fact_types().unwrap().is_empty());

        // A valid canonical string is normalized on import.
        let good = ExportedFact {
            fact_type: "file".to_string(),
            data: r#"{"path":"a.rs","language":"Rust"}"#.to_string(),
            variant: Some(r#"{"features":["b","a"],"platform":"linux"}"#.to_string()),
            schema_version: None,
            provenance: Provenance {
                source: "s".to_string(),
                producer: "p".to_string(),
                configuration: None,
                assumptions: vec![],
                ..Default::default()
            },
        };
        store.import_facts(&[good]).unwrap();
        let exported = store.export_facts().unwrap();
        assert_eq!(
            exported[0].variant.as_deref(),
            Some(r#"{"features":["a","b"],"platform":"linux"}"#)
        );
    }

    #[test]
    fn export_import_preserves_variant() {
        let store = temp_store();
        let provenance = Provenance {
            source: "src/lib.rs".to_string(),
            producer: "rust-frontend".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        let variant = Variant::platform("linux").with_build_type("release");
        store
            .insert_with_variant(
                &Fact::File {
                    path: "src/lib.rs".to_string(),
                    language: "Rust".to_string(),
                    provenance,
                },
                &variant,
            )
            .unwrap();

        let exported = store.export_facts().unwrap();
        assert_eq!(
            exported[0].variant.as_deref(),
            Some(variant.to_canonical_string().as_str())
        );

        let dst = temp_store();
        dst.import_facts(&exported).unwrap();
        assert_eq!(
            dst.query_by_type_for_variant("file", &variant)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            dst.query_by_type_for_variant("file", &Variant::agnostic())
                .unwrap()
                .len(),
            0
        );
    }

    fn file_fact(source: &str, producer: &str) -> Fact {
        Fact::File {
            path: "src/lib.rs".to_string(),
            language: "Rust".to_string(),
            provenance: Provenance {
                source: source.to_string(),
                producer: producer.to_string(),
                configuration: None,
                assumptions: vec![],
                ..Default::default()
            },
        }
    }

    #[test]
    fn delete_for_source_removes_exact_and_descendant_sources() {
        let store = temp_store();
        store
            .insert(&file_fact("src/lib.rs", "rust-frontend"))
            .unwrap();
        store
            .insert(&file_fact("src/lib.rs", "rust-frontend"))
            .unwrap();
        store
            .insert(&file_fact("src/other.rs", "rust-frontend"))
            .unwrap();
        // Directory-scope deletion removes every file beneath it.
        store
            .insert(&file_fact("src/nested/deep.rs", "rust-frontend"))
            .unwrap();

        let deleted = store
            .delete_for_source("rust-frontend", "src/lib.rs")
            .unwrap();
        assert_eq!(deleted, 2);
        // A directory source removes descendants but not siblings.
        let deleted = store.delete_for_source("rust-frontend", "src").unwrap();
        assert_eq!(deleted, 2);
        assert_eq!(store.query_by_type("file").unwrap().len(), 0);
    }

    #[test]
    fn delete_for_source_is_scoped_by_producer() {
        let store = temp_store();
        store
            .insert(&file_fact("src/lib.rs", "producer-a"))
            .unwrap();
        store
            .insert(&file_fact("src/lib.rs", "producer-b"))
            .unwrap();

        let deleted = store.delete_for_source("producer-a", "src/lib.rs").unwrap();
        assert_eq!(deleted, 1);
        let remaining = store.query_by_type("file").unwrap();
        assert_eq!(remaining.len(), 1);
        match &remaining[0] {
            Fact::File { provenance, .. } => assert_eq!(provenance.producer, "producer-b"),
            _ => panic!("expected file fact"),
        }
    }

    #[test]
    fn invalidation_index_exists() {
        let store = temp_store();
        let mut stmt = store.conn.prepare("PRAGMA index_list(facts)").unwrap();
        let names: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<SqliteResult<Vec<_>>>()
            .unwrap();
        assert!(names.iter().any(|n| n == "idx_producer_source"));
        assert!(names.iter().any(|n| n == "idx_variant"));
    }

    #[test]
    fn delete_for_source_escapes_like_wildcards() {
        let store = temp_store();
        store.insert(&file_fact("weird%dir/file.rs", "p")).unwrap();
        store.insert(&file_fact("weirdXdir/file.rs", "p")).unwrap();

        // The literal `%` in the source must not act as a wildcard.
        let deleted = store.delete_for_source("p", "weird%dir").unwrap();
        assert_eq!(deleted, 1);
        assert_eq!(store.query_by_type("file").unwrap().len(), 1);
    }

    #[test]
    fn input_digests_roundtrip_and_scope() {
        let store = temp_store();
        assert!(store.input_digests("dataflow.analyze").unwrap().is_empty());

        store
            .put_input_digest("dataflow.analyze", "src/a.rs", "d1")
            .unwrap();
        store
            .put_input_digest("dataflow.analyze", "src/b.rs", "d2")
            .unwrap();
        store
            .put_input_digest("other.scope", "src/a.rs", "d3")
            .unwrap();

        let digests = store.input_digests("dataflow.analyze").unwrap();
        assert_eq!(digests.len(), 2);
        assert_eq!(digests["src/a.rs"], "d1");
        assert_eq!(digests["src/b.rs"], "d2");

        // put replaces; delete removes only its own scope+source.
        store
            .put_input_digest("dataflow.analyze", "src/a.rs", "d1b")
            .unwrap();
        store
            .delete_input_digest("dataflow.analyze", "src/a.rs")
            .unwrap();
        let digests = store.input_digests("dataflow.analyze").unwrap();
        assert_eq!(digests.len(), 1);
        assert_eq!(digests["src/b.rs"], "d2");
        assert_eq!(store.input_digests("other.scope").unwrap().len(), 1);
    }

    #[test]
    fn delete_for_source_and_variant_scopes_by_variant() {
        let store = temp_store();
        let linux = Variant::platform("linux");
        let windows = Variant::platform("windows");
        store
            .insert_with_variant(&file_fact("src/lib.rs", "p"), &linux)
            .unwrap();
        store
            .insert_with_variant(&file_fact("src/lib.rs", "p"), &windows)
            .unwrap();
        store
            .insert_with_variant(&file_fact("src/lib.rs", "p"), &Variant::agnostic())
            .unwrap();
        store
            .insert_with_variant(&file_fact("src/other.rs", "p"), &linux)
            .unwrap();
        store
            .insert(&file_fact("src/lib.rs", "other-producer"))
            .unwrap();

        let deleted = store
            .delete_for_source_and_variant("p", "src/lib.rs", &linux)
            .unwrap();
        assert_eq!(deleted, 1);
        // Same-source rows under other variants survive, as do
        // descendants of the source and other producers' rows.
        assert_eq!(
            store
                .query_by_type_for_variant("file", &linux)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            store
                .query_by_type_for_variant("file", &windows)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            store
                .query_by_type_for_variant("file", &Variant::agnostic())
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn delete_for_source_and_variant_agnostic_matches_untagged_rows() {
        let store = temp_store();
        // A row written before the variant column existed has variant
        // NULL; it counts as agnostic, mirroring
        // query_by_type_for_variant.
        store
            .conn
            .execute(
                "INSERT INTO facts (fact_type, data, source, producer, configuration, assumptions, variant, caller, callee, created_at)
                 VALUES ('file', '{}', 'src/lib.rs', 'p', NULL, '[]', NULL, NULL, NULL, 0)",
                [],
            )
            .unwrap();
        store
            .insert_with_variant(&file_fact("src/lib.rs", "p"), &Variant::platform("linux"))
            .unwrap();

        let deleted = store
            .delete_for_source_and_variant("p", "src/lib.rs", &Variant::agnostic())
            .unwrap();
        assert_eq!(deleted, 1);
        let remaining: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM facts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remaining, 1);
    }

    #[test]
    fn indexes_and_queries_facts_by_function() {
        let store = temp_store();
        let provenance = Provenance {
            source: "src/lib.rs".to_string(),
            producer: "rust-dataflow".to_string(),
            configuration: None,
            assumptions: vec![],
            ..Default::default()
        };
        store
            .insert(&Fact::ConstantPropagation {
                analysis: "constant-propagation".to_string(),
                function: "src/lib.rs::f".to_string(),
                variable: "x".to_string(),
                use_row: 3,
                use_col: 5,
                value: "42".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::ConstantPropagation {
                analysis: "constant-propagation".to_string(),
                function: "src/lib.rs::g".to_string(),
                variable: "y".to_string(),
                use_row: 9,
                use_col: 1,
                value: "true".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        // A non-analysis fact has no function column.
        store
            .insert(&Fact::Symbol {
                id: "src/lib.rs::f".to_string(),
                name: "f".to_string(),
                kind: "function".to_string(),
                file_path: "src/lib.rs".to_string(),
                provenance,
            })
            .unwrap();

        let facts = store
            .facts_for_function("constant_propagation", "src/lib.rs::f")
            .unwrap();
        assert_eq!(facts.len(), 1);
        match &facts[0] {
            Fact::ConstantPropagation {
                variable, value, ..
            } => {
                assert_eq!(variable, "x");
                assert_eq!(value, "42");
            }
            _ => panic!("expected constant_propagation fact"),
        }
        assert!(store
            .facts_for_function("constant_propagation", "src/lib.rs::missing")
            .unwrap()
            .is_empty());
        // Symbol facts carry no function column.
        assert!(store
            .facts_for_function("symbol", "src/lib.rs::f")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn migrates_and_backfills_function_column() {
        // Pre-function-column schema, then reopen through
        // FactStore::open to exercise the migration + backfill.
        let path = std::env::temp_dir().join(format!(
            "strata-facts-fn-migrate-{}-{}.db",
            std::process::id(),
            jiff::Timestamp::now().as_nanosecond()
        ));
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute(
                "CREATE TABLE facts (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    fact_type TEXT NOT NULL,
                    data TEXT NOT NULL,
                    source TEXT NOT NULL,
                    producer TEXT NOT NULL,
                    configuration TEXT,
                    assumptions TEXT,
                    variant TEXT,
                    caller TEXT,
                    callee TEXT,
                    created_at INTEGER NOT NULL
                )",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO facts (fact_type, data, source, producer, configuration, assumptions, variant, created_at)
                 VALUES ('constant_propagation', ?1, 'src/lib.rs', 'rust-dataflow', NULL, '[]', '{}', 0)",
                params![serde_json::json!({
                    "analysis": "constant-propagation",
                    "function": "src/lib.rs::f",
                    "variable": "x",
                    "use": { "row": 1, "col": 2 },
                    "value": "7"
                })
                .to_string()],
            )
            .unwrap();
        }

        let store = FactStore::open(&path).unwrap();
        let facts = store
            .facts_for_function("constant_propagation", "src/lib.rs::f")
            .unwrap();
        assert_eq!(facts.len(), 1);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn query_exported_filters_by_type_producer_source_variant_and_limit() {
        let store = temp_store();
        let prov = |source: &str, producer: &str| Provenance {
            source: source.to_string(),
            producer: producer.to_string(),
            ..Default::default()
        };
        let file_fact = |path: &str, language: &str, p: Provenance| Fact::File {
            path: path.to_string(),
            language: language.to_string(),
            provenance: p,
        };
        store
            .insert(&file_fact("src/a.rs", "Rust", prov("src/a.rs", "scan")))
            .unwrap();
        store
            .insert(&file_fact("src/b.py", "Python", prov("src/b.py", "scan")))
            .unwrap();
        store
            .insert_with_variant(
                &file_fact("src/c.go", "Go", prov("src/c.go", "scan")),
                &Variant::platform("linux"),
            )
            .unwrap();

        // No filters returns everything in insertion order.
        assert_eq!(
            store.query_exported(&FactQuery::default()).unwrap().len(),
            3
        );

        // fact_type + source_prefix (exact or directory prefix).
        let rows = store
            .query_exported(&FactQuery {
                fact_type: Some("file".to_string()),
                source_prefix: Some("src".to_string()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(rows.len(), 3);
        let rows = store
            .query_exported(&FactQuery {
                source_prefix: Some("src/b.py".to_string()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].provenance.source, "src/b.py");

        // producer filter.
        let rows = store
            .query_exported(&FactQuery {
                producer: Some("other".to_string()),
                ..Default::default()
            })
            .unwrap();
        assert!(rows.is_empty());

        // Variant filter: exact canonical match; agnostic filter matches
        // only untagged rows.
        let linux = Variant::platform("linux");
        let rows = store
            .query_exported(&FactQuery {
                variant: Some(linux.clone()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].provenance.source, "src/c.go");
        let rows = store
            .query_exported(&FactQuery {
                variant: Some(Variant::agnostic()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(rows.len(), 2);

        // limit caps results.
        let rows = store
            .query_exported(&FactQuery {
                limit: Some(2),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].provenance.source, "src/a.rs");
        assert_eq!(rows[1].provenance.source, "src/b.py");
    }

    #[test]
    fn query_page_returns_keyset_cursor() {
        let store = temp_store();
        for name in ["a", "b", "c"] {
            store
                .insert(&Fact::File {
                    path: format!("src/{name}.rs"),
                    language: "Rust".to_string(),
                    provenance: Provenance {
                        source: format!("src/{name}.rs"),
                        producer: "scan".to_string(),
                        ..Default::default()
                    },
                })
                .unwrap();
        }

        // Full page yields a cursor; following it returns the rest.
        let (page1, cursor1) = store
            .query_page(&FactQuery {
                limit: Some(2),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(page1.len(), 2);
        let cursor1 = cursor1.expect("full page emits a cursor");
        assert_eq!(page1[0].provenance.source, "src/a.rs");
        assert_eq!(page1[1].provenance.source, "src/b.rs");

        let (page2, cursor2) = store
            .query_page(&FactQuery {
                limit: Some(2),
                after_id: Some(cursor1),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(page2.len(), 1);
        assert_eq!(page2[0].provenance.source, "src/c.rs");
        assert!(cursor2.is_none(), "partial page has no cursor");

        // after_id also composes with other filters via query_exported.
        let rows = store
            .query_exported(&FactQuery {
                after_id: Some(cursor1),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].provenance.source, "src/c.rs");
    }

    #[test]
    fn tainted_use_fact_roundtrips() {
        let store = temp_store();
        let fact = Fact::TaintedUse {
            analysis: "taint-analysis".to_string(),
            function: "f".to_string(),
            variable: "y".to_string(),
            use_row: 3,
            use_col: 7,
            sources: vec![TaintSource {
                def_id: 4,
                variable: "x".to_string(),
                pos: SourcePos { row: 1, col: 2 },
            }],
            truncated: true,
            call_context: vec!["exec".to_string()],
            provenance: Provenance {
                source: "src/lib.rs".to_string(),
                producer: "rust-dataflow".to_string(),
                configuration: None,
                assumptions: vec![],
                ..Default::default()
            },
        };
        store.insert(&fact).unwrap();

        let rows = store.query_by_type("tainted_use").unwrap();
        assert_eq!(rows.len(), 1);
        match &rows[0] {
            Fact::TaintedUse {
                analysis,
                function,
                variable,
                use_row,
                use_col,
                sources,
                truncated,
                call_context,
                ..
            } => {
                assert_eq!(analysis, "taint-analysis");
                assert_eq!(function, "f");
                assert_eq!(variable, "y");
                assert_eq!((*use_row, *use_col), (3, 7));
                assert_eq!(sources.len(), 1);
                assert_eq!(sources[0].variable, "x");
                assert_eq!(sources[0].pos, SourcePos { row: 1, col: 2 });
                assert!(*truncated);
                assert_eq!(call_context, &["exec".to_string()]);
            }
            other => panic!("unexpected fact variant: {other:?}"),
        }
    }

    #[test]
    fn query_index_rows_projects_columns_without_payload() {
        let store = temp_store();
        store
            .insert(&Fact::DeadStore {
                analysis: "dead-stores".to_string(),
                function: "f::g".to_string(),
                variable: "x".to_string(),
                row: 1,
                col: 2,
                provenance: Provenance {
                    source: "src/lib.rs".to_string(),
                    producer: "dead-stores".to_string(),
                    ..Default::default()
                },
            })
            .unwrap();
        store
            .insert(&Fact::Symbol {
                id: "s1".to_string(),
                name: "g".to_string(),
                kind: "function".to_string(),
                file_path: "src/lib.rs".to_string(),
                provenance: Provenance {
                    source: "src/lib.rs".to_string(),
                    producer: "entities".to_string(),
                    ..Default::default()
                },
            })
            .unwrap();

        let rows = store
            .query_index_rows_for_types(&["dead_store", "null_use"])
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].fact_type, "dead_store");
        assert_eq!(rows[0].function.as_deref(), Some("f::g"));
        assert_eq!(rows[0].source, "src/lib.rs");
        // Untagged inserts store the agnostic canonical variant.
        let agnostic = Variant::agnostic().to_canonical_string();
        assert_eq!(rows[0].variant.as_deref(), Some(agnostic.as_str()));
        assert!(store.query_index_rows_for_types(&[]).unwrap().is_empty());
    }

    #[test]
    fn null_use_fact_roundtrips() {
        let store = temp_store();
        let fact = Fact::NullUse {
            analysis: "null-analysis".to_string(),
            function: "f".to_string(),
            variable: "x".to_string(),
            use_row: 5,
            use_col: 9,
            call_context: vec!["consume".to_string()],
            provenance: Provenance {
                source: "src/lib.py".to_string(),
                producer: "python-dataflow".to_string(),
                configuration: None,
                assumptions: vec![],
                ..Default::default()
            },
        };
        store.insert(&fact).unwrap();

        let rows = store.query_by_type("null_use").unwrap();
        assert_eq!(rows.len(), 1);
        match &rows[0] {
            Fact::NullUse {
                analysis,
                function,
                variable,
                use_row,
                use_col,
                call_context,
                ..
            } => {
                assert_eq!(analysis, "null-analysis");
                assert_eq!(function, "f");
                assert_eq!(variable, "x");
                assert_eq!((*use_row, *use_col), (5, 9));
                assert_eq!(call_context, &["consume".to_string()]);
            }
            other => panic!("unexpected fact variant: {other:?}"),
        }
    }

    #[test]
    fn uninitialized_use_fact_roundtrips() {
        let store = temp_store();
        let fact = Fact::UninitializedUse {
            analysis: "uninitialized-uses".to_string(),
            function: "f".to_string(),
            variable: "x".to_string(),
            use_row: 5,
            use_col: 9,
            definite: false,
            provenance: Provenance {
                source: "src/lib.c".to_string(),
                producer: "c-dataflow".to_string(),
                configuration: None,
                assumptions: vec![],
                ..Default::default()
            },
        };
        store.insert(&fact).unwrap();

        let rows = store.query_by_type("uninitialized_use").unwrap();
        assert_eq!(rows.len(), 1);
        match &rows[0] {
            Fact::UninitializedUse {
                analysis,
                function,
                variable,
                use_row,
                use_col,
                definite,
                ..
            } => {
                assert_eq!(analysis, "uninitialized-uses");
                assert_eq!(function, "f");
                assert_eq!(variable, "x");
                assert_eq!((*use_row, *use_col), (5, 9));
                assert!(!*definite);
            }
            other => panic!("unexpected fact variant: {other:?}"),
        }
    }
}
