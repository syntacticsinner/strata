# Night session batch audit — batch 3 (2026-12-12)

## Audit metadata

**Audit title:** Night session batch 3 — `reference` facts (2E/E2 remainder), corpus cache/concept metrics (2H/H3), `strata reach --build` (2E/E5 build-graph projection)

**Audit type:** Change-level audit

**Audit scale:** Change-level audit

**Auditor:** Devin

**Date:** 2026-12-12

**Scope:** Uncommitted-then-committed working-tree changes on `feature/night-session-2026-12-12-b`: `Fact::Reference` variant + `reference` fact persistence in `strata entities --db`, `cli::corpus` cache hit/miss counters and opt-in `--with-concepts` classification-distribution metric, and `cli::buildmodel::reachable_build` powering `strata reach --build [--dependencies]`.

**Timebox:** Single session

## Context and objectives

**Why this audit?**
Agent-cadence trigger: every 3–5 completed roadmap items within a phase requires a scoped audit. This session completed three bounded increments.

**What are we trying to learn?**
- Does the new `reference` fact family round-trip, index, and invalidate consistently with the existing `symbol`/`import` families?
- Do the new corpus metrics measure what they claim (cache hit rate, concept verdict distribution) without breaking baseline compatibility?
- Does build-graph reachability traverse the right edges in the right direction with sane seeds and bounds?

**What triggered this audit?**
Cadence rule in `docs/development/agent-cadence.md` (3–5 roadmap items per scoped audit).

## Evidence inspected

**Files and directories:**
- [x] `core/src/fact_store.rs` — `Fact::Reference` variant, `insert_with_variant` arm, `index_columns` `name` mapping (`text`), `deserialize_fact` arm, round-trip test
- [x] `cli/src/entities.rs` — `entity_facts` reference emission, `EntitiesSummary.references`, per-range variant merge, unit test
- [x] `cli/src/concepts.rs` — `semantic_file_and_diagnostics_cached_hit` hit/miss reporting
- [x] `cli/src/corpus.rs` — `RunOptions.with_concepts`, `EntryMetrics.cache_hits`/`cache_misses`/`concepts`, `collect_concepts`, corpus test
- [x] `cli/src/buildmodel.rs` — `edge_endpoints`, `reachable_build` seed/adjacency/BFS logic, unit test
- [x] `cli/src/main.rs` — `reach --build`/`--dependencies` flag validation, pagination, JSON/text output; `entities` summary fields; corpus `--with-concepts` wiring
- [x] `core/src/passes.rs` — `entities` pass registry metadata (outputs/limitations)

**Documentation:**
- [x] `docs/audits/findings-index.md` — prior findings checked for duplicates
- [x] `docs/planning/near-term-phase-2.md` §E2/E5/H3 — scope claims verified against implementation
- [x] `core/src/semantic_model.rs` — `SemanticFile::references`/`Reference`/`ReferenceKind` contract

**Tests:**
- [x] `cargo build --workspace --all-targets` — clean
- [x] `cargo test --workspace` — all green (incl. new `inserts_and_queries_reference_facts`, `entity_facts_include_reference_facts`, `collect_metrics_counts_cache_hits_and_concepts`, `reachable_build_walks_persisted_edges_both_directions`)
- [x] `cargo clippy --workspace --all-targets -- -D warnings` — clean
- [x] `cargo fmt --all -- --check` — clean
- [x] Manual smoke: `strata entities tests/fixtures/c-sample --db` → 7 `reference` facts; `strata search` finds them; `strata reach --build` on a 3-target Makefile project returns correct depth-ordered dependents/dependencies and honors `--depth`

**Coverage limits:**
- `reachable_build` verified against Makefile-lowered edges only; Maven/Gradle/CMake edge shapes share the same `build_edge` payload contract but were not exercised end-to-end.
- Corpus `--with-concepts` exercised on the c-sample fixture, not a full manifest run; definition-file (`[concepts] paths`) composition inside corpus runs is untested.
- `reference` fact volume on large repos (one fact per call site + import) is unmeasured — corpus fact-store-size metrics will show it on the next baseline run.

## Findings

### AUDIT-STORE-001 — `entities` pass registry metadata went stale when `reference` facts landed

- **Finding:** `core::passes::PASSES` still described the `entities` pass as producing only `semantic_entity`/`symbol`/`import` and listed "declarations and imports only; references unmodeled" as a limitation — both false once `reference` facts shipped in the same batch.
- **Affected area:** `core/src/passes.rs` (`entities` `AnalysisPass`)
- **Evidence and locations inspected:** `PASSES` entry vs. `cli::entities::entity_facts` output families; `strata passes` consumers derive display from this registry.
- **Impact and likelihood:** Impact Low — metadata-only drift; no consumer gates on the stale limitation text, but `strata passes`/`--json` consumers would see wrong outputs.
- **Confidence:** High — direct contradiction between registry and emitted fact types.
- **Type:** Observed gap
- **Recommended action:** Resolved in-batch — outputs now include `reference`; limitation reworded to "references record occurrences as written; resolution to entities is unmodeled".

### AUDIT-STORE-002 — `reachable_build` materializes the full edge set with no node/edge cap

- **Finding:** `cli::buildmodel::reachable_build` loads every `build_target` and `build_edge` row via `query_exported` and builds complete adjacency maps before BFS. Depth bounds the walk but not the upfront load; `FactStore::reachable_page` bounds via SQL `LIMIT` during traversal. Variant tags on `build_edge` facts are also ignored (kind-agnostic, variant-blind traversal).
- **Affected area:** `cli/src/buildmodel.rs::reachable_build`
- **Evidence and locations inspected:** `query_exported` calls with no limit; adjacency `BTreeMap`s; comparison with `reachable_page`'s bounded recursive CTE.
- **Impact and likelihood:** Impact Low — per-repo fact stores are modest today; a monorepo-scale store could make `reach --build` memory-heavy. Variant-blindness matches the "kind-agnostic neighborhood query" contract but means conditioned edges are followed unconditionally.
- **Confidence:** Medium-High — load is unbounded by construction; real-world size unmeasured.
- **Type:** Observed gap (latent)
- **Recommended action:** Open — revisit if corpus baselines show large `build_edge` counts; candidate fixes are a `FactQuery` row cap, streaming adjacency, or a SQL-side traversal mirroring `reachable_page`.

## Summary

**Overall assessment:** The batch is coherent and verified — all three increments follow existing fact-store/CLI conventions, carry unit + smoke coverage, and pass the full CI-equivalent suite. One stale-registry defect (AUDIT-STORE-001) was caught by the audit and fixed before commit; one latent scalability note (AUDIT-STORE-002) is recorded open.

**Key themes:**
- New fact families need registry/doc sweeps — the `PASSES` metadata lagged the `reference` facts by one commit within the same batch.
- `reach --build` deliberately reuses the `reach` UX (`--depth`/`--limit`/`--cursor`/`--json`) with direction flags renamed for the build domain (`--dependencies` vs call-graph `--callees`); the two vocabularies are kept mutually exclusive at parse time.

**Top recommendations:**
1. When adding a fact family, grep `core/src/passes.rs` and `docs/` for fact-type lists in the same change (now done for this batch).
2. Track `build_edge` fact counts in corpus baselines so AUDIT-STORE-002 has data before it matters.
