# Decision: Storage normalization posture — JSON facts plus measured normalized columns

**Status:** Proposed
**Date:** 2026-12-09

## Context and forces

Backlog question: "Should entity/reference/search data be normalized
tables, JSON facts, or both?" Current state (verified 2026-12-09): the
fact store is SQLite with JSON `data` payloads plus normalized columns
added *per query pattern* — `caller`/`callee` (`call_edge`), `function`
(all eight analysis fact types), `name` (`symbol`), `concept`
(`concept_classification`/`concept_override`) — each with indexes and
`FactQuery` filters. `search_fts` provides FTS5 full-text. Migration runs
through a `PRAGMA user_version` registry; export/import is lossless.

The contract (§3) already states the rule: "Normalized columns should be
added only when query patterns justify them. JSON payloads can remain the
canonical payload until profiling proves otherwise." What is missing is an
explicit posture for the *entity/reference* data specifically, since
`semantic_entity`/`symbol`/`import`/`reference`/`call_candidate` facts are
about to grow (references-and-external-symbols, entities command).

## Decision (proposed)

1. **JSON payloads remain canonical for all fact families.** No fact
   family's payload moves to a separate normalized table; the JSON `data`
   column plus provenance/envelope columns is the storage contract.

2. **Normalized columns are added per demonstrated query pattern**, with
the existing discipline:
   - a new column requires a named consumer (CLI flag, `FactQuery`
     filter, plugin payload, or measured query-plan problem)
   - columns are backfilled by the migration registry, indexed, and
     populated on insert/import
   - candidates queued by the reference/semantic-entity work:
     `entity` (EntityKey id) on `reference`/`semantic_entity`-adjacent
     facts, `resolution` on `reference` facts, `rule_id` on `diagnostic`
     facts — each only when its query lands

3. **FTS5 stays the text-search substrate**; trigram tokenizer is deferred
   until substring-search need is measured (substrate research
   recommendation). Symbol/path lookup continues via normalized columns +
   ordinary indexes.

4. **Graph traversal stays on recursive CTEs + indexes** (`callers_of`/
   `callees_of`/`reachable`); materialized projections are a separate
   decision gated on corpus measurements (contract §3, M5/P6, backlog
   "materialized graph projection" row).

5. **Revisit triggers** (any one justifies reopening):
   - corpus benchmarks show SQLite query plans or FTS5 latency failing
     editor budgets on pilot projects
   - fact volume makes JSON payload scans (e.g. `FactQuery` without a
     normalized column) measurably slow
   - a consumer needs joins across fact families that recursive CTEs
     express poorly
   - export/import or migration complexity grows beyond the registry's
     ability to stay deterministic

## Alternatives considered

### Alternative 1: Normalize entity/reference data into dedicated tables now

**Pros:** fastest queries, clean joins for future graph work.
**Cons:** duplicates the canonical JSON payloads (two sources of truth),
requires migrating every existing fact family, and front-runs measured
need — the exact premature-optimization the contract warns against.
Rejected for now; revisit triggers above keep the door open.

### Alternative 2: Move to a graph database or search service

**Pros:** native graph traversal, richer text search.
**Cons:** operational complexity, new failure modes, and no measured
bottleneck — substrate research and contract §3 both say SQLite +
CTEs suffice until proven otherwise.

### Alternative 3: Status quo with no explicit policy

**Pros:** zero work.
**Cons:** the next producer (`reference` facts) will face the same
undocumented choice; an explicit posture is cheaper than re-deriving it.

## Consequences and trade-offs

### Positive consequences

- New fact families (`reference`, `build_*`, `interprocedural_summary`,
  `entity_match` later) inherit a clear rule instead of ad-hoc columns.
- The revisit triggers make the "when does SQLite stop being enough?"
  question answerable with measurements rather than intuition — feeds the
  corpus program directly.
- Export/import simplicity is preserved (one canonical payload form).

### Negative consequences

- Some near-term queries (reference lookup by entity/resolution) will be
  slower until normalized columns land with their consumers — acceptable
  at pilot scale.
- The policy depends on corpus benchmarks that don't exist yet; until the
  corpus runner lands, triggers are qualitative.

### Trade-offs

- Deliberately accepts slower ad-hoc queries over schema duplication;
  the JSON payload stays the single source of truth.

## Evidence or research links

- `docs/research/frontend-and-search-substrate-options.md` — SQLite/FTS5/
  recursive-CTE sufficiency analysis.
- `docs/research/code-intelligence-interchange-schemas.md` — external
  formats stay adapters; canonical model unchanged.
- `docs/planning/integration-contracts.md` §3, §15;
  `mid-term-phase-3-4.md` M5/P6; `research-backlog.md` storage rows.
- `core/src/fact_store.rs` — normalized columns, `search_fts`, migration
  registry.

## Assumptions and conditions

### Assumptions

- JSON payload parse cost stays acceptable for expected fact volumes
  (pilot-to-medium projects).
- The migration registry can keep adding columns cheaply.

### Conditions for revisiting

- Any revisit trigger above fires (corpus measurement preferred over
  intuition).
- A new storage engine is proposed → this record is superseded by a
  storage decision record.

## Related decisions

- [`provenance-evidence-envelope.md`](provenance-evidence-envelope.md)
- [`references-and-external-symbols.md`](references-and-external-symbols.md)
- [`structured-query-results.md`](structured-query-results.md)
- [`product-direction.md`](product-direction.md)

## Evidence basis

Based on `core/src/fact_store.rs` schema/migration/search inspection and
the substrate research note as of 2026-12-09. No schema changes proposed
by this record itself.

## Last updated

2026-12-09
