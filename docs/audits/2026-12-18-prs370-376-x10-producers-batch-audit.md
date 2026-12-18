# Audit — PRs #370–#376 Batch (X16 Candidates, X10 Producer Sweep, Compound-Assign Lowering)

**Date:** 2026-12-18
**Scale:** Scoped diff audit (PR-granularity, change-level review)
**Type:** Correctness / soundness review of landed changes
**Scope:** Squash commits `ed58986` (#370), `ea7414a` (#371),
`716e2f4` (#372), `39056ed` (#373), `bea038f` (#374), `b20f0f6`
(#375), `821d3d6` (#376) on `main`:

- `ed58986` — X16 `call_candidate` hints (`test_coverage`
  `include_candidates`, `TestCoverage.candidates`,
  `strata test-impact --candidates`); AUDIT-CLI-007 fix
  (`FactStore::query_page_rows`, `cli::diagnostics::collect_filtered`
  pagination-aware suppression); dead-code `entity_text` narrowed to
  `fact:symbol:` premise ids
- `ea7414a` — Rust `while` induction producer (`while_induction`,
  region ids, unsafe-shape gates)
- `716e2f4` — Rust `compound_assignment_expr` lowering to defs with
  spelled-out `x <op> e` `DefValue::Expr` summaries (arithmetic ops
  only); enables `while i < n { i += k }` induction
- `39056ed`/`bea038f`/`b20f0f6`/`821d3d6` — C/C++, JS/TS, Python
  `range`, and Java `for`-clause induction producers (near-identical
  `for_induction`/`for_init_start`/`is_positive_step` recognizers)

Docs-only hunks excluded from line-level review.

## Coverage

**Inspected:**

- `core/src/dataflow.rs` — `loop_region` (fwd(body) ∩ bwd(latch)),
  `induction_bound_interval`, `induction_bounds` consumer: header
  exclusion, `defs == 1` in-region guard, `outs[region.header]`
  bound evaluation; `BinOp::Div`/`Rem` `checked_div`/`checked_rem`
  truncation semantics vs. language `/=`/`%=`
- `core/src/fact_store.rs` — `query_page_rows` cursor rule
  (full-page ⇒ last-row-id cursor, short page ⇒ EOF)
- `cli/src/diagnostics.rs` — `collect_filtered` page loop:
  per-row `matched`/`malformed`/`suppressed` accounting, `consumed`
  id cursor on `hit_limit`, `next`-cursor continuation
- `cli/src/deadcode.rs` — `dead_code_entity_text` premise-id
  matching
- `core/src/testimpact.rs` + `cli/src/testimpact.rs` —
  `candidate_hints` exercised-set exclusion
- `frontends/src/rust/cfg.rs` — `compound_assignment_expr`
  dispatch (statement + expression positions), `compound_op`
  mapping, synthesized `x <op> e` values; `while_induction`
  region computation and update-shape gate
- `frontends/src/c/cfg.rs`, `frontends/src/js/cfg.rs`,
  `frontends/src/python/cfg.rs`, `frontends/src/java/cfg.rs` —
  `for_induction`/`for_init_start`/`is_positive_step` recognizers,
  `range_bounds` (Python), region-id mapping, `inductions` field
  wiring into both `FunctionGraph` construction sites per frontend
- End-to-end: `strata dataflow --analysis induction-bounds` on C,
  JS, and Python fixtures (ascending bounds emitted; descending
  and `!=` shapes emit nothing)

**Not inspected:** corpus-scale performance of the extra
`FunctionGraph` field population; Go/Rust recognizers (covered by
the prior batch audit and unchanged this batch); analyses consuming
`Definition.value` beyond constant propagation/available
expressions (the compound-assign value summaries feed all of them —
semantics verified for arithmetic ops only).

## Findings

No defects found. Observations recorded for the record:

- **AUDIT-OBS-001 — recognizer quadruplication.** The C, JS, Java,
  and Python `for`-clause recognizers are near-identical
  (~150 lines each) with per-grammar adaptations (declaration
  shapes, operator fields, splat/keyword rejection). Divergence
  risk is real but bounded — each frontend's tests pin its own
  accept/reject matrix, and the consumer-side `defs == 1` +
  header-exclusion invariants are shared. Not a defect; a shared
  helper is not practical across four tree-sitter grammars.
- **AUDIT-OBS-002 — `LoopRegion.exit` is write-only.** Every
  producer stamps `region.exit` (post-loop block) and the consumer
  bounds-checks it (`dataflow.rs:3254`) but never reads it
  semantically — `loop_region` uses only header/body/latch.
  Harmless dead annotation today; becomes load-bearing if a
  post-loop-exit-values consumer lands (the X10 documented
  deferral).
- **AUDIT-OBS-003 — compound-assign `DefValue` precision is
  arithmetic-only by construction.** `&=`/`|=`/`^=`/`<<=`/`>>=` keep
  `value: None` (no `Expr` spelling for bitwise ops), and
  `/=`/`%=` map to `BinOp::Div`/`Rem` whose `checked_div`/`checked_rem`
  truncation matches Rust/C-family integer semantics. JS `x /= e`
  was not touched (JS `/` is float division — correctly out of
  scope since JS compound values were never summarized).
- **AUDIT-OBS-004 — `range`/`for`-init spelling assumptions.**
  Python `for i in range(...)` matches the bare `range` identifier
  and C/JS/Java initializers match syntactic shapes only — a
  user-defined `range` or unusual init still records an induction.
  Consistent with the codebase's documented spelling-based
  conventions (`DefValue::Variant` notes the same class of
  false-positive source); interval results stay over-approximations
  of *some* loop, and the `defs == 1` guard rejects bodies that
  rebind the variable.

## Verification notes

- `cargo test --workspace`, `cargo clippy --workspace --all-targets
  -- -D warnings`, `cargo fmt --check` — all green on `main` at
  `821d3d6`.
- Region-membership reasoning re-verified for the clause
  producers: `break`/`return` paths that rebind the induction
  variable cannot reach the latch, so their defs fall outside
  `loop_region` and the consumer's `defs == 1` guard remains sound;
  `for`-`else` blocks are excluded from the region (not ancestors
  of the latch).
