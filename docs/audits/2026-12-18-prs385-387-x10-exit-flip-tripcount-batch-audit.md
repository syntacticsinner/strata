# Audit — PRs #385–#387 Batch (Induction-Exit, Flipped Comparisons, Trip-Count)

**Date:** 2026-12-18
**Scale:** Scoped diff audit (PR-granularity, change-level review)
**Type:** Correctness / soundness review of landed changes
**Scope:** Squash commits `df3a1a5` (#385), `2b7a564` (#386),
`c4729b4` (#387) on `main`:

- `df3a1a6`→`df3a1a5` — `induction_exit_bounds` analysis: post-loop
  exit-value intervals from `LoopRegion::exit`, guard-failure seed +
  hull-join with in-body bound for early exits, forward propagation
  with joins/widening/`interval_transfer`, `interval_bound` facts
  under `analysis="induction-exit"`
- `2b7a564` — flipped-comparison producers (`n > i`, `0 < i`) across
  all comparison-based recognizers: `swap_cmp` (Expr-based:
  Rust/Python/JS/TS/Java `while`) and per-frontend `flip_cmp_text`
  (syntax-level: C/C++ `while`+`for`, JS/TS+Java `for`, Go `for`
  both forms); both-variable conditions resolved by trying the left
  binding then the right through shared `*_for` tail helpers
- `c4729b4` — `trip-count` analysis: `LoopInduction.step`
  (serde-defaulted), `induction_region_step` helper, `trip_count`
  affine-count math, `TripCountFact`/`Fact::TripCount`, pass
  registry, explain positional arm, CLI arm; Python `range_bounds`
  4-tuple + Rust `for` step recording

Docs-only hunks excluded from line-level review.

## Coverage

**Inspected:**

- `core/src/dataflow.rs` — `induction_bound_interval` (`:3217-3267`):
  `None` return is reachable only via proven-empty point bounds or
  `checked_add`/`checked_sub` overflow (unsatisfiable guard) —
  symbolic bounds return `Some` and fail later at end-eval, so the
  `induction_exit_interval` empty-range path (`:3502-3508`) cannot
  misfire on un-evaluable bounds; ascending/descending exit-interval
  math hand-verified against the 5 unit tests
- `core/src/dataflow.rs` — `induction_exit_bounds` (`:3565-3726`):
  region bounds checks, `reachable[exit]` gate, `has_early_exit`
  predecessor scan (`p != header && p != latch` — safe because every
  recognizer gates update-block successors ⊆ {header}, so `latch`
  can never carry a distinct exit value), seed hull-join with
  `induction_bound_interval`, worklist propagation with
  `interval_lat_join`/`interval_lat_widen` on cycle blocks,
  per-use strictly-tighter reporting mirroring `induction_bounds`
- `core/src/dataflow.rs` — `trip_count` (`:3765-3780`): i128 span
  math, `ceil(span/k)` exclusive / `span/k + 1` inclusive, `span
  < 0 → 0`, `span == 0` exclusive → 0, `i64::try_from` overflow →
  skip; hand-verified 8 cases (unit/step-2/inclusive/overshoot/
  descending/descending-inclusive/empty/empty-inclusive)
- `core/src/dataflow.rs` — `induction_region_step` (`:3417-3449`):
  `ind.step` preferred, else exactly-one-region-def + `induction_step`
  extraction; `induction_exit_bounds` refactored to share it
- `core/src/dataflow.rs` — `expr_point_int` (`:3749-3760`): literal
  fast path + `eval_interval` point check with empty env — variables
  and unsummarizable exprs yield `Top` → `None` → skip
- `frontends/src/rust/cfg.rs` — `while_induction` candidate loop
  (`:1613-1657`): `(lhs, rhs, op)` then `(rhs, lhs, swap_cmp(op))`;
  `Expr::Var` gate per side; `while_induction_for` tail (`:1664-1802`)
  unchanged region/def/step-shape/update-exit/no-post-update-use/
  start checks — `n > i` + `i++` correctly falls through to the
  second candidate (`i < n` ascending)
- `frontends/src/c/cfg.rs` — `flip_cmp_text` (`:2542-2550`): `<`↔`>`,
  `<=`↔`>=` mapping complete, non-comparison ops pass through and are
  rejected by the caller's match
- `frontends/src/go/cfg.rs` — `for_clause_induction` (`:1907-1972`):
  var fixed by initializer binding (`:=`/`=` gate), candidate loop
  checks `identifier` kind + text match per side, `update_steps_var`
  direction check inside the loop, `expr_summary(end_side)` on the
  unwrapped operand
- `frontends/src/python/cfg.rs` — `range_bounds` (`:2478-2518`):
  4-tuple `(start, end, descending, step)`; negative step →
  `descending` + `checked_abs` magnitude (`i64::MIN` → `None` →
  reject); non-constant step → whole induction rejected; 1-arg
  `range(stop)` records `start = Const(0)` enabling trip-count
- `core/src/fact_store.rs` — `Fact::TripCount` serialize (`:2028`),
  provenance union (`:930`), deserialize (`:4472-4489`) arms are
  symmetric; `"trip_count"` kind string consistent
- `core/src/explain.rs` — `Fact::TripCount` positional arm (`:274-280`)
- `core/src/passes.rs` — `dataflow_pass("dataflow.trip-count",
  &["trip_count"])` (`:198`); `"trip-count"` appended to `ANALYSES`
- `cli/src/dataflow.rs` — trip-count arm (`:1925-1973`): per-graph
  `stored_variant` merge, JSON/human output, `Fact::TripCount`
  insert gated on `dest.active()`

**Not inspected:** per-frontend flipped tests line-by-line (all pass;
spot-checked shapes); `interval_envs` internals (pre-existing,
unchanged); semantic diff/corpus consumers of the new fact kind
(none exist yet — `trip_count` is store-only until a consumer lands).

## Findings

No defects recorded.

## Observations

1. **Trip-count is an upper bound with early exits, unflagged in the
   payload.** `trip_count_bounds` does not check for `break`/`return`/
   `throw` edges inside the loop body — `while (i < 10) { if (c) break;
   i++ }` still reports `count = 10`. The rustdoc documents this
   ("exact when the loop has no early exits — an upper bound
   otherwise") but `TripCountFact` carries no `exact` flag, so store
   consumers cannot distinguish. Acceptable for the first consumer
   slice; revisit if a downstream consumer treats `count` as exact.
2. **`induction_region_step` prefers `ind.step` unconditionally.** A
   future producer recording both `step` and a region def with a
   spelled-out value would silently prefer the recorded field. No
   current producer sets both (Python `range`/Rust `for` have no
   summarizable def value). Latent ordering assumption only.
3. **`induction_exit_bounds` does not guard `step <= 0`.**
   `trip_count_bounds` skips non-positive steps; the exit analysis
   relies on producers recording positive magnitudes (`range_bounds`
   uses `checked_abs`, Rust `for` records `1`). A negative
   `ind.step` would corrupt the overshoot math — latent, unreachable
   today.
4. **Doc inaccuracy found and fixed during this audit.** The
   `induction-bounds-analysis.md` amendment and the project-status
   entry listed `TripCountFact` fields (`inclusive`, `descending`,
   `step`) that do not exist — the struct carries only
   `function`/`variable`/`pos`/`count`. Corrected in the same commit
   series; recorded here for completeness.
5. **Recognizer surface keeps growing.** The flipped-comparison
   refactor added a second `*_for` helper layer per frontend (now
   `while_induction` → candidate loop → `while_induction_for`, and
   `for_induction` → `for_induction_for`); the per-candidate tail is
   now duplicated across 6 frontends × 2 loop forms. Not a defect —
   consistent with the established per-frontend recognizer pattern —
   but the next X10 shape (e.g. `!=` conditions, which need a
   different bound model entirely) may justify extracting the shared
   tail into `core`.

## Verification notes

- `cargo test --workspace`, `cargo clippy --workspace --all-targets
  -- -D warnings`, `cargo fmt --check` all green on `c4729b4` (CI
  run 50315961873).
- E2E re-verified during development: C fixture
  `while (i < 10) { i++ }` → 10, `while (j > 0) { j-- }` → 10,
  `while (k < 10) { k += 3 }` → 4 via `strata dataflow --analysis
  trip-count`.
- Flip E2E (from #386 verification): `while (0 < i) { i-- }` from
  `i = 10` → `[1, 10]`; `for (i = 0; 5 > i; i++)` → `[0, 4]`.
