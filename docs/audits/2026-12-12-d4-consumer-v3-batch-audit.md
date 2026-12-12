# Change-Level Audit — D4 consumer + predicate v2/v3 + deferred-identity fix

**Audit type:** Change-level (session batch)
**Audit scale:** Change-level
**Auditor:** Devin (autonomous work session)
**Date:** 2026-12-12
**Scope:** PR #265 (`bff2519` interprocedural constant propagation consumer, `09644fc` `variant_contains` predicate v2 — squash-merged as `936b0c7`) plus branch `feature/d2-f2-vocabulary` commits `6f9b540` (AUDIT-DF-005 deferred marker), `e2cc8dc` (predicate vocabulary v3), `9537a98` (D2 positional-identity docs).
**Cadence trigger:** every 3–5 completed roadmap increments — 5 increments since the orchestration-slices audit.

## Context and objectives

Verify the interprocedural constant-propagation consumer (2D/D4), the
predicate-vocabulary additions (2F/F2 v2/v3), and the AUDIT-DF-005
hardening for correctness, convention fit, and doc accuracy.

## Evidence inspected

- `core/src/dataflow.rs` — `constant_propagation_interprocedural`,
  `const_envs_seeded`/`const_transfer_seeded`, `summary_scope`,
  `FunctionGraph::deferred`, `assign_function_id`
- `cli/src/dataflow.rs`, `cli/src/analyze.rs` — profile-gated consumer arm
- `core/src/concepts.rs`, `core/src/concept_file.rs` — `VariantContains`,
  `All`/`Not`/`StageNameContains`, `PREDICATE_VOCABULARY_VERSION` = 3
- `cli/src/concepts.rs` — `EntityProfile::variant` population
- `frontends/src/{rust,python,go,js,ts,c,cpp,java}/cfg.rs`,
  `frontends/src/js.rs` — `deferred` marking, `binding_name` split
- `core/src/cache.rs` — cache-key versioning (crate version covered)
- Live reproduction: `strata analyze --profile deep` on a scratch crate
  exercising `let y = -f()`

## Findings

### AUDIT-DF-006 — OPEN — interprocedural const-prop seeds wrapped call RHS with the callee's raw return constant

- **Finding:** `constant_propagation_interprocedural` seeds a
  `value: None` definition whenever a statement has exactly one
  `CallRecord` and exactly one such def whose variable the statement
  does not read. It never checks that the call *is* the definition's
  right-hand side. Wrapped calls — `let y = -f()`, `x = f() as u64`,
  `x = f()?`, `x = f().await`, `x = &f()`, `x = f()[0]` — lower to a
  single call record plus an unsummarized def, so the def inherits the
  callee's `Const` return cell verbatim. The result is a *wrong*
  constant, not a missed one.
- **Affected area:** `core/src/dataflow.rs`
  (`constant_propagation_interprocedural`, `const_transfer_seeded`),
  all eight CFG lowerings (the consumer is language-agnostic).
- **Evidence and locations inspected:** seed-matching loop at
  `core/src/dataflow.rs:3390-3412`; `rhs_value`/`unary_def_value` show
  `-f()`/`as`/`?`/`await` RHS produce `value: None`; live repro:
  `strata analyze --with-dataflow --profile deep` on
  `fn f() -> i64 { 5 } fn g() { let y = -f(); ... }` stored
  `constant_propagation` fact `y = Const(5)` — the true value is `-5`.
- **Impact and likelihood:** Impact Medium — silently incorrect constant
  facts under `deep`/`corpus` profiles, violating the evidence-first
  posture; intraprocedural and other profiles unaffected. Likelihood
  Medium — `as` casts, `?`, and unary wrappers around calls are common
  idioms.
- **Confidence:** High — reproduced end-to-end; the doc comment's claim
  that "calls inside larger expressions are deliberately not attributed"
  is inaccurate (the link is positional and cannot see RHS shape).
- **Type:** Observed defect
- **Recommended action:** Give definitions a structural "RHS is exactly
  one call" signal — e.g. a `Definition::rhs_is_call`-style flag (or a
  `DefValue::Call` marker) set by each lowering where the assignment RHS
  node is a bare call modulo parentheses — and gate seeding on it.
  Update the `constant_propagation_interprocedural` doc comment to match
  whichever semantics land.

### Verified — no finding

- **`deferred` marker coverage:** all eight lowerings set
  `FunctionGraph::deferred` at graph construction — Rust
  `build_closure`/`build_async_block`, Python `build_lambda`, Go
  `func_literal` kind check, Java `lambda_expression` kind check,
  C/C++ `build_lambda_graph` + nameless-declarator `<anonymous>` paths,
  JS/TS via the new `js::binding_name` split (`<anonymous@…>`/`<default>`
  → `None`). `assign_function_id` and `summary_scope` eligibility check
  the flag; `function_name` behavior is preserved for existing callers.
- **Serde/payload compatibility:** `deferred` is
  `#[serde(default, skip_serializing_if)]`; `ContentCache` keys include
  the producer crate version, so pre-flag cached graphs cannot resurface.
- **Vocabulary v3:** `All`/`Not`/`StageNameContains` map 1:1 onto
  `PredicateSpec` ops; `Not` uses `Box` (sized enum); vacuous `All` =
  true / empty `Any` = false are the correct lattice identities;
  `PREDICATE_VOCABULARY_VERSION` = 3 documented in `concepts.md`.
- **`variant_contains`:** `EntityProfile::variant` attaches by canonical
  entity id; agnostic entities (`None`) never match — consistent with
  the documented constraint semantics.
- **Docs accuracy:** decision-record and near-term annotations match the
  implemented gating (`deep`/`corpus` profiles only; direct
  `strata dataflow` stays intraprocedural).

## Outcome

**Result:** Pass with follow-ups

**Summary:** Five increments verified. One real defect found and
reproduced (AUDIT-DF-006 — wrapped-call RHS inherits raw return
constants under the interprocedural consumer, open/medium with a
concrete fix direction). AUDIT-DF-005 confirmed resolved by the
structural `deferred` marker; vocabulary v3 and the D2 docs slice are
accurate.
