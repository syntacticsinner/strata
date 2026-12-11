# Decision: Fact-Store Entity IDs Are Analysis-Root-Relative

**Status:** Proposed — implemented 2026-12-11 as the verification-audit F1
fix; awaiting acceptance
**Date:** 2026-12-11

## Context and forces

Facts, call edges, concept classifications, and CLI output all refer to
repository entities. [`entity-identity.md`](entity-identity.md) fixed the
*shape* of identity (snapshot-local `EntityKey`s) but not the *path basis*:
entity ids embed a `file:path` component, and different producers disagreed
on whether `path` was absolute or repository-relative.

The 2026-12-11 state-of-strata audit (report Part 7, finding F1) confirmed
breakage: project call-graph loaders canonicalize file paths, so
`strata calls --db` and `strata analyze --with-callgraph` stored
`call_edge`/`call_candidate` facts with absolute-path entity ids, while
`strata entities`/`concepts`/`diff` emit ids relative to the analysis root.
The mismatch silently emptied `strata callers`/`callees`/`reach` results
and broke `facts --function` joins — a violation of the fact-store
contract that LSP, agent, and corpus consumers all depend on.

Forces:

- Fix had to land before the canonical `BuildProject` layer
  ([`canonical-build-model.md`](canonical-build-model.md), still Proposed)
  because both touch path handling; the audit recommended not waiting.
- Fact stores should stay portable across machines/checkouts, so absolute
  paths are undesirable in stored facts generally.
- Endpoints outside the analysis root (e.g., stdlib or sibling checkouts)
  cannot be relativized and must keep a stable form.

## Decision

Entity ids stored in facts are **relative to the analysis root** whenever
the id's path lies under it, and keep their absolute form otherwise.
Relativization happens at fact-store write time via
`core::entity::relativize_entity_id(id, base)`, with the base chosen by the
command:

- `strata calls --db` — canonicalized current working directory
- `strata analyze --with-callgraph` — canonicalized repository root
- `strata entities`/`concepts`/`diff` — already emit root-relative ids

`relativize_entity_id` only rewrites the `file:`/`module:`/`function:`/
`class:` path component; display names, disambiguators, and non-path ids
pass through unchanged. Consumers joining fact families must assume the
stored form, not the loader's canonicalized form.

## Alternatives considered

- **Relativize inside each project loader** — rejected: loaders
  canonicalize for resolution correctness; five loader call sites would
  each need the base threaded through, and future loaders could forget.
  Store-time relativization is one choke point.
- **Store absolute ids everywhere** — rejected: breaks portability and
  still requires a relativization step for `entities`-family joins.
- **Wait for canonical `BuildProject` to own path handling** — rejected
  for sequencing: the join breakage was live and silent; the fix is small
  and does not preclude BuildProject adopting the same contract later.

## Consequences and trade-offs

- Positive: `call_edge`/`call_candidate` endpoints now join with
  `entities`/`concepts`/`diff`/`symbol` fact ids; `callers`/`callees`/
  `reach`/`facts --function` return real results; fact stores are
  path-portable within a checkout.
- Negative: fact rows are only meaningful relative to the root they were
  produced against — consistent with `entity-identity.md`'s
  revision-scoped validity, but consumers must not compare ids across
  different roots.
- Trade-off: ids for files outside the root stay absolute, so joins for
  out-of-root entities remain asymmetric (documented limitation).

## Evidence or research links

- `docs/reports/state-of-strata-2026-12-11.md` Part 7 finding F1 and
  recommended-next-work item 1.
- Implementation: `core::entity::relativize_entity_id`,
  `cli::calls::store_call_edges` (`rel_base` parameter),
  `cli::analyze` (repo-root base), call sites in `cli::main`.

## Assumptions and conditions

- Assumes the analysis root is the join domain for all fact families —
  revisit if a consumer needs cross-root entity references (e.g.,
  monorepo sibling packages analyzed separately).
- Revisit when `canonical-build-model.md` is accepted: BuildProject
  should adopt or supersede this contract deliberately rather than drift.
- Durable cross-revision identity remains governed by
  `entity-identity.md` (deferred UIDs).
