# Decision: Canonical `derived_from` Links — `fact:` refs, producers, resolution (Capability X27 remainder)

**Status:** Accepted
**Date:** 2026-12-12

## Context and forces

`docs/decisions/finding-explanation-surfaces.md` shipped `strata
explain` with `derived_from` rendered but explicitly deferred two
things: no producer populated the field, and no canonical link format
existed to resolve links against stored facts. The capability catalog
X27 remainder ("populate `derived_from` provenance links") needs both.

Constraints:

- Fact rows have no stable public id — identity must be derived from
  fact content.
- `Provenance.derived_from` is `Vec<String>` stored as a JSON array;
  links must survive serialization and stay human-readable in
  `strata explain` output.
- Producers must not require the premise family's facts to be stored
  in the same run — analyses compose (`uninitialized_uses` consumes
  `reaching_definitions` results), and links should resolve whenever
  matching rows exist.
- Link fan-out is unbounded in principle (a chain fact can reference
  hundreds of uses); the store must stay bounded.

## Decision

A canonical stored-fact reference scheme owned by `core::explain`:

- **Link format:** `fact:{fact_type}:{key}` (`FACT_REF_PREFIX`), where
  `key` is an opaque `|`-joined identity built by
  [`fact_ref`](../../core/src/explain.rs) per fact family —
  position-keyed analysis facts use
  `{function}|{variable}|{row}|{col}` via
  [`positional_ref`](../../core/src/explain.rs), CFG-structure facts
  use `{function}|block:{n}` or `{function}|{from}->{to}|{guard}`.
  Links not starting with `fact:` are tolerated but do not resolve.
- **Producers:**
  - `strata oracles --store` records premise refs on each stored
    `diagnostic` fact — `OracleFinding` carries `derived_from` built
    from `fact_ref` over the facts each check inspected.
  - `strata dataflow` use-def-chain facts link to the premise
    `reaching_definition` use-position facts; `uninitialized_use`
    findings link to their premise `reaching_definition` fact.
  - `strata dataflow` block-keyed facts link to their block-level
    premises via `block_ref` (`fact:{type}:{function}|block:{n}`):
    `unreachable_block` links to the `available_variables` and
    `available_definitions` facts at the same block, `dead_branch`
    links to the `available_definitions` fact at its `from` block
    (X27 remainder, 2026-12-13). Links resolve only when the premise
    analysis was also stored — the usual unresolved-link caveat.
- **Bound:** producers cap links at `MAX_DERIVED_FROM` (32) and record
  the truncation as a `Provenance.assumptions` entry.
- **Resolution:** `resolve_links` recomputes `fact_ref` over stored
  facts of the parsed type and reports a match *count* per link —
  `strata explain` renders `link -> N stored fact(s)` or
  `-> unresolved`. Content-derived refs can collide across variants
  and repeated positions, so resolution reports multiplicity rather
  than claiming row identity.

## Alternatives considered

- **Stable fact row ids:** rejected — fact identity is content-derived
  by design (see `finding-baselines.md`); adding row ids would couple
  links to store internals and break across re-ingestion.
- **Entity-id-only links:** rejected — most analysis facts have no
  entity id; position-keyed refs cover the families that produce
  derivations.
- **Full derivation-tree serialization:** deferred — `derived_from`
  records direct premises only; transitive expansion is a consumer
  concern (`strata explain` resolves one level).

## Consequences

- `strata explain` now shows whether recorded premises exist in the
  store; unresolved links are expected when premise families were not
  stored (e.g. `use-def-chains` without `reaching-definitions`).
- `explain-debt`'s `derived_from` coverage becomes meaningful for the
  oracle and dataflow families; other producers remain at zero until
  they adopt the scheme.
- New `fact:` link emitters must use `fact_ref`/`positional_ref`/
  `block_ref` so `resolve_links` can match them.
