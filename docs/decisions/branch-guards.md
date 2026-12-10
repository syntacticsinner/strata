# Decision: Branch Guards on CFG Edges for Value-Dependent Pruning

**Status:** Accepted
**Date:** 2026-12-10

## Context and forces

Roadmap 2.2 calls for value-dependent CFG pruning: when constant
propagation proves a branch condition, the untaken edge (and blocks
only reachable through it) should be identifiable. The CFG IR
(`core::dataflow::FunctionGraph`) had no representation of *why* an
edge exists — conditional and unconditional edges were
indistinguishable, so no analysis could tell which successor
corresponds to the condition being true vs. false.

Constraints:

- `FunctionGraph` payloads are serialized into the content-addressed
  CFG cache (`core::cache`) and must stay deserializable across
  versions — new fields need `#[serde(default)]`.
- Guard expressions must reuse the existing `Expr`/`ConstValue`
  machinery (`Definition.value` summaries, `Expr::eval`) rather than
  introduce a second expression language.
- Frontends differ in how much of a condition they can summarize
  syntactically; the model must degrade gracefully (no guard = no
  pruning), never guess.

## Decision

`FunctionGraph` gains `branches: Vec<BranchGuard>`
(`#[serde(default)]`). A `BranchGuard { from, to, guard }` annotates a
conditional edge: taking `from -> to` requires `guard` to evaluate
true. The frontend records the guard on the true edge and the negated
guard (`Expr::Unary { op: Not, .. }`) on the false edge, so a
statically-known condition makes exactly one of the pair prunable.

The Rust lowering (`rust::cfg::CfgBuilder::edge_guarded`) annotates
`if`/`while` edges when the condition is a plain expression
summarizable by `rhs_value`/`def_to_expr`. `let`/`let_chain`
conditions (pattern semantics) and control-flow conditions
(`if if ..`, lowered to real branches whose value is not a simple
expression) record no guards. The other frontends annotate the same
way where their lowering keeps conditions flat: JS/TS `if`/`while`/
`for(;;)`/`do-while`, Go `if`/`for cond`, Python `if`/`elif`/`while`,
and C/C++ `if`/`while`/`do-while` — the last only when `gen_cond`
lowers the condition to a single-block decision (`&&`/`||`/`?:`
conditions split into intermediate blocks and stay unguarded).
`for`/`range`/`switch`/`match` conditions that express iteration or
dispatch rather than a value test record no guards.

`branch_pruning` (`core::dataflow`) is the consuming analysis: it
reuses the constant-propagation fixpoint (extracted as `const_envs`)
and reports `DeadBranch` results for guards evaluating to
`ConstValue::Bool(false)` at the end of their source block —
persisted as `dead_branch` facts via `strata dataflow --analysis
branch-pruning`. Pruning is report-only: the CFG is not rewritten and
successors are not removed, so downstream analyses are unaffected.

## Alternatives considered

- **Guard on `BasicBlock`/edge objects:** edges are bare `usize`
  successor lists; wrapping them would churn every frontend and
  every test literal for a feature only some edges need.
- **Separate condition-value statement:** emitting the condition as
  a pseudo-definition would conflate data-flow facts with control
  structure and could not express "this edge requires X".
- **Rewrite the CFG (remove dead edges/blocks):** destructive;
  loses the information that the edge exists in source, and other
  analyses (unreachable-blocks) already cover structural
  unreachability. Report-only keeps the analysis composable.

## Consequences and trade-offs

- **Positive:** value-dependent pruning is now expressible and
  extensible — more frontends can annotate guards incrementally, and
  richer abstract domains can feed the same `branch_pruning` entry
  point later.
- **Negative:** guard coverage is per-frontend and conservative —
  pattern conditions, multi-block short-circuit lowerings, and
  conditions the syntactic summarizer cannot express produce no
  guards, so results are sparse until lowerings grow.
- **Trade-off:** guards are per-edge pairs (true/negated) rather than
  a single branch record; this duplicates the condition expression
  but keeps evaluation uniform — each edge is judged independently.
