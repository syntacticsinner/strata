# Decision: Interval Analysis over Integer Ranges

**Status:** Accepted
**Date:** 2026-12-10

## Context and forces

Roadmap 2.2 calls for abstract interpretation beyond constant
propagation. Constant propagation (`constant_propagation`) uses a
{constant, overdefined} lattice: any join of two different constants
collapses to `Overdefined`, so `if (c) { x = 0 } else { x = 10 }`
teaches the analysis nothing about `x` — yet `x > 5` is still not
provable either way, while `x > 15` *is* statically false. Branch
pruning (`branch-pruning`) could only fold guards whose operands were
single constants.

Constraints:

- Reuse the existing machinery: `Definition.value` summaries
  (`DefValue`/`Expr`) and the per-block fixpoint shape of
  `const_envs`, rather than a second expression language or IR.
- Termination on loops is mandatory — naive interval propagation on
  `i = i + 1` never converges without widening.
- Soundness over precision: the domain must over-approximate (a
  may-analysis), never claim a bound that does not hold on some path.
- Frontends summarize `i64`-range literals only; results must degrade
  to "unknown" (`Top`) for anything else.

## Decision

`core::dataflow` gains `interval_analysis`, a forward may-analysis
over a per-variable lattice {integer interval, `Top`}:

- **Domain.** `IntervalLat::Interval { lo, hi }` holds inclusive
  `Option<i64>` bounds (`None` = unbounded); `Top` covers
  non-integer, unknown, and unrepresentable values. Evaluation works
  in `i128` with `i128::MIN`/`MAX` sentinels for infinities so `i64`
  operand arithmetic cannot overflow; results outside the `i64`
  domain collapse to `Top`.
- **Transfer.** `Expr::eval_interval` mirrors `Expr::eval`: literals
  become point intervals, variable references look up the environment,
  `+ - *` use endpoint hulls (`0 * ±∞ = 0` keeps hulls exact), `/`
  requires a finite zero-free divisor, `%` bounds by divisor
  magnitude, comparisons return `{0}`/`{1}`/`{0,1}` when the operand
  intervals decide them, and `&&`/`||`/`!` reduce through truth
  intervals. Non-summarizable definitions (`value: None`) are `Top`.
- **Join and widening.** Block entries join predecessor exits as the
  interval hull; a variable missing from any predecessor joins to
  `Top`. Widening at each join jumps any bound that grows past the
  previous iteration straight to infinity, so each variable's bounds
  move outward at most once — the fixpoint terminates. Predicates
  that have not run yet contribute bottom (skipped via a `computed`
  mask) because an empty environment would read as all-`Top` and
  poison may-analysis joins.
- **Guard strengthening.** Each [`BranchGuard`] edge refines the
  environment flowing along it before the join: `x > 5` on `p -> b`
  tightens `x`'s lower bound for `b`'s contribution only.
  Conjunctions (`&&`) refine sequentially on their true edge;
  disjunctions (`||`) join the refinements of their two sides — the
  interval hull keeps only bounds both sides agree on
  (`x > 5 || x > 3` leaves `x ≥ 4`), an infeasible side drops out, and
  both sides infeasible proves the edge dead (`x < 0 || x > 10`
  under `x ∈ [0, 10]`). Negations (`!`) swap the polarity, and
  `var <cmp> expr` comparisons (`< <= > >= ==`, any operand
  expressible as an interval — constants are the degenerate point
  case, `var <cmp> var` refines both sides) tighten bounds from the
  other operand's interval (`x < n` caps `x` at `n.hi - 1`); `!=`
  and non-comparison guards are ignored. A
  guard that contradicts the environment makes the edge infeasible —
  it contributes bottom to the join rather than `Top`. This is what
  lets `if (x > 5) { if (x > 5) ... }` prune the inner false edge and
  `if (x > 5 || x > 3) { if (x < 4) ... }` prune the inner true edge.
- **Results.** `interval_analysis` reports `IntervalFact` per use
  whose variable has a non-degenerate interval (point intervals are
  left to `constant_propagation`), persisted as `interval_bound`
  facts and exposed via `strata dataflow --analysis interval-analysis`.
- **Branch pruning.** `branch_pruning` now retries guards that
  constant propagation cannot decide under the interval environment
  at the end of the guard's source block; a guard evaluating to
  exactly `{0}` marks the edge dead. This is what makes
  `if (x > 15)` prunable when `x ∈ [0, 10]`.

## Alternatives considered

- **Sign/range-lite domains** (negative/zero/positive only): simpler,
  but strictly less precise than intervals for the same machinery.
- **Per-block interval facts instead of per-use facts:** coarser and
  smaller, but inconsistent with `constant_propagation`'s per-use
  reporting and less useful to consumers.
- **Rewriting the CFG using interval results:** deferred — pruning
  stays report-only, matching the `branch-pruning` decision.

## Consequences

- `strata dataflow --analysis interval-analysis` and
  `interval_bound` facts are additive; `ANALYSES`, the `PASSES`
  registry (`dataflow.interval-analysis`), and the CLI accept the new
  name.
- `branch-pruning` results may now come from either the constant or
  the interval engine; `DeadBranch` facts do not record which level
  proved them (accepted loss of provenance detail for now).
- Known limits: division/remainder by possibly-infinite divisors is
  `Top`, non-`i64` results collapse to `Top`, widening is one-shot
  (no narrowing iterations), `!=` guards and non-comparison guards do
  not refine (disjunctive joins keep only hull-agreed bounds), and
  loop bounds are typically `[init, ∞)` rather than exact trip
  counts.
