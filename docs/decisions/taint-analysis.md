# Decision: Documented-Subset Taint Analysis

**Status:** Accepted
**Date:** 2026-12-10

## Context and forces

Roadmap 2D/D6 item 3 calls for "taint-style source-to-sink tracking
over a documented subset." Constraints from the existing substrate:

- `FunctionGraph` records variable uses, compound expression uses
  (`ExprUse`), and per-definition value summaries (`DefValue`:
  `Const`/`Var`/`Expr`, or `None` when the frontend cannot
  summarize). It does **not** record call expressions, callee names,
  field accesses, or sink positions — so a conventional
  source/sink-name taint engine is not yet expressible
  intra-procedurally.
- `DefValue::None` is the frontend's explicit "assigned something
  not summarizable" marker: call results, parameter bindings,
  destructuring bindings, and arithmetic the frontend declined to
  summarize all land there.
- Analyses must terminate on loops, over-approximate (may-analysis),
  and stay cheap enough for corpus-scale runs.
- Results must carry provenance and explicit limitations, matching
  the evidence-first posture.

## Decision

`core::dataflow` gains `taint_analysis`, a forward may-analysis that
tracks which *unmodeled definitions* may flow to each use:

- **Sources.** Every `Definition` with `value: None` is an
  independent source — an external input the analysis cannot see
  inside (call result, parameter, destructuring/field/index read).
  Each source is identified by its CFG-local `DefId`.
- **Propagation.** The per-variable environment maps names to sets
  of source `DefId`s (union join at merges; absent = clean).
  `Const` definitions kill taint; `Var`/`Expr` definitions inherit
  the union of their operand variables' sources; `None` definitions
  start a fresh singleton source. Uses are observed before a
  statement's definitions take effect, matching
  reaching-definitions ordering.
- **Sinks.** Every `VariableUse` and every `Expr::Var` leaf inside
  `ExprUse`s is a sink; each `(variable, position)` is reported at
  most once per statement.
- **Bounding.** Each reported use carries at most
  `MAX_TAINT_SOURCES` (16) sources ordered by position then id, with
  a `truncated` flag when the cap fired — fact volume stays bounded
  on merge-heavy functions.
- **Results.** `TaintedUse` results persist as `tainted_use` facts
  (`sources` carry `def_id`/`variable`/`pos`) and are exposed via
  `strata dataflow --analysis taint-analysis` (`dataflow.taint-analysis`
  in `PASSES`).

## Alternatives considered

- **Name-based source/sink tables** (e.g., `argv`, `system`,
  `eval`): the standard taint shape, but `FunctionGraph` records no
  call expressions or callee names, so it cannot be expressed
  without a new CFG schema field across all seven frontends.
  Deferred until call-use recording lands.
- **Interprocedural taint summaries** (parameter→sink flows composed
  across the call graph): the roadmap's D4 "taint-like summaries"
  option; strictly more powerful but requires the same call-use
  substrate plus a summary contract. This analysis is the
  intra-procedural base that work would build on.
- **Parameters-only sources:** cleaner signal but misses call
  results — the most common unmodeled inputs — and cannot distinguish
  parameter defs from other `None` defs without new metadata.
- **Reporting all uses including clean ones:** rejected for fact
  volume; absence of a `tainted_use` fact means "no unmodeled source
  reaches this use on any path."

## Consequences

- `strata dataflow --analysis taint-analysis` and `tainted_use`
  facts are additive; `ANALYSES`, the `PASSES` registry, and the CLI
  accept the new name.
- Precision is deliberately modest: a `None`-valued definition both
  kills prior taint and starts a fresh source, so taint through an
  unmodeled RHS is attributed to that definition rather than to the
  variables it may have read. Taint is therefore a *may*-analysis
  over unknown inputs, not a precise dependence relation.
- Nearly every use downstream of a parameter or call result is
  reported; consumers should treat results as "depends on unmodeled
  input" evidence (coverage/uncertainty), not as vulnerability
  findings. Sink-side filtering awaits call-use recording.
- Known limits: no interprocedural flow, no path sensitivity, no
  sanitizers, `truncated` sets lose tail sources, and `None` defs
  conflate parameters with call results and other unmodeled RHSs.

## Last updated

2026-12-10
