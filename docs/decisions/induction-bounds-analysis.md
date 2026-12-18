# Induction-bound analysis

- **Status:** Proposed
- **Date:** 2026-12-14

## Context and forces

Capability X10 (`docs/planning/capability-extensions.md`) calls for
loop induction-variable → trip-count inference. The annotation slice
([`loop-induction-bounds.md`](loop-induction-bounds.md)) records
canonical `for i in a..b` bounds on `FunctionGraph::inductions`, and
its revisit conditions anticipated exactly this consumer: "bounds may
need step size or CFG block ids". Interval analysis
([`interval-analysis.md`](interval-analysis.md)) already widens loop
variables to `[init, ∞)` — the induction bounds are the information
needed to tighten that at uses inside the body.

Two integration shapes were possible: refine the interval fixpoint
itself, or ship a separate analysis consuming the annotations. The
decision record deferred the widening/narrowing interaction as "its
own design and tests"; a separate analysis keeps that risk out of the
shipped `interval-analysis` while still producing machine-readable
bounds.

## Decision

Add a nineteenth data-flow analysis, `induction-bounds`
(`core::dataflow::induction_bounds`, `strata dataflow --analysis
induction-bounds`), that reports refined per-use intervals for
recorded induction variables.

- **`LoopInduction::region`** (`Option<LoopRegion>` — `header`/`body`/
  `latch`/`exit` block ids) is stamped by the lowering once the loop's
  blocks exist; the Rust `gen_for` lowering is the first producer.
  `None` on older payloads — the analysis skips those. Serde-defaulted,
  and `CACHE_FORMAT_VERSION` bumped to 4 so stale cached graphs are
  never reused.
- **Region membership** is computed, not stored: blocks
  forward-reachable from `body` that can reach `latch`. This excludes
  the header (bounds evaluate once, before the pattern binding) and
  the exit/post-loop continuation — matching the induction variable's
  scope — without enumerating body blocks at lowering time (nested
  control flow creates blocks dynamically).
- **Bound evaluation** reuses `Expr::eval_interval` under the header
  block's exit interval environment (`interval_envs`), so symbolic
  bounds (`0..n`) refine the bounded side only. `start` contributes
  its interval lower bound; `end` contributes `hi` for inclusive
  ranges and `hi - 1` for exclusive ones (integer step of 1).
- **Per-use refinement** intersects the bound interval with the
  widened interval environment at each recorded use inside the region
  and reports only strictly-tighter results as `IntervalFact`s —
  persisted as `interval_bound` facts under
  `analysis="induction-bounds"` (same fact family as
  `interval-analysis`, distinguished by the `analysis` field, matching
  the `null-analysis`/`maybe-null-analysis` precedent).
- **Conservative skips:** inductions with no region ids, out-of-range
  ids, an empty proven range (`a..b` with `a >= b` on point bounds),
  or any second definition of the variable inside the region
  (shadowing `let`, nested-loop re-binding) produce no facts.

## Alternatives considered

- **Integrate into `interval_analysis`'s fixpoint** (per-edge guard
  strengthening at the latch): Pros — single analysis, tighter envs
  everywhere including post-loop. Cons — the widening/narrowing
  interaction the annotation decision deferred; risks destabilizing
  a shipped analysis for a first consumer.
- **Facts-only at lowering time:** rejected with the annotation
  design — loses per-function locality and re-derives what the
  lowering knows.
- **Report interval facts even when not tighter:** rejected — would
  duplicate `interval-analysis` output; the analysis exists to add
  information.

## Consequences and trade-offs

- **Positive:** machine-identifiable refined bounds for Rust range
  loops; zero blast radius on existing analyses (additive field +
  new analysis); `for i in 0..10` now yields `i ∈ [0, 9]` at body
  uses instead of `[0, ∞)`.
- **Negative:** region recomputation per analysis run is O(blocks +
  edges) per induction — fine at current CFG sizes; `interval_envs`
  is recomputed (same cost class as `interval-analysis` itself).
- **Trade-off:** point-interval results are reported (unlike
  `interval-analysis`, which defers them to constant propagation) —
  induction variables are never constant-propagated, so a point like
  `for i in 5..6` → `i ∈ [5,5]` is new information, not duplication.
- **Known gaps:** step sizes other than +1 unmodeled for Rust `for`
  (Rust `while` slice accepts any positive constant step); bounds
  evaluated at the header exit env ignore per-iteration refinement
  (sound over-approximation); Rust `while` requires the update to be
  the region's single `var = var + k` / `var += k` definition
  exiting only to the condition header with no later in-block use —
  mid-body updates, post-update uses, and non-`+` step forms
  (`-=`, `*=`, bitwise ops) stay unmodeled.

## Evidence

- `core/src/dataflow.rs` — `LoopRegion`, `LoopInduction::region`,
  `loop_region`, `induction_bound_interval`, `induction_bounds`,
  `ANALYSES` entry; tests `induction_bounds_*`
- `frontends/src/rust/cfg.rs` — `gen_for`/`gen_while` stamp region
  ids; `for_range_records_induction_bounds` and the `while_*`
  tests assert recorded bounds
- `frontends/src/c/cfg.rs` — `gen_for` records C/C++ clause
  inductions; `for_clause_*` tests assert recorded/rejected shapes
- `frontends/src/js/cfg.rs` — `gen_for` records JS/TS clause
  inductions (shared with `ts::cfg`); `for_clause_*` tests assert
  recorded/rejected shapes
- `frontends/src/python/cfg.rs` — `gen_for` records `range(...)`
  inductions via `range_bounds`; `for_range_*` tests assert
  recorded/rejected shapes
- `frontends/src/java/cfg.rs` — `gen_for` records clause
  inductions; `for_clause_*` tests assert recorded/rejected shapes
- `cli/src/dataflow.rs` — `induction-bounds` arm emitting
  `interval_bound` facts
- `core/src/passes.rs` — `dataflow.induction-bounds` registry entry
- `docs/decisions/loop-induction-bounds.md` — annotation this
  consumes

## Assumptions and revisit conditions

- Assumes step-1 integer ranges are the only induction shape worth
  refining; revisit when a second frontend produces inductions
  (per-language bound kinds may be needed) or when trip-count (not
  just per-use bounds) becomes the goal — that likely wants the
  fixpoint-integrated shape rejected above.
- Revisit when: `while`-style induction recognition lands; a consumer
  needs post-loop exit values (`i == end`-ish), which this analysis
  deliberately does not report.
- **Amended 2026-12-18 — Go clause producer + header exclusion:**
  `frontends::go` now records `LoopInduction`s for C-style
  `for i := start; i <cmp> end; <step>` clauses (`i++`, `i += k`,
  `i = i + k` with positive constant steps only; descending and
  op-assign initializers rejected). The condition block is recorded
  as `region.header`, and `induction_bounds` now skips the header
  block when refining uses: for while-style loops the header *is*
  the on-cycle condition block where the variable legitimately
  exceeds the end bound — refining it would be unsound. Rust `for`
  headers never contain pattern-variable uses, so behavior there is
  unchanged.
- **Amended 2026-12-18 — Rust `while` producer:** `gen_while` now
  records `LoopInduction`s for `while var < end { ...; var = var +
  k }` shapes (`<`/`<=` only, variable on the left, k a positive
  integer constant — `var += k` and other step forms stay
  unmodeled). The condition block serves as both `region.header`
  and `region.latch` (`continue` and the back edge both target it),
  so `loop_region` covers every loop-internal block. Soundness gates
  beyond the Go producer's: the update must be the region's *single*
  `var` definition, its block's only successor must be the header
  (nothing in-region executes after it in an iteration), and no use
  of `var` may follow it in that block — a post-update use could
  observe `var == end` and the `[start, end)` refinement would be
  unsound. `start` is the last pre-header `var` definition when its
  value summarizes to an expression (`None` leaves the lower bound
  open, e.g. for parameters).
- **Amended 2026-12-18 — compound assignments lowered:** tree-sitter
  parses `x += e` (and `-=`, `*=`, `/=`, `%=`, bitwise/shift forms)
  as `compound_assignment_expr`, which previously fell through to
  the expression-statement arm and recorded **no definition** — a
  lowering gap affecting every analysis, not just induction.
  `gen_assign` now handles the kind: identifier targets record a
  def whose `value` is the spelled-out `x <op> e` `Expr` for
  arithmetic ops (`&=`/`|=`/`^=`/`<<=`/`>>=` keep `value: None` —
  no `Expr` spelling), and `x += k` therefore satisfies the Rust
  `while` induction update shape with no recognizer change.
  Side benefit: compound defs now feed constant propagation
  (`x = 5; x += 1` → `x ∈ [6,6]`-style precision where the
  expression subset allows).
- **Amended 2026-12-18 — C/C++ `for`-clause producer:** the shared
  `c::cfg` builder (C and C++) now records `LoopInduction`s for
  `for (init; var <cmp> end; step)` clauses — `var++`/`++var`,
  `var += k`, `var = var + k`/`var = k + var` with `k` a positive
  integer constant only; `<`/`<=` conditions with the variable on
  the left. `region.header` is the condition block, `region.latch`
  the update block (`region.body`/`region.exit` the body entry and
  post-loop block), so `loop_region` covers the whole cycle
  including the update block. `start` comes from the initializer
  when it binds `var` (`i = e` or a lone `T i = e` declaration);
  anything else leaves the lower bound open. `!=` conditions,
  variable-on-the-right comparisons, comma updates, non-constant
  steps, and missing update clauses stay unmodeled.
- **Amended 2026-12-18 — JS/TS `for`-clause producer:** the shared
  `js::cfg` builder (JavaScript and TypeScript) records
  `LoopInduction`s for three-clause `for` loops — `let`/`var i = e`
  or bare `i = e` initializers, `<`/`<=` conditions with the
  variable on the left, and `i++`/`++i`/`i += k`/`i = i + k` steps
  with `k` a positive integer constant. Region ids match the C/C++
  producer (header = condition block, latch = update block).
  `for-in`/`for-of`, comma updates, `!=` conditions, non-constant
  steps, and missing update clauses stay unmodeled.
- **Amended 2026-12-18 — Python `range` producer:** `gen_for`
  records `LoopInduction`s for `for var in range(...)` — the
  canonical counted loop. `range(stop)` records start 0;
  `range(start, stop[, step])` summarizes both bounds, requiring a
  three-argument step to be a positive integer constant (descending
  `range(n, 0, -1)` and non-constant steps stay unmodeled). Splat
  and keyword arguments are rejected (arity unknowable); non-`range`
  iterables, non-identifier targets, and tuple unpacking stay
  unmodeled. `region.header` is the iterable-evaluation block
  (excluded from refinement — a `range(i, ...)` use there reads the
  *outer* `i`), `region.body` the pattern-bind/body block,
  `region.latch` the next-iteration block, `region.exit` the
  post-loop block; `loop_region` covers body + latch.
- **Amended 2026-12-18 — Java `for`-clause producer:** `gen_for`
  records `LoopInduction`s for `for (init; var <cmp> end; step)` —
  `T i = e` local declarations or `i = e` initializers,
  `<`/`<=` conditions with the variable on the left, and
  `i++`/`++i`/`i += k`/`i = i + k` steps with `k` a positive
  integer constant. Region ids match the C/C++ producer. Enhanced
  `for` (`for (T x : xs)`), `!=` conditions, non-constant steps,
  and missing update clauses stay unmodeled.
- **Amended 2026-12-18 — descending inductions:** `LoopInduction`
  gained `descending` (serde-defaulted `false`). Descending loops
  (`for (i = n; i > 0; i--)`, `while i > 0 { i -= 1 }`) invert the
  bound roles: `start` bounds the variable's *upper* side and `end`
  its *lower* side — exclusive `>` contributes `end.lo + 1`,
  inclusive `>=` contributes `end.lo` (`inclusive` doubles as the
  `>=`-vs-`>` marker). Point-bound empty-range checks invert
  accordingly (`start < end` proves no iteration). Producers must
  pair the condition direction with a matching constant step —
  descending requires `--`/`-= k`/`= var - k`, ascending `++`/`+= k`/
  `= var + k` (`= k - var` is not monotone and never matches) — so
  `for (i = n; i > 0; i++)` records nothing. Rust `while`, the
  shared C/C++ `for`-clause producer (covering C and C++), the
  shared JS/TS three-clause `for` producer, the Java `for`-clause
  producer, the Go clause producer (`for j := n; j > 0; j--`), and
  Python `range(start, stop, -k)` negative-step `for` loops all emit
  descending inductions.
- **Amended 2026-12-18 — Python `while` producer + augmented
  values:** `assign_parts` now records the spelled-out `x <op> e`
  `DefValue::Expr` for arithmetic augmented assignments (`+=`, `-=`,
  `*=`, `/=`, `%=`; `//=`/`**=`/bitwise/shift forms keep `value:
  None`) — the same lowering gap Rust compound assignments had, with
  the same constant-propagation benefit. `gen_while` records
  `LoopInduction`s for `while var <cmp> end:` bodies whose update is
  the region's single `var` definition exiting only to the header
  with no post-update uses — `<`/`<=`/`>`/`>=` with the variable on
  the left, constant positive steps only, direction-matched
  (`+=`/`= var + k` ascending, `-= `/`= var - k` descending).
  `region.header`/`latch` is the condition block (it doubles as the
  back-edge target); `while ... else` clauses sit outside the region.
- **Amended 2026-12-18 — `while`-style producers for C/C++, JS/TS,
  Java, and Go:** the remaining canonical loop shapes now record
  `LoopInduction`s. Each frontend gained def-value synthesis so
  in-body updates carry the spelled-out `x <op> e` shape — C
  `gen_update` (`i++`/`i--` → `i ± 1`) and compound `gen_assignment`
  (`+=`/`-=`/`*=`/`/=`/`%=`, new `compound_assign_op`), JS `gen_assign`
  (augmented ops) + `gen_update` (`++`/`--`, shared with TS), Java
  `gen_assign` + `gen_update` (Java `update_expression` carries no
  operator field — detected via `++`/`--` text), and Go `gen_inc_dec`
  (`i++`/`i--` → `i ± 1`) + `gen_assign` compound ops (`+=`/`-=`/
  `*=`/`/=`/`%=`, new `compound_assign_op`; `i = i ± k` already
  summarized via `rhs_value`→`binary_def_value`). Each `while`
  recognizer mirrors the Python/Rust shape: `var <cmp> end` with the
  variable on the left (`<`/`<=`/`>`/`>=`), exactly one `var`
  definition in the loop region shaped `var ± positive-const`
  direction-matched to the comparison, the update's block exiting
  only to the header, and no `var` use after the update in its own
  block. Go's while-style loop is the condition-only `for cond {}`
  form (`gen_for_clause` with no init/update clauses); its condition
  block doubles as header *and* latch. C conditions arrive wrapped in
  `parenthesized_expression` (unwrapped via `unparen`); Go conditions
  unwrap `expression_list`/`parenthesized_expression` via the new
  `unwrap_expr`.
- **Amended 2026-12-18 — `induction-exit` analysis:** a new
  data-flow analysis (`core::dataflow::induction_exit_bounds`,
  `strata dataflow --analysis induction-exit`, pass
  `dataflow.induction-exit`) consumes the previously write-only
  `LoopRegion::exit` ids. For each `LoopInduction` whose region
  update def carries a constant positive step (extracted via
  `induction_step` from the spelled-out `var <op> e` `DefValue` —
  Python `range` bindings and Rust `for` patterns carry no step
  and are skipped), it computes the guard-failure exit interval:
  ascending `i < end` → `i >= end` with overshoot `<= end.hi - 1 +
  k`, `i <= end` → `i >= end + 1` with `<= end.hi + k`; descending
  mirrors (`i > end` → `i <= end`, `i >= end` → `i <= end - 1`).
  Empty-range inductions exit with the start value. The seed is
  hull-joined with the in-body interval when the exit block has a
  reachable non-header predecessor (`break`/early exits keep
  in-body values), then propagated forward with joins, cycle
  widening (`interval_lat_widen`), and `interval_transfer`
  redefinition — reporting `interval_bound` facts under
  `analysis="induction-exit"` only where strictly tighter than the
  standard interval environment. E2E: `while (i < 10) { i++ }`
  post-loop use reports `[10, 10]` where `interval-analysis`
  alone gives `[10, +inf)`.
- **Amended 2026-12-18 — flipped comparisons:** every
  comparison-based recognizer (Rust/Python/JS/TS/Java `while`,
  C/C++/JS/TS/Java `for` clauses, Go `for cond {}` and clause
  `for`, C/C++ `while`) now accepts the induction variable on
  either side of `<`/`<=`/`>`/`>=`. `end > var` normalizes to
  `var < end` via `swap_cmp` (Expr-based recognizers) or a
  per-frontend `flip_cmp_text` (syntax-level recognizers). When
  both operands are variables (`n > i`), recognizers try the left
  binding first, then the right — the in-region single-def and
  step-shape checks pick the variable actually updated, so `n > i`
  with `i++` records `i` ascending toward `n`, not `n` descending
  toward `i`. The shared tail of each recognizer moved into a
  `*_for`/`while_induction_for`/`for_induction_for` helper tried
  per candidate. `range()`-based producers (Rust `for`, Python
  `for ... in range`) have no comparison operand and are
  unaffected. E2E: `while (0 < i) { i-- }` from `i = 10` reports
  `[1, 10]` via `strata dataflow --analysis induction-bounds`.
- **Amended 2026-12-18 — `trip-count` analysis:** a new data-flow
  analysis (`core::dataflow::trip_count_bounds`, `strata dataflow
  --analysis trip-count`, pass `dataflow.trip-count`) computes the
  exact iteration count when `start`/`end` const-evaluate to
  intervals and the step is a known positive constant. `LoopInduction`
  gained a serde-defaulted `step: Option<i64>` field — producers
  record it only where the step magnitude is not recoverable
  consumer-side (Python `range(..., step)`, Rust `for` implicit
  step 1); all other producers leave it `None` and the consumer
  falls back to `induction_region_step`, which prefers the
  producer-recorded value and otherwise extracts `i <op> k` from
  the region's single def. Count = `ceil(span / step)` (ascending)
  or `ceil(-span / step)` (descending), +1 when `inclusive`,
  clamped at 0 for empty ranges. Symbolic/open bounds and
  non-constant steps are skipped. Emits `trip_count` facts
  (`function`, `variable`, `pos`, `count`) — a new `Fact` variant — through the pass registry,
  explain path, and CLI. E2E: `while (i < 10) { i++ }` → 10,
  `while (j > 0) { j-- }` → 10, `while (k < 10) { k += 3 }` → 4.
- **Amended 2026-12-18 — trip-count `exact` flag + exit-analysis
  step guard:** `TripCountFact`/`Fact::TripCount` gained an
  `exact: bool` field (serde-defaulted on the analysis payload,
  `false` on pre-flag stored payloads — conservative). The
  consumer computes it via `loop_has_early_exit`, an edge-scan of
  the `loop_region` block set (plus header and latch) for
  successors leaving the loop other than the header's
  guard-failure edge to `region.exit` — `break`/`return`/`throw`/
  `goto` early exits make `count` an upper bound (`exact =
  false`); unrecorded regions also report `false` since exactness
  cannot be proven. The `strata dataflow --analysis trip-count`
  text output appends "(upper bound)" for inexact counts. The
  same-day audit of the X10 arc also added a `step <= 0` guard to
  `induction_exit_bounds` mirroring `trip_count_bounds` (latent —
  no producer records non-positive steps). E2E: `while (i < 10)
  { i++ }` → `trip-count 10` exact; `while (j < 10) { if (c)
  break; j++ }` → `trip-count 10 (upper bound)`.
