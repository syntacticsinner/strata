# Audit — PRs #379–#382 Batch (Descending Induction, While-Style Producers)

**Date:** 2026-12-18
**Scale:** Scoped diff audit (PR-granularity, change-level review)
**Type:** Correctness / soundness review of landed changes
**Scope:** Squash commits `dc7cb9a` (#379), `86af687` (#380),
`7de82e6` (#382 — carries the Python `while` producer commit that
was also opened separately as #381 and closed unmerged) on `main`:

- `dc7cb9a` — `LoopInduction.descending` (serde-defaulted `false`),
  descending branch in `induction_bound_interval` (inverted bound
  roles, `end.lo + 1` exclusive / `end.lo` inclusive, inverted
  point-bound empty-range check), Rust `while` descending
  recognition, `descending: false` at all prior construction sites,
  4 core consumer tests
- `86af687` — descending producers for JS/TS, Java, Go clause
  `for`, Python `range` negative step; Go `update_steps_var`
  `single_expression` unwrap fix
- `7de82e6` — Python `while` producer + augmented-assignment values
  (`assign_parts` `x <op> e` for `+=`/`-=`/`*=`/`/=`/`%=`, identifier
  targets only); `while_induction` recognizers + def-value synthesis
  for C/C++, JS/TS, Java, Go (`gen_update`/`gen_inc_dec` `++`/`--`
  → `±1`, compound `+=`/`-=`/`*=`/`/=`/`%=` → `x <op> e`)

Docs-only hunks excluded from line-level review.

## Coverage

**Inspected:**

- `core/src/dataflow.rs` — `induction_bound_interval` descending
  branch (`dataflow.rs:3217-3241`): `hi` from `start` interval,
  `lo` from `end` (`inclusive` doubles as `>=`-vs-`>` marker),
  `checked_add(1)?` overflow → whole induction skipped;
  empty-range inversion (`s < e || (s == e && !inclusive)`);
  ascending path unchanged
- `frontends/src/c/cfg.rs` — `while_induction` (`:1679`):
  `unparen` condition unwrap, `binary_expression` + operator field,
  lhs `identifier`-only, region = fwd(body) ∩ bwd(header),
  exactly-one-def scan, `DefValue::Expr(Binary)` step-shape gate
  (`Sub`+var-lhs+pos-const descending; `Add`+var-side+pos-const
  ascending), update-block successors ⊆ {header}, no post-update
  uses in def block (`expr_has_var`), start = last pre-header def;
  `gen_update`/`gen_assignment`/`compound_assign_op` value
  synthesis; call site `gen_while` (`:1660`) passes
  `(cond, c, cond_b, body_b, done)` — `c` is the pre-header block
- `frontends/src/js/cfg.rs` — same recognizer shape; `gen_assign`
  augmented branch gated on `l.kind() == "identifier"`;
  `compound_assign_op` includes `/=`→`Div`, `%=`→`Rem`
- `frontends/src/java/cfg.rs` — `gen_update` distinguishes `++`/`--`
  via node text (`update_expression` has no operator field);
  `contains("++")`/`contains("--")` is safe — `update_expression`
  only admits those two operators
- `frontends/src/go/cfg.rs` — `gen_for_clause` while-style branch
  gated on `init.is_none() && update.is_none()`; `while_induction`
  (`:830`) mirrors C with `unwrap_expr`
  (`expression_list`/`parenthesized_expression`) and `binary_parts`
  operator extraction; `gen_inc_dec` synthesizes `i ± 1`;
  `gen_assign` compound branch gated on `bound_ident` +
  `compound_assign_op` (`+=`/`-=`/`*=`/`/=`/`%=` only — `:=` and
  bitwise/shift ops fall through); `i = i ± k` already summarized
  via `rhs_value`→`binary_def_value`
- `frontends/src/python/cfg.rs` — `assign_parts` augmented branch
  gated on `identifier`/`keyword_identifier` left kind (attribute/
  subscript targets excluded); `aug_assign_op` arithmetic-only;
  `while_induction` reuses `guard_expr`→`Expr::Binary`
- Post-update-use coverage argument re-verified: the
  successors-⊆-{header} gate forces the update into the iteration's
  last block, so any later use is either a later statement in the
  same block (explicitly scanned) or unreachable in-region — the
  header block's own uses are excluded by the consumer
- End-to-end: `strata dataflow --analysis induction-bounds` on C,
  JS, Java, Go descending fixtures — `[1, 10]` reported; ascending
  param-bound loops report nothing (interval env already covers —
  strictly-tighter rule, expected)

**Not inspected:** Rust `while` descending details (covered by the
prior batch audit pattern + this batch's core tests); corpus-scale
performance; TS-specific syntax beyond the shared JS builder.

## Findings

No defects found. Observations recorded for the record:

- **AUDIT-OBS-001 — recognizer multiplication continues.** The
  batch adds five near-identical `while_induction` recognizers
  (~190 lines each) alongside the six `for`-clause recognizers
  logged as OBS-001 in the prior batch audit. Same assessment:
  divergence risk is bounded by per-frontend accept/reject test
  matrices and shared consumer invariants (`defs == 1`, header
  exclusion, successors gate); a shared helper remains impractical
  across eight tree-sitter grammars.
- **AUDIT-OBS-002 — `/=`/`%=` inherit integer `Div`/`Rem`
  semantics in JS and Python.** `compound_assign_op`/
  `aug_assign_op` map `/=`→`BinOp::Div`, `%=`→`BinOp::Rem`, whose
  `eval_binop`/`iv_arith` are integer truncating ops — but JS `/`
  is float division and Python `/` is true division (Python `//`
  floor division is not distinguished at all). This is **not a
  new defect class**: the plain `binop` mappings already sent
  `a / b`/`a % b` to the same integer ops before this batch, so
  `x = i / 2` was already summarized identically. The compound
  forms now match the established (approximate) convention.
  Recorded here so a future float-aware `Expr`/`ConstValue` pass
  knows the assumption predates this batch.
- **AUDIT-OBS-003 — PR #381 landed via #382, not its own merge.**
  `feat/x10-while-producers` carried the Python `while` commit
  unmerged; squash-merging #382 applied it (`37dad24` is not an
  ancestor of `main`; the content arrived inside `7de82e6`). #381
  was closed as superseded with a pointer comment. No code impact
  — `python/cfg.rs` on `main` has exactly one `while_induction`
  definition — but the branch/PR topology meant the Python slice's
  CI ran under #382's checks, not its own. Process note for
  future rounds: merge each PR before branching the next.
- **AUDIT-OBS-004 — Go while-style latch == header verified
  sound.** `for cond {}` records `latch: cond_b` (== `header`).
  `loop_region`'s fwd(body) ∩ bwd(latch) still yields exactly the
  loop-internal blocks: `done` cannot reach the latch and
  pre-header blocks cannot be reached from `body`. The consumer's
  `defs == 1` count includes the header block, which holds uses
  only — and use refinement skips `block.id == region.header`
  regardless. E2E `[1, 10]` facts confirm.
- **AUDIT-OBS-005 — def-value synthesis now feeds all
  `Definition.value` consumers.** `i++`/`i--` and compound
  `op=` defs previously carried `value: None`; they now carry
  `DefValue::Expr` trees consumed by constant propagation,
  available-expressions, interval transfer, and induction step
  checks — all arithmetic-only (`+ - * / %`), matching the
  prior-batch OBS-003 precision bound. `rhs_is_call` is correctly
  left unset on compound/`++` paths.

## Verification notes

- `cargo test --workspace` (481 frontend tests), `cargo clippy
  --workspace --all-targets -- -D warnings`, `cargo fmt --check` —
  all green on `main` at `7de82e6`.
- Descending bound math spot-verified: `i := 10; while (i > 0)
  { i-- }` → `[1, 10]`; `i := n` param-bound → no facts (env
  already covers); `range(0, 10, -1)`/`for i := 0; i > 0`-style
  empty ranges skipped via point-bound check.
