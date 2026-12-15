# Decision: Option-Variant State Analysis (Capability X12 First Slice)

**Status:** Accepted — implemented 2026-12-15 (`DefValue::Variant`/
`Expr::Variant`, Rust lowering, both analyses, `none_use` facts,
`SEMANTIC_SCHEMA_VERSION` 5 / `CACHE_FORMAT_VERSION` 5)
**Date:** 2026-12-15

## Context and forces

Capability catalog X12 (`docs/planning/capability-extensions.md`)
calls for enum/variant-state tracking — `Option`/`Result`/unions —
with "`Option`-only slice on Rust" as the cheapest probe. Variant
*symbols* already exist (`SymbolKind::Variant`, schema v4), but no
data-flow layer reasons about which variant a variable holds.

The `null-analysis` / `maybe-null-analysis` pair
([`maybe-null-analysis.md`](maybe-null-analysis.md)) is the direct
precedent: a must-analysis reporting definitely-null uses and a
may-analysis reporting the join-discarded remainder, both over
`BTreeSet<String>` environments on the CFG.

Current lowering gap (verified in
`frontends/src/rust/cfg.rs::rhs_value`): `None`, `Option::None`,
`Some(x)`, and `Option::Some(x)` produce **no**
[`DefValue`] — `let x = None` records `value: None` (unmodeled), so
every existing analysis treats the binding as "unknown". Three
representation options were considered:

- **Extend `ConstValue`** with a variant payload. Rejected:
  `ConstValue` is matched exhaustively across constant propagation,
  interval analysis, branch pruning (`guard_is_false`), and falsy
  folding; a variant is not a constant in any of those lattices, so
  every site would need a new "not-a-constant" arm for a value that
  is definitionally non-constant.
- **New `DefValue::Variant` + `Expr::Variant` leaf.** Chosen: the
  variant flows through the existing `DefValue`/`Expr` summary
  machinery (`rhs_value` → `def_to_expr` → call args/return values),
  and every existing consumer treats it as unmodeled via existing
  `_ =>`/`Overdefined` fallthroughs — verified the match sites in
  `core::dataflow` and `core::summaries` use wildcards or explicit
  non-exhaustive handling.
- **Frontend-local side channel** (parallel map outside
  `FunctionGraph`). Rejected: duplicates the def/use plumbing the
  CFG already provides and would not survive serialization.

## Decision

1. **Representation.** Add `VariantValue { enum_: String, variant:
   String }` recording the *spelled* path (`Option`,
   `std::option::Option`, or a bare `None`/`Some` — normalization to
   a canonical enum path happens in the analysis, not the lowering).
   `DefValue::Variant(VariantValue)` for definitions; `Expr::Variant`
   leaf so variant constructors can appear inside summarized
   expressions. Constant propagation evaluates `Expr::Variant` as
   non-constant (`Overdefined`); interval analysis treats it as
   `Top`; `guard_is_false` returns false — i.e., every existing
   analysis sees "unknown", exactly like today's unmodeled RHS.

2. **Rust lowering.** `rhs_value` gains two cases:
   - `path_expression` (and bare `identifier`) spelling `None`,
     `Option::None`, `std::option::Option::None`, `core::option::Option::None`
     → `DefValue::Variant { enum_: "Option", variant: "None" }`.
   - `call_expression` whose callee path spells `Some`,
     `Option::Some`, `std::option::Option::Some`,
     `core::option::Option::Some` → `DefValue::Variant { enum_:
     "Option", variant: "Some" }` (payload not modeled).
   Other enum variant constructors stay unmodeled in this slice —
   the representation is enum-generic so `Result`/`Ok`/`Err` and
   user enums slot in later without schema churn.

   **Known limitation (accepted):** the match is spelling-based, so
   a user-defined `const None` or a shadowed `Some` function
   produces variant facts. This is the same false-positive class as
   the pre-fix AUDIT-FE-001 enum extraction; severity is low because
   the outputs are `none_use` *facts* (queryable evidence), not
   diagnostics. A follow-up may reuse the import-evidence approach
   from the AUDIT-FE-001 fix if the noise proves real.

3. **Analyses.** Two new intraprocedural-flow analyses mirroring the
   nullness pair, registered in `ANALYSES`:
   - `option-none-analysis` — forward **must**-analysis: reports
     [`NoneUse`]s whose variable is bound to `Variant{Option, None}`
     on *every* path reaching the use. `Var` copies inherit;
     `Variant{Option, Some}` and every other definition shape kill.
   - `maybe-option-none-analysis` — forward **may**-analysis
     reporting the join remainder (maybe-`None` on some but not all
     paths), excluding uses already reported by the must-analysis —
     disjoint by construction, same as `null`/`maybe-null`.
   `NoneUse` mirrors `NullUse` (`function`, `variable`, `use_pos`,
   `call_context`) so `.unwrap()`/`.expect()` sinks surface through
   `call_context` attribution for free; all recorded uses are
   reported rather than restricting to unwrap-family sinks (sink
   refinement is a consumer concern, matching the null analyses).
   Unreachable blocks are not reported; unmodeled RHS kills
   maybe-`None` (no call/parameter sources — interprocedural returns
   remain X12 remainder work).

4. **Schema.** `DefValue`/`Expr` are serialized into `FunctionGraph`
   artifacts; new variants are not readable by schema-v4 consumers.
   Bump `SEMANTIC_SCHEMA_VERSION` 4 → 5 and `CACHE_FORMAT_VERSION`
   alongside the lowering change.

## Consequences

- `let x = None; x.unwrap()` becomes visible to data-flow queries:
  `option-none-analysis` reports the `unwrap` receiver use;
  `x = if c { None } else { Some(1) }; x.unwrap()` is reported by
  `maybe-option-none-analysis` once `if`-expression RHS lowering
  exists (today it kills — documented under-approximation).
- Effort: **M** — one enum + lowering cases + two analyses that clone
  the proven null/maybe-null skeleton + schema bump + tests
  (synthetic-graph unit tests in `dataflow.rs`, Rust lowering tests
  in `frontends/src/rust/cfg.rs`).
- Explicitly out of scope (X12 remainder): `Result`/`Ok`/`Err`
  seeding, payload-sensitive states (`Some` contents), TS/JS union
  extraction, `match`/`if let` narrowing, interprocedural return
  summaries feeding variant state, and any diagnostic severity —
  outputs stay facts.

## Alternatives considered

- **`ConstValue::Variant`** — rejected above; pollutes every
  constant lattice.
- **Single combined analysis** reporting both subsets — rejected;
  the must/may partition is the established nullness precedent and
  keeps result sets disjoint without post-filtering.
- **Restrict sinks to `unwrap`/`expect`/`?`** — deferred; reporting
  all uses matches `null-analysis` and leaves sink policy to
  consumers.
- **Import-evidence-gated lowering** (only record `None` when a
  `use ...Option` import is seen) — deferred; spelling match is
  simpler and the FP cost is bounded to fact noise.
