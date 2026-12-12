# Decision: Definitely-Null Analysis (First 2D/D6 Item-4 Slice)

**Status:** Accepted
**Date:** 2026-12-12 (implemented same day; record written
retroactively — see "Retroactive decisions" in `README.md`)

## Context and forces

Roadmap 2D/D6 item 4 calls for null/optional-value reasoning over the
CFG data-flow substrate. Constraints:

- `ConstValue` already carries frontend-summarized literal right-hand
  sides into `Definition.value`; null literals are the natural first
  slice because every lowering already distinguishes them syntactically.
- Maybe-null tracking (a variable that is *possibly* null on some
  path) needs a lattice over {not-null, maybe-null, definitely-null}
  per variable plus path joins — strictly more machinery, and its
  main consumer (null-dereference findings) is only actionable once
  dereference sites are modeled.
- Rust `Option`/`None` is a different mechanism (enum variants, not
  literals) and would need pattern/variant modeling first.
- Analyses must terminate on loops, stay cheap at corpus scale, and
  carry provenance and stated limitations.

## Decision

`core::dataflow` gains `null_analysis`, a forward **must**-analysis
that reports uses of variables bound to null on *every* reaching path:

- **Null literals.** `ConstValue::Null` records each language's null
  literal in `Definition.value` summaries: `None` (Python `none`),
  `null`/`undefined` (JS/TS), `nil` (Go), `null_literal` (Java),
  `null`/`nullptr` (C/C++). All eight CFG lowerings populate it via
  the shared `rhs_value` paths.
- **Propagation.** The per-variable environment tracks the set of
  variables *definitely* null at each program point. `DefValue::Var`
  copies inherit nullness; every other definition shape kills it;
  joins intersect (a variable is definitely-null after a merge only
  if it was on every incoming edge). `DefValue::Expr`/`Const` and
  `value: None` definitions all kill.
- **Sinks.** Recorded `VariableUse`s whose variable is
  definitely-null are reported as `NullUse` results — the same sink
  shape as taint, including `call_context` callee attribution when
  the use feeds a recorded call argument/receiver.
- **Lattice interactions.** `Null` is falsy for `branch_pruning` and
  folds `!null` to `true` under constant propagation (matching
  `guard_is_false`/`eval` truthiness); interval analysis maps `Null`
  to `Top` (non-integer).
- **Results.** `null_use` facts persist via
  `strata dataflow --analysis null-analysis`; the fact family joined
  `DATAFLOW_FINDING_FAMILIES` for `dataflow_evidence` concept
  predicates.

## Alternatives considered

- **Maybe-null must/may hybrid up front:** reports "possibly null"
  uses, which is the actually-useful finding shape, but triples the
  state (three lattice values per variable, join = union for
  may-null) and produces many more facts on typical code. Deferred —
  the definitely-null slice proves the plumbing (literal recording,
  sink reporting, `call_context`, fact family) cheaply first.
- **Model `Option`/`Result` variants:** the highest-value Rust
  consumer, but variant/enum modeling is a prerequisite that does not
  exist yet; kept as follow-up roadmap work.
- **Fold into taint analysis:** both are forward data-flow analyses,
  but their lattices and sink semantics differ (must vs may,
  definitely-null vs unmodeled-source). Separate analyses keep each
  documented subset small.

## Consequences

- `strata dataflow --analysis null-analysis`, `null_use` facts, the
  `dataflow.null-analysis` pass, and the `null_analysis` entry in
  `ANALYSES` are additive; non-`editor` profiles pick it up
  automatically.
- Precision is deliberately narrow: only *definitely*-null uses are
  reported. Absence of a `null_use` fact does **not** mean a use is
  safe — maybe-null flows are invisible to this slice.
- `null`/`undefined` collapse to one `Null` value in JS/TS: the
  analysis cannot distinguish them (documented limitation).
- Known limits: no dereference modeling (findings need a consumer),
  no interprocedural flow, no path sensitivity, `Option`/`Result`
  unmodeled.

## Last updated

2026-12-12
