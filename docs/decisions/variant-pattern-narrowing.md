# Decision: Variant-Pattern Narrowing (Capability X12 `match`/`if let` Slice)

**Status:** Accepted — implemented 2026-12-15
(`FunctionGraph::variant_refinements`, Rust `match`/`if let`/
`while let`/`let ... else` lowering incl. `if let` else-branch
complements, `variant_envs` entry application,
`CACHE_FORMAT_VERSION` 7)
**Date:** 2026-12-15

## Context and forces

The X12 variant-state analyses
([`option-state-analysis.md`](option-state-analysis.md),
[`result-err-analysis.md`](result-err-analysis.md)) track which
variant a variable holds, but only through *definitions*: `let x =
None` seeds the state, and anything unmodeled kills it. The dominant
Rust idiom — `if let Some(v) = x`, `match x { None => .., Some(v) =>
.. }`, `while let Ok(n) = it.next()` — carries the variant knowledge
in the *pattern*, not in a definition, so uses inside arms were
invisible to the analyses.

`FunctionGraph` already carries parallel consumer-opt-in
annotations (`branches`, `error_edges`, `inductions`) that leave the
CFG itself untouched. Narrowing fits the same shape: record where a
pattern pins a variant, let the shared `variant_envs` fixpoint apply
it.

## Decision

1. **Annotation.** `FunctionGraph::variant_refinements:
   Vec<VariantRefinement>` records `{ block, variable, variant }` —
   "every path into `block` passed a pattern test pinning `variable`
   to `variant`". `#[serde(default, skip_serializing_if)]` keeps
   older payloads deserializable; no `SEMANTIC_SCHEMA_VERSION` bump
   (additive optional field, same precedent as `error_edges`/
   `inductions`). `CACHE_FORMAT_VERSION` bumps 6 → 7 because cached
   graphs lack the annotations.

2. **Consumption.** `variant_envs` groups refinements by block and
   applies them to each block's join result *before* statement
   transfer, via `variant_apply_refinement`: a refinement naming the
   analysis's target variant inserts the variable; any other variant
   removes it (the variable is provably *not* the target on every
   path into the block). Because the refinement lands in `ins[]`,
   both the must- and may-lattices and the report pass see it with
   no further changes — and a later `Definition` in the block still
   overrides it normally.

   **Soundness invariant:** a refinement is only valid on blocks
   dedicated to a single pattern-matched arm/body entry — every
   predecessor path must carry the match. The Rust lowering
   guarantees this by construction (each `match_arm`/`if let`
   then-branch/`while let` body gets a fresh entry block whose only
   predecessor is the dispatch edge). Consumers must not apply
   refinements to merge blocks.

3. **Rust lowering.** `pattern_variant` recognizes exactly one
   tracked constructor per pattern — bare `None`, tuple
   `Some(_)`/`Ok(_)`/`Err(_)`, or qualified `Option::`/`Result::`
   spellings (same spelling rules and false-positive policy as
   `rhs_value`). Or-patterns, references, struct patterns,
   wildcards, and bindings record nothing. The scrutinee must be a
   plain identifier (`match x`, `if let P = x`) — field/index/call
   scrutinees are unnameable and skipped.

   - `match`: per-arm refinement on the arm entry block; arm guards
     do not weaken it (the pattern already matched — a failed guard
     still leaves the scrutinee in the matched variant).
   - `if let` / `let_chain`: every `let_condition` contributes a
     refinement on the then-branch (all conjuncts must match).
   - `while let`: refinement on the body entry block (re-checked
     each iteration).
   - `let PAT = var else { .. }`: the matched variant pins on the
     post-let continuation entry — the else diverges, so every path
     into it passed the pattern test (same-day follow-on slice).
   - `if let PAT = var { .. } else { .. }` (negative narrowing,
     same-day follow-on slice): a *lone* `let_condition` whose
     pattern is payload-total (`variant_pattern_total` — only `_`,
     lowercase bindings, `mut`/`ref`/`&` wrappers, tuples, `..`;
     `Some(5)`/`Some(Ok(_))` are refutable and record nothing) pins
     the two-variant complement (`variant_complement`:
     `Some`↔`None`, `Ok`↔`Err`) on the dedicated else entry.
     `let_chain` conditions record nothing on the else — any member
     may have failed. `match` catch-all arms got the same treatment
     in the 2026-12-15 follow-on below; other negative positions
     stay unmodeled.

  Follow-on (2026-12-15): `match` catch-all / binding arms
  (`_`, `x`, `mut`/`ref`/`&` wrappers — `catch_all_pattern`)
  record the complement refinement when the *preceding* arms
  exclude exactly one variant: an unguarded payload-total pin
  (`variant_pattern_total`) excludes its variant; guarded pins,
  refutable payloads (`Some(5)`), or-patterns, and unresolved
  paths/consts (`pattern_may_match_variant`) disqualify; an
  earlier catch-all makes the arm unreachable and records
  nothing. Arms after the catch-all don't participate (match
  arms are ordered).

## Consequences

- `match x { None => x.unwrap(), .. }`, `if let Err(e) = r { ..
  r.unwrap() .. }`-style uses inside arms, `let Some(v) = x else {
  return }` continuations, and `if let Some(_) = x {} else { ..
  x.unwrap() .. }` complement uses now produce `none_use`/`err_use`
  facts through the existing analyses — no new analysis or fact
  family.
- Refinement precision is per-block-entry only: uses *after* the arm
  merges lose the knowledge (correct — the join can't prove it).
- Effort: **M** — one annotation struct + env application + three
  lowering sites + pattern/scrutinee recognizers + tests.
- `match x { Some(v) => .., _ => x.unwrap() }`-style catch-all
  complement uses now produce `none_use`/`err_use` facts too.
- Explicitly out of scope (X12 remainder): fallthrough arms that
  are not catch-alls beyond same-variant or-patterns (landed
  2026-12-17: `pattern_variant` pins an `or_pattern` when every
  alternative pins the same variant, and `variant_pattern_total`
  treats an all-total or-pattern as payload-total for catch-all
  exclusion; mixed or-patterns like `Some(_) | None` still pin
  nothing), payload bindings (`Some(v)`'s `v` contents),
  non-identifier scrutinees (place expressions), other languages'
  pattern systems, and interprocedural sources.

## Alternatives considered

- **Synthetic `Definition` at arm entry** — rejected: a phantom def
  of the scrutinee would leak into reaching-definitions,
  dead-store/unused-variable, and uninitialized-use results as a
  definition site that does not exist in source.
- **Edge-typed refinements** (`from -> to` pairs like
  `error_edges`) — rejected: the env transfer is block-granular;
  block-entry records express the same information without
  predecessor-edge bookkeeping, at the cost of the documented
  dedicated-block invariant.
- **Generalize to arbitrary user enums in patterns** — deferred:
  the tracked set (`Option`/`Result` constructors) matches the
  spelling-based lowering policy; user-enum patterns need the
  import/symbol evidence AUDIT-FE-001 introduced and have no
  consuming analysis yet.
