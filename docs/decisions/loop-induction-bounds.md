# Loop induction-bound annotations

- **Status:** Proposed
- **Date:** 2026-12-14

## Context and forces

Capability X10 (`docs/planning/capability-extensions.md`) calls for
loop induction-variable → trip-count inference. Interval analysis
already widens loop bounds to `[init, ∞)`
(`docs/decisions/interval-analysis.md`), but the CFG lowering
discards the information needed to do better: `for i in 0..n`
lowers the range iterable to ordinary uses/defs, so neither the
induction variable nor its bounds are structurally identifiable
after lowering.

## Decision

Record canonical loop-induction bounds as a **parallel annotation**
on `FunctionGraph`, mirroring `ErrorEdge`/`BranchGuard`:

```rust
pub struct LoopInduction {
    pub var: String,
    pub start: Option<Expr>,
    pub end: Option<Expr>,
    pub inclusive: bool,
    pub pos: SourcePos,
}
// FunctionGraph::inductions: Vec<LoopInduction>
```

- The CFG is unchanged; successor/statement structure stays as-is.
- `#[serde(default, skip_serializing_if = "Vec::is_empty")]`
  keeps cached/serialized graphs from older payloads valid.
- First producer: the Rust lowering records `for <ident> in
  <range_expression>` loops (`a..b`, `a..=b`, `a...b`, open bounds
  `a..`/`..b`/`..`) with `expr_summary` bounds. Non-range iterables
  (`iter()`, `enumerate()`, arrays, …) and non-identifier patterns
  (`(k, v)`, `mut x`) record nothing — conservative by design.
- `step_by`/stride loops are call expressions, not
  `range_expression`, and are not matched.
- No consumer lands in this slice; a future interval/trip-count
  pass refines loop-exit environments from these bounds (e.g.
  `i ∈ [start, end)` inside the body, `i == end`-ish at the exit).

## Alternatives considered

- **Lower `for`-range loops to explicit counter CFG** (hidden
  induction variable + increment + compare): Pros — analyses see
  ordinary defs/branches, no new annotation. Cons — changes CFG
  shape for every consumer (dead-store, reaching-defs, summaries
  all observe synthetic defs); much larger blast radius.
- **Facts-only approach** (emit `loop_induction` facts at analyze
  time): Pros — no `FunctionGraph` change. Cons — loses
  per-function locality; re-derives what the lowering already
  knows; cannot feed CFG-local analyses like interval widening.
- **Full trip-count analysis now:** rejected for this slice —
  widening/narrowing interaction with the existing interval
  fixpoint needs its own design and tests.

## Consequences and trade-offs

- **Positive:** minimal additive annotation; canonical Rust range
  loops are machine-identifiable; bounds reuse the existing
  `Expr` summary subset so consumers evaluate them with
  `eval_interval` directly.
- **Negative:** annotation can drift if a lowering records bounds
  for a loop it lowered differently; only Rust produces it so far.
- **Trade-off:** `while`-style induction needed dedicated
  recognition over emitted CFG blocks (single positive-step update
  exiting only to the condition header, no post-update uses) —
  landed 2026-12-18 for Rust ascending `<`/`<=` shapes.

## Evidence

- `core/src/dataflow.rs` — `LoopInduction`, `FunctionGraph::inductions`
- `frontends/src/rust/cfg.rs` — `gen_for` records bounds;
  regression tests `for_range_records_induction_bounds`,
  `for_inclusive_and_open_ranges_record_bounds`,
  `for_non_range_iterable_records_no_induction`
- `docs/planning/capability-extensions.md` — X10 row

## Assumptions and revisit conditions

- Assumes a consumer will refine interval environments at loop
  exits rather than introduce a separate analysis.
- Revisit when: the interval consumer lands (bounds may need step
  size or CFG block ids); a second frontend produces inductions
  (shape may need generalizing, e.g. per-language bound kinds);
  `while`-induction recognition is attempted.
