# Decision: Maybe-Null Analysis (Capability X11 First Slice)

**Status:** Accepted
**Date:** 2026-12-14

## Context and forces

Capability catalog X11 (`docs/planning/capability-extensions.md`)
calls for flow-sensitive nullness (maybe-null) reasoning. The
`null-analysis` first slice (roadmap 2D/D6 item 4) is a *must*-analysis:
it reports uses whose variable is bound to a null-ish literal on every
path reaching them, and its joins intersect — so `if (c) { x = null }
else { x = 5 }; use x` produces no finding even though `x` can
evaluate to null. Those join-discarded cases are exactly the
maybe-null signal X11 asks for.

Constraints:

- The two analyses must not double-report: a definitely-null use is
  also maybe-null, so the maybe-null result set excludes anything
  `null-analysis` already covers.
- Null-ish *sources* beyond explicit literals (call results that may
  return `Option`/`null`, parameters) require interprocedural return
  summaries — X12 territory — and treating every unmodeled definition
  as a maybe-null source would flood findings (every `x = f()` read
  would flag). The first slice therefore keeps literal/`Var`-copy
  sources only and kills maybe-nullness on unmodeled right-hand sides,
  mirroring `null-analysis`'s documented subset.
- JavaScript/TypeScript record `undefined` and `null` distinctly
  (`ConstValue::Undefined` vs `ConstValue::Null`) while every analysis
  treats them identically — the roadmap's "null-vs-undefined
  distinctions remain out of scope" remainder.
- Cached CFG artifacts are salted by `CACHE_FORMAT_VERSION` + crate
  version; the lowering change requires a format bump.

## Decision

`core::dataflow` gains `maybe_null_analysis`, registered as the
eighteenth analysis `maybe-null-analysis` (`dataflow.maybe-null-analysis`
pass, `Precision::IntraproceduralFlow`/`PassScope::Function` like the
other CFG analyses):

- Forward **may-analysis** over `BTreeSet<String>`: `in[b]` is the
  *union* of predecessor `out` sets (entry and unreachable blocks
  start empty — the may-bottom). Sets only grow, so the fixpoint
  terminates.
- Transfer mirrors `null_transfer_def`: `Const`/`Expr` null-ish
  literals insert, `Var` copies inherit the source's membership, and
  every other definition shape removes the variable (kill on
  non-nullish *and* on unmodeled right-hand sides — documented
  under-approximation: call/parameter null sources are out of scope).
- The result pass walks the maybe-env and the must-env (recomputed via
  the shared `null_must_envs`) in parallel and reports a [`NullUse`]
  only when the variable is in the may-set but not the must-set —
  disjoint from `null-analysis` by construction.
- `ConstValue::Undefined` joins `ConstValue::Null`; `is_nullish()` is
  the shared predicate used by nullness transfer, falsy checks
  (`guard_is_false`, `!` folding), and interval analysis (`Top`).
  JS/TS lowering records `undefined` → `Undefined`, `null` → `Null`.
- Results persist as `null_use` facts with
  `analysis = "maybe-null-analysis"` via the existing
  `Fact::NullUse` variant — same shape, same `reaching_definition`
  premise links, `analysis` payload field disambiguates the two
  producers (all dataflow facts already carry `Likely` certainty).
- `CACHE_FORMAT_VERSION` bumps 2 → 3 for the `undefined` lowering
  change.

## Alternatives considered

### Alternative 1: New `maybe_null_use` fact variant

**Pros:** cleaner type-level separation for `strata facts` queries.
**Cons:** a near-identical fact variant duplicates schema, insert,
parse, and query code for a first slice; the `analysis` field already
disambiguates producers within `null_use`, matching how fact families
host multiple analyses today.

### Alternative 2: Seed maybe-null from all unmodeled definitions

**Pros:** catches `x = f()` where `f` returns null.
**Cons:** every call result becomes a maybe-null source — findings
degenerate to "any use of any call-derived variable", useless without
interprocedural return summaries. Deferred to X12.

### Alternative 3: Merge maybe-null into `null-analysis` output

**Pros:** one pass, one fact family.
**Cons:** breaks the must/may certainty distinction the fact's
`analysis` field and docs rely on; separate analyses keep profiles,
`--analysis` selection, and per-analysis fact counts clean.

## Consequences

- `strata dataflow --analysis maybe-null-analysis` and
  `strata analyze --with-dataflow` (non-`editor` profiles) emit
  maybe-null uses alongside definite-null uses; the `null_use` fact
  type now covers both, distinguished by the `analysis` field.
- JS/TS `undefined` is now distinct from `null` in `DefValue`
  summaries and fact payloads (`"undefined"` displays verbatim);
  every analysis treats them identically.
- Stale caches are invalidated by the format bump; warm reruns
  re-lower once.
- Remaining gaps (documented in code): call/parameter/Option-return
  sources (X12), `undefined`-vs-`null` *semantic* distinctions
  (`==`/`===`, typeof checks), and per-language null-ish literals
  beyond the recorded set.

## Evidence basis

- Implementation: `core/src/dataflow.rs` (`maybe_null_analysis`,
  `maybe_null_envs`, `null_must_envs` extraction, `ConstValue::
  Undefined`/`is_nullish`), `cli/src/dataflow.rs` (shared
  null/maybe-null arm), `frontends/src/js/cfg.rs` (literal split),
  `core/src/cache.rs` (format v3).
- Tests: five `maybe_null_*` unit tests in `core::dataflow` covering
  the join-discarded case, definite-exclusion, kill-on-rebind,
  `Undefined` nullishness, and `Var`-copy propagation; JS lowering
  test updated for the distinct literals.
- Catalog: `docs/planning/capability-extensions.md` X11.
