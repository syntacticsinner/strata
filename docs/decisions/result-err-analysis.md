# Decision: Result-Err Variant Analysis (Capability X12 `Result` Slice)

**Status:** Accepted — implemented 2026-12-15 (`Ok`/`Err`/`Result::*`
lowering, `result-err-analysis`/`maybe-result-err-analysis`,
`err_use` facts, `CACHE_FORMAT_VERSION` 6)
**Date:** 2026-12-15

## Context and forces

The X12 first slice
([`option-state-analysis.md`](option-state-analysis.md)) established
the variant-state machinery: `DefValue::Variant`/`Expr::Variant`,
spelling-based Rust lowering, and a must/may analysis pair reporting
`none_use` facts. Its decision record explicitly deferred "`Result`/
`Ok`/`Err` and user enums" as remainder work, noting the
representation is enum-generic so they "slot in later without schema
churn".

`Result` is the second enum every Rust codebase leans on; `Err`
bindings reaching `.unwrap()`/`?`-adjacent sinks are the direct
analog of `Option::None` reaching `.unwrap()`. The machinery needed
only two extensions: more lowering spellings and an enum filter on
the shared analysis pass.

## Decision

1. **Lowering.** `rhs_value`'s `call_expression` arm generalizes from
   `option_some_call` to `variant_call`: bare-identifier callees
   `Some`/`Ok`/`Err` map to `Option::Some`/`Result::Ok`/`Result::Err`,
   and scoped callees qualify when the last segment is a known
   constructor *and* the prefix contains the matching enum segment
   (`Some` requires `Option`; `Ok`/`Err` require `Result` — so
   `std::result::Result::Err(e)` records
   `Variant{enum_: "std::result::Result", variant: "Err"}` while
   `foo::Ok(1)` stays unmodeled). Bare `Ok`/`Err` identifiers remain
   `DefValue::Var` copies — they are constructor *functions*, not
   values. The spelling-based false-positive policy is unchanged
   (documented in the option-state record).

2. **Analysis.** The `none_*` internals (`none_envs`,
   `none_apply_defs`, `none_transfer_def`, `none_report_pass`) are
   renamed to `variant_*` and parameterized by an
   `is_target: &dyn Fn(&VariantValue) -> bool` predicate plus a
   result-record constructor, so each analysis keeps its own fact
   type. `is_result_err` mirrors `is_option_none`
   (`variant == "Err"` and last `::` segment `== "Result"`). Two new
   analyses register in `ANALYSES`:
   - `result-err-analysis` — must-analysis reporting
     [`ErrUse`]s (uses of variables bound to `Result::Err` on every
     reaching path).
   - `maybe-result-err-analysis` — may-analysis reporting the join
     remainder, excluding definite-`Err` uses (disjoint partition,
     same as the nullness and option-none pairs).
   `ErrUse` mirrors `NoneUse` field-for-field; `call_context`
   attribution is unchanged, so `.unwrap()` receivers surface for
   free. Unmodeled RHS (calls, parameters, `if`-expression RHS) kills
   the state — interprocedural `Result`-return sources remain X12
   remainder work.

3. **Facts.** `Fact::ErrUse` persists as `err_use` with the same JSON
   payload shape as `none_use` (`analysis`, `function`, `variable`,
   `use`, `call_context`). It joins `FINDING_FACT_TYPES` (baseline/
   diff/SARIF/explain/clusters/dossier all pick it up through the
   shared `Fact` match arms) — `err_use` is an actionable finding
   family like `none_use`. `FACT_SCHEMA_VERSION` stays 1: fact types
   are open string discriminators and prior family additions did not
   bump it. `SEMANTIC_SCHEMA_VERSION` stays 5 — no new
   `DefValue`/`Expr` variant, only new values of the existing
   `Variant`. `CACHE_FORMAT_VERSION` bumps 5 → 6 because cached
   `FunctionGraph`s produced before this lowering change lack
   `Ok`/`Err` variant bindings.

## Consequences

- `let r = Err(e); r.unwrap()` becomes visible:
  `result-err-analysis` reports the `unwrap` receiver use;
  `r = if c { Err(e) } else { Ok(v) }; r.unwrap()` is reported by
  `maybe-result-err-analysis` once `if`-expression RHS lowering
  exists (same documented under-approximation as Option).
- Effort: **S–M** — lowering helpers + predicate-parameterized
  analysis internals + one mirrored fact family + tests.
- Explicitly out of scope (X12 remainder): user-enum variant
  seeding, `match`/`if let` narrowing, payload-sensitive states
  (`Ok` contents, `Err` payload types), `?`-operator error edges
  (X9 territory), interprocedural return summaries, TS/JS union
  extraction, and any diagnostic severity — outputs stay facts.

## Alternatives considered

- **Generalize `none_use` into a `variant_use` fact** carrying
  `enum`/`variant` columns — rejected for this slice: it would
  duplicate the `none_use` family or force a migration, and the
  per-enum mirror matches the established null/`none` precedent.
  Revisit if a third enum family lands.
- **Record every `a::B::C(...)` call as a variant** — rejected:
  struct constructors and module functions would flood the variant
  state with false bindings; the enum-segment requirement keeps the
  spelling heuristic tight.
- **Share one analysis reporting both `None` and `Err` uses** —
  rejected: the analyses are keyed by fact family and the must/may
  partition is per-variant; separate analyses keep result sets
  disjoint and CLI dispatch uniform.
