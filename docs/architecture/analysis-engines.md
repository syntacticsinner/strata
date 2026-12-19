# Analysis Engines

This document describes the analysis engine portfolio and orchestration. Everything except the data-flow increments noted below is **proposed**, not implemented.

## Overview

Different bug classes and software concepts require different reasoning techniques. Strata hosts a portfolio of analysis engines rather than relying on a single algorithm.

## Core analyses

### Control-flow and data-flow analysis

**Status:** Partially implemented — `core::dataflow` provides a language-agnostic per-function CFG and these engines:

- reaching-definitions
- may-liveness (block granularity)
- dead-store detection
- use-def chains
- available-variables (must-analysis; the variable-granularity form of available expressions)
- available-definitions (must-analysis over definition sites; the must-counterpart of reaching definitions)
- available-expressions (must-analysis over the compound `Expr` trees recorded in `Definition.value`, reporting per-block entry/exit expression sets plus definitions that recompute an already-available expression — common-subexpression candidates)
- constant-propagation (a forward must-analysis over a per-variable {constant, overdefined} lattice fed by `Definition.value` RHS summaries — literal constants, bare-identifier copies, and arithmetic/logical expression trees recorded by the frontend CFG lowerings)
- unused-variables and unreachable-blocks (dead-binding and unreachable-CFG-block detection over the same graphs)
- branch-pruning (dead-branch detection: `FunctionGraph.branches` `BranchGuard`s re-evaluated under constant/interval evaluation report `dead_branch` facts)
- interval-analysis (a forward may-analysis over a per-variable {integer interval, top} lattice with widening and per-edge guard strengthening; reports `interval_bound` facts)
- taint-analysis (documented-subset source-to-sink slice: `value: None` definitions are sources propagated to recorded uses as bounded `tainted_use` facts, with `call_context` sink attribution populated by all eight CFG lowerings)
- null-analysis (definitely-null reasoning, roadmap 2D/D6 item 4 first slice: `ConstValue::Null`/`Undefined` literals — `None`/`null`/`undefined`/`nil`/`NULL`/`nullptr` — recorded by the frontend `rhs_value` lowerings flow through `DefValue::Var` copies and are killed by every other definition shape; a forward must-analysis reports uses of variables null-ish on every reaching path as `null_use` facts, with `call_context` sink attribution matching taint)
- maybe-null-analysis (capability X11 first slice, [`../decisions/maybe-null-analysis.md`](../decisions/maybe-null-analysis.md)): a forward may-analysis reporting uses where a null-ish literal reaches on some but not all paths — the join cases `null-analysis` discards — as `null_use` facts under `analysis="maybe-null-analysis"`, disjoint from the definite analysis by construction
- option-none-analysis / maybe-option-none-analysis (capability X12 first slice, [`../decisions/option-state-analysis.md`](../decisions/option-state-analysis.md)): variant-state tracking over `DefValue::Variant`/`Expr::Variant` — the Rust lowering records `None`/`Option::None`/`Some(_)` spellings as variant constructors; a must-analysis reports uses of variables bound to `Option::None` on every reaching path and a may-analysis reports the join remainder, both as `none_use` facts disjoint by construction, with the same `call_context` sink attribution as the nullness pair
- result-err-analysis / maybe-result-err-analysis (capability X12 `Result` slice, [`../decisions/result-err-analysis.md`](../decisions/result-err-analysis.md)): the same variant-state machinery parameterized by an enum/variant predicate — the Rust lowering records `Ok(_)`/`Err(_)`/`Result::*` spellings; a must-analysis reports uses of variables bound to `Result::Err` on every reaching path and a may-analysis reports the join remainder, both as `err_use` facts disjoint by construction
- Variant-pattern narrowing (capability X12 narrowing slice, [`../decisions/variant-pattern-narrowing.md`](../decisions/variant-pattern-narrowing.md)): `FunctionGraph::variant_refinements` records `{block, variable, variant}` pins emitted by the Rust lowering for tracked `match`/`if let`/`while let`/`let ... else` patterns on plain-identifier scrutinees, plus `if let .. else` complement pins (`Some`↔`None`, `Ok`↔`Err`) on dedicated else entries for payload-total patterns; `variant_envs` applies them at refined block entries so all four variant-state analyses see pattern-carried knowledge (target variant inserts, other variants remove)
- interprocedural-summaries (the first interprocedural slice, roadmap 2D/D4: file-scope, context-insensitive parameter/return constant summaries joined across a file's `FunctionGraph` set — `SummaryCell` {unknown, const, overdefined, unit} per parameter from resolved call-site arguments, return cells under parameter-constant seeds; persisted as `function_summary` facts; all eight CFG lowerings populate `params`/`qualifier`/`CallRecord`/`ReturnValue` as of 2026-12-12 — Go records `receiver_param`, C has no qualifier, entity-less lambdas record params only)
- effect-analysis (the first 2D/D6 item-5 slice, [`../decisions/effect-analysis.md`](../decisions/effect-analysis.md)): file-scope, context-insensitive classification of recorded `CallRecord`s against per-language name vocabularies into `Io`/`Allocation`/`Lock` effect kinds — direct effects union over reachable-block call sites, resolved same-scope callees propagate to a fixpoint, deferred contexts summarize but never resolve; persisted as `function_effects` facts (informational, not a `dataflow_evidence` finding family)
- uninitialized-uses (capability X1 first slice, [`../decisions/uninitialized-use-analysis.md`](../decisions/uninitialized-use-analysis.md)): a forward may-analysis over `reaching_definitions` results reporting recorded uses with no reaching definition — `uninitialized` when no path carries a def, `possibly uninitialized` when some paths do — as `uninitialized_use` facts; CFG-generic so all eight languages inherit it, with documented lowering-approximation noise (see the decision record)
- `frontends::rust::cfg`, `frontends::python::cfg`, `frontends::go::cfg`, `frontends::c::cfg` (shared with `frontends::cpp::cfg`), `frontends::js::cfg` (shared with `frontends::ts::cfg`), and `frontends::java::cfg` lower documented Rust, Python, Go, C/C++, JavaScript/TypeScript, and Java function-body subsets to CFGs (see `CFG_ASSUMPTIONS`/`PYTHON_CFG_ASSUMPTIONS`/`GO_CFG_ASSUMPTIONS`/`C_CFG_ASSUMPTIONS`/`CPP_CFG_ASSUMPTIONS`/`JS_CFG_ASSUMPTIONS`/`TS_CFG_ASSUMPTIONS`/`JAVA_CFG_ASSUMPTIONS`).
- Variable identity is by name only.
- Expression availability covers definition right-hand sides only for `available_expressions` (condition and call-argument expressions are recorded separately as `Statement.expr_uses`); interprocedural analysis beyond the file-local constant-summaries slice remains proposed.

**Purpose:** Build control-flow graphs and track how values flow through the program.

**Capabilities:**
- Control-flow graph construction
- Reaching definitions
- Liveness and use-def chains
- Constant propagation
- Value-range approximations
- Nullability or optional-value reasoning (where language semantics support)
- Interprocedural summaries
- Effect and side-effect summaries
- Resource lifecycle state tracking

**Implementation notes:**
- Use SSA internally where it helps analyses
- Preserve source and language relationships
- SSA is an analysis representation, not a replacement for the source model

**Use cases:**
- Path-sensitive reasoning
- Dead code detection
- Value tracking
- Resource leak detection

### Abstract interpretation

**Purpose:** Analyze many possible executions using approximations.

**Domains:**
- Numeric intervals
- Symbolic constants
- Sets of possible enum or tag values
- Resource states
- Taint or provenance sets
- Configuration states
- Typestate-like protocols

**Implementation notes:**
- Make abstract domains composable
- Explain precision limits (e.g., when paths are merged, when state space is widened)
- Report approximations explicitly

**Use cases:**
- Range analysis
- Protocol verification
- Configuration analysis
- Taint tracking

### Context and path sensitivity

**Purpose:** Control analysis precision through configurable dimensions.

**Dimensions:**
- Context-insensitive vs. context-sensitive calls
- Flow-insensitive vs. flow-sensitive data tracking
- Path-insensitive vs. path-sensitive reasoning
- Object-sensitive or allocation-sensitive abstractions
- Whole-program vs. module-local scope

**Implementation notes:**
- Provide named profiles with documented guarantees and measured cost
- Let users choose precision vs. performance tradeoffs
- Avoid hiding the tradeoff in a single "deep scan" setting

**Use cases:**
- Precision tuning for different use cases
- Editor queries (fast, less precise) vs. command-line checks (slow, more precise)
- Background indexing (balanced) vs. CI analysis (thorough)

### Symbolic execution and constraint solving

**Purpose:** Validate whether a branch is feasible or whether a value can satisfy a condition.

**Implementation notes:**
- Use selectively for cases where path conditions can be usefully bounded
- Do not make this the default engine for every path in every project
- State explosion is a fundamental limitation

**Use cases:**
- Feasibility analysis
- Constraint validation
- Selected code regions
- User-designated questions
- High-value findings

### Model checking and protocol analysis

**Purpose:** Explore state transitions and check invariants for higher-level protocols.

**Implementation notes:**
- Most useful where the project has an explicit finite model of behavior
- The model's relation to implementation must be explicit: which code supports each transition
- Behavior outside the model should be visible

**Use cases:**
- Component lifecycle verification
- Protocol checking
- State machine validation
- Invariant checking

### Theorem proving and formal verification

**Purpose:** Provide high-confidence results for selected domains.

**Scope:**
- Small critical algorithms
- Invariants at module boundaries
- Protocols with precise preconditions and postconditions
- Transformations that preserve declared semantics

**Implementation notes:**
- A universal theorem prover for arbitrary source is not realistic
- A proof-capable subsystem can coexist with heuristic analysis
- UI should clearly distinguish a proof from a pattern-based inference

**Use cases:**
- Critical algorithm verification
- Safety-critical code
- High-assurance components

### Statistical ranking

**Purpose:** Prioritize results, cluster similar cases, or identify unusual code patterns.

**Implementation notes:**
- Should not be the sole basis for a definitive diagnostic
- Role is to decide *what to inspect first*, not to silently redefine what counts as true
- Output should include:
  - Feature evidence used
  - Calibration information where available
  - Model version
  - Clear label indicating probabilistic nature

**Use cases:**
- Result prioritization
- Anomaly detection
- Pattern clustering
- Code quality metrics

## Analysis orchestration

The analysis scheduler is a scheduler for typed analysis passes. Each pass declares:

- Required inputs (fact types, representations)
- Produced fact types
- Configuration requirements
- Invalidation dependencies
- Resource budget
- Determinism level
- Limitations
- Whether it is sound within stated assumptions

This lets the platform compose analyses without turning the whole codebase into a monolith.

### Demand-driven vs. batch modes

The same engine should support:

- **Editor queries:** Prioritize low latency, partial analysis
- **Command-line checks:** Prioritize completeness
- **Background indexing:** Build a deep model incrementally
- **CI analyses:** Compare against a baseline
- **Offline corpus jobs:** Evaluate rules at scale

Use explicit analysis profiles instead of a vague "fast" vs. "slow" toggle.

## Analysis testing

For each analysis, include:

- Positive examples (cases that should trigger the analysis)
- Negative examples (cases that should not trigger)
- Counterexamples (edge cases that test precision)
- Boundary cases
- Configuration variants
- Uncertainty cases
- Performance stress cases

Test not only whether the expected warning appears, but also whether its evidence chain is correct.

## Open questions

- **Engine prioritization:** Which analyses to implement first? Prior art surveyed in [`../research/prior-art-open-source-projects.md`](../research/prior-art-open-source-projects.md): CodeQL (facts + QL logic queries), Joern (code property graph + DSL + taint), Semgrep (source-only rules + dataflow), and Infer (separation logic) define the engine landscape; a declarative rule/query layer is worth evaluating early
- **Precision profiles:** What default profiles to provide?
- **Symbolic execution scope:** How to bound state explosion effectively?
- **Theorem proving integration:** Which formal verification tools to integrate?
- **Statistical model training:** How to train and calibrate statistical models?

## Related documentation

- [`overview.md`](overview.md) — High-level architecture
- [`detection-capabilities.md`](detection-capabilities.md) — Catalog of detectable defect/error classes (implemented vs. proposed)
- [`representations.md`](representations.md) — What analyses operate on
- [`storage-and-query.md`](storage-and-query.md) — How analysis results are stored

## Evidence basis

This document is based on the accompanying technical blueprint, plus the implemented CFG/data-flow increments for all eight frontend languages (Rust, Python, Go, C, JavaScript/TypeScript, C++, Java — twenty-six analyses: reaching definitions, liveness, dead stores, use-def chains, available variables, available definitions, available expressions, constant propagation, unused variables, unreachable blocks, branch pruning, interval analysis, taint analysis, null analysis, maybe-null analysis, option-none analysis, maybe-option-none analysis, result-err analysis, maybe-result-err analysis, interprocedural summaries, effect analysis, uninitialized uses, induction bounds, induction exit, trip count, error path — canonical list `core::dataflow::ANALYSES`). See [`../project-status.md`](../project-status.md) for the current inventory.

## Last updated

2026-12-19
