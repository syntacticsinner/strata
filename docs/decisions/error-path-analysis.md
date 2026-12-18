# Error-path reachability analysis

- **Status:** Accepted — implemented 2026-12-14; `reaches_exit`
  semantics refined 2026-12-17 for catch-handler producers
  (AUDIT-DF-010, see revisit conditions)
- **Date:** 2026-12-14

## Context and forces

Capability X9 (`docs/planning/capability-extensions.md`) calls for
error/exception-flow CFG edges so analyses can distinguish "this path
succeeds" from "this path propagates an error". The annotation slice
([`error-flow-edges.md`](error-flow-edges.md)) records
`FunctionGraph::error_edges` — today populated only by the Rust `?`
lowering (`from` → shared exit block) — and deferred the consumer:
"uncaught-error reachability, error-only taint, X12-adjacent
`Result`/`Option` reasoning". This record covers the first consumer.

The natural first question is the one the annotation decision named
first: does the error destination propagate out of the function
uncaught, and how much of the CFG is reachable *only* through error
flow? Both are pure CFG reachability questions over the recorded
annotation — no new frontend work required.

## Decision

Add a twentieth data-flow analysis, `error-path`
(`core::dataflow::error_path_analysis`, `strata dataflow --analysis
error-path`), classifying each recorded error edge.

- **`ErrorPath`** reports, per edge: `from`/`to` block ids,
  `reaches_exit` (the destination is a sink, or can reach one
  staying inside the error-only region — the failure propagates
  out of the function rather than being absorbed by a handler
  that merges back into normal flow), and
  `error_only_blocks` (blocks reachable from `to` that no all-normal
  path from the entry reaches, where "all-normal" may not traverse
  *any* recorded error edge).
- **Consistency guard:** an edge is reported only when `to` is a
  recorded successor of `from`. This doubles as the drift check the
  annotation decision flagged ("`error_edges`/`successors` can
disagree — no validator yet"): inconsistent annotations are skipped
rather than analyzed.
- **Fact shape:** results persist as `error_path` facts
  (`Fact::ErrorPath`) under `analysis="error-path"` — an
  evidence-family fact like `interval_bound`, not a finding (absent
  from `FINDING_FACT_TYPES`), so baselines/concepts are unaffected.
- **Cost:** one normal-reachability BFS per function plus one BFS per
  error edge — O(edges × (blocks + successors)), fine at current CFG
  sizes.

## Alternatives considered

- **Error-only *uses* (report variable uses inside the error-only
  region):** rejected for the first slice — with only the Rust `?`
  producer the error-only region is usually empty or trivial (the
  shared exit is also normally reachable), so the signal would be
  noise until precise catch-handler producers land. The
  `error_only_blocks` count keeps the region measurable so a later
  slice can promote it to per-use facts.
- **Error-only taint (restrict `taint_analysis` to error edges):**
  deferred — needs a defined notion of tainted error values; X12
  `Result`/`Option` reasoning is the better foundation.
- **Validate-only pass (no facts):** rejected — reachability
  classification is cheap and immediately useful to consumers that
  will filter on `reaches_exit`.

## Consequences and trade-offs

- **Positive:** `?`-propagating edges are now machine-classified;
  `error_path` facts give downstream consumers (findings,
  explanations, X12 variant reasoning) a stable handle; inconsistent
  annotations are surfaced as absence rather than silent wrong
  answers.
- **Negative:** for Rust `?` every edge `reaches_exit` (the
  destination *is* the exit block), so the discriminating signal is
  mostly `error_only_blocks` — thin until catch producers land.
- **Trade-off:** `error_only_blocks` treats *all* recorded error
  edges as blocked for the normal-reachability pass, so two `?`
  edges to the same exit don't mask each other; a function whose
  only exit is via `?` reports the exit block as error-only even
  though semantically it is "the" exit — documented approximation.

## Evidence

- `core/src/dataflow.rs` — `ErrorPath`, `error_path_analysis`,
  `ANALYSES` entry; tests `error_path_*`
- `core/src/fact_store.rs` — `Fact::ErrorPath` variant, `error_path`
  encode/decode, provenance accessor
- `core/src/explain.rs` — `fact_ref` key `function|from->to`
- `core/src/passes.rs` — `dataflow.error-path` registry entry
- `cli/src/dataflow.rs` — `error-path` arm emitting `error_path`
  facts
- `docs/decisions/error-flow-edges.md` — annotation this consumes

## Assumptions and revisit conditions

- Assumes "reaches a sink" is the right uncaught-error test for all
  future producers; revisit when a producer records edges into
  handlers that *themselves* diverge (e.g. `catch` that rethrows) —
  may want edge kinds (`?`-propagation vs `throw`-to-catch).
  **Revisited 2026-12-17 (AUDIT-DF-010):** the #359 catch-handler
  producers made the original test vacuous — handler destinations
  reach the function-end sink through *normal* successors, so
  `reaches_exit` reported true for fully-handled exceptions. The
  sink search was first restricted to the error-only region, then —
  same day — replaced by propagation-exit membership per
  [`uncaught-propagation-exits.md`](uncaught-propagation-exits.md):
  `reaches_exit` now asks whether a recorded propagation exit
  (`raise`/`throw`/`?`-exit block) is reachable inside the
  error-only region, closing the `except: return` residual too.
- Revisit when: a second frontend populates `error_edges` (catch
  approximations stay untagged per the annotation decision — precise
  edges needed first); error-only uses or error-only taint become
  the goal (this slice measures the region, does not report its
  contents).
- **Amended 2026-12-18 — statement-level variant envs:** `PanicCall`
  gained an optional `pos`; `error_path_analysis` folds the source
  block's definitions that textually precede the call into the
  entry variant environment (`env_contains_at`), so
  `let x = Some(..); x.unwrap()` in one block suppresses while
  `x = None` earlier in the block disproves. Calls without a
  recorded position (older cache payloads) keep the conservative
  any-definition rule. `CACHE_FORMAT_VERSION` bumped to `"11"`.
