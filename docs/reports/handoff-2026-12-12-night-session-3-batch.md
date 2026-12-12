# Handoff — Night Session Batch 3 (Reference Facts, Corpus Metrics, Reach --Build)

## Task Summary

**What was the task?**
Autonomous `work` session at `night` effort: select and land a coherent batch of actionable Phase 2 roadmap increments, with cadence artifacts (scoped audit, doc updates) and a handoff.

**What did you accomplish?**
Three increments landed on PR #258 (merged as `7a6fb46`):

1. **2E/E2 remainder — `reference` facts.** `Fact::Reference` (`kind`/`text`/`file_path`/`position`) added to the fact store (insert arm, `name`-column indexing via `text`, deserialization, round-trip test). `cli::entities::entity_facts` emits one `reference` fact per `SemanticFile::references()` occurrence (call targets + import targets as written) with per-range variant merging and the same per-file replace-on-rerun scope as `symbol`/`import`. `EntitiesSummary.references` surfaces in text/JSON output. `core::passes` `entities` metadata updated (audit catch). This completes the E2 candidate fact families.
2. **2H/H3 — corpus metrics gaps.** `EntryMetrics` gained `cache_hits`/`cache_misses` (semantic-artifact cache counters via new `concepts::semantic_file_and_diagnostics_cached_hit`) and opt-in `concepts` metrics (`RunOptions.with_concepts`, `--with-concepts` flag): profile/classification counts plus a `match`/`candidate`/`rejected` verdict histogram over the builtin + `[concepts] paths`/`disable`-configured catalog via `collect_concepts`. Corpus `exclusions` deliberately do not apply to the concepts pass (documented in the helper docstring).
3. **2E/E5 — build-graph reachability.** `cli::buildmodel::reachable_build` performs a bounded BFS over persisted `build_edge` `from`→`to` adjacency (kind-agnostic, variant-blind), seeded by the entity string verbatim plus `build_target` ids whose `name` matches. `strata reach --build` defaults to dependents (incoming edges); `--dependencies` walks outgoing edges; `--callees` is a usage error in build mode. Same `--depth`/`--limit`/`--cursor`/`--json` surface as call-graph reach, with `graph: "build"` and `direction: "dependencies"|"dependents"` in the envelope.

Cadence audit `docs/audits/2026-12-12-night-session-3-batch-audit.md` recorded two findings: AUDIT-STORE-001 (stale `entities` pass metadata — resolved in-batch) and AUDIT-STORE-002 (`reachable_build` materializes all edges unbounded — open/latent). `findings-index.md` was also repaired for the previous batch audit, which had findings but no index/history entries.

**Status:**
- [x] Complete

### What You Inspected

**Files examined:**
- `core/src/fact_store.rs` — `Fact` enum, `insert_with_variant`, `index_columns`, `deserialize_fact`, `reachable_page`, FTS `search_text`
- `core/src/semantic_model.rs` — `SemanticFile::references`, `Reference`/`ReferenceKind`, `TextRange`
- `core/src/passes.rs` — `PASSES` registry contract fields
- `cli/src/entities.rs` — `entity_facts`, `EntitiesSummary`, variant merging
- `cli/src/concepts.rs` — `semantic_file_and_diagnostics_cached`, `load_context`, `build_profiles`, `load_definitions_filtered`
- `cli/src/corpus.rs` — `RunOptions`, `EntryMetrics`, `collect_metrics`, `collect_concepts`
- `cli/src/buildmodel.rs` — `store_projects`, edge payload shape (`canonical_payload` + `project` key)
- `cli/src/main.rs` — `reach`/`entities`/`corpus run` dispatch and usage text
- `docs/development/agent-cadence.md`, `agent-session-types.md`, audit program docs

**Areas investigated:**
- Fact-family conventions (producer/source scoping, replace-on-rerun, variant tagging, `name`-column indexing, FTS coverage — `search_text` indexes the whole data JSON so `reference` facts are searchable with no extra work)
- Build-edge payload shape: `build_edge` facts serialize `BuildEdge` (`kind`/`from`/`to`/`conditions`) plus injected `project`; endpoints are not normalized columns, hence the in-memory adjacency walk rather than a SQL CTE

### What You Changed

**Files modified:**
- `core/src/fact_store.rs` — `Fact::Reference` variant + all match arms + round-trip test
- `core/src/passes.rs` — `entities` outputs/limitations corrected
- `cli/src/entities.rs` — reference-fact emission, summary field, unit test
- `cli/src/concepts.rs` — `semantic_file_and_diagnostics_cached_hit`
- `cli/src/corpus.rs` — `with_concepts`, cache/concept metrics, `collect_concepts`, test
- `cli/src/buildmodel.rs` — `reachable_build`, `edge_endpoints`, traversal test
- `cli/src/main.rs` — `reach --build`/`--dependencies` flags, output, usage; corpus `--with-concepts`; entities summary fields
- Docs: `project-status.md`, `repository-map.md`, `implementation-roadmap.md`, `near-term-phase-2.md`, `storage-and-query.md`, `findings-index.md`

**Files created:**
- `docs/audits/2026-12-12-night-session-3-batch-audit.md`
- This handoff

### What Remains

**Unfinished work:**
- [ ] 2E/E5 remainder: materialized/cached graph projections (import/dependency graph, concept evidence graph), `BuildCommand`/`BuildUnit`/`VariantSource` fact persistence (still unimplemented per roadmap note), finer invalidation scopes
- [ ] 2H/H3 remainder: fact-store size, invalidation cost, and remaining metric gaps; corpus-scale search benchmarks
- [ ] AUDIT-STORE-002: bound `reachable_build`'s edge materialization if corpus baselines show large `build_edge` counts

**Known issues:**
- `reachable_build` ignores variant tags on `build_edge` facts (conditioned edges followed unconditionally) — consistent with the documented kind-agnostic contract; revisit if variant-scoped reach is needed
- Corpus `--with-concepts` does not apply entry `exclusions` (measures the config-scoped project) — documented in `collect_concepts`

**Follow-up tasks:**
- [ ] Run `strata corpus run --with-concepts` on the pilot manifest to get first classification-distribution baselines
- [ ] Consider persisting cache hit rate and concept verdicts into `CorpusBaseline` for regression comparison (currently report-only)

### Where to Look

**For the next person working on this:**
- Start here: `cli/src/buildmodel.rs::reachable_build`, `core/src/fact_store.rs` `Fact::Reference` arms, `cli/src/corpus.rs::collect_concepts`
- Key files: `cli/src/entities.rs::entity_facts`, `cli/src/main.rs` `reach` arm (~line 2605)
- Related planning: `docs/planning/near-term-phase-2.md` §E2/E5/H3

**For understanding the context:**
- Background: `docs/architecture/storage-and-query.md`, `docs/decisions/canonical-build-model.md`
- Prior work: PRs #248–#257 (BuildProject lowerings, fact persistence, relativization)

### Verification Performed

**Tests run:**
```bash
cargo build --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

**Results:**
- All tests passed (incl. new `inserts_and_queries_reference_facts`, `entity_facts_include_reference_facts`, `collect_metrics_counts_cache_hits_and_concepts`, `reachable_build_walks_persisted_edges_both_directions`)
- Build/clippy/fmt clean; CI on PR #258 all green before squash-merge

**Manual checks:**
- [x] `strata entities tests/fixtures/c-sample --db` → 7 `reference` facts; `strata facts --type reference` and `strata search` return them
- [x] `strata reach --build` on a 3-target Makefile project: dependents/dependencies correct, `--depth 1` truncates, `--json` emits `graph`/`direction` fields

### Uncertainty

**What you couldn't verify:**
- `reachable_build` against non-Makefile `build_edge` producers (Maven/Gradle/CMake) — same payload contract, not exercised end-to-end
- `reference` fact volume on large repos — unmeasured until next corpus baseline run
- `--with-concepts` on a full manifest run — unit-tested on c-sample only

### Risks

**Risks introduced:**
- `reference` facts roughly double entity-fact counts on call-heavy files — store size impact unmeasured (mitigated: same replace-on-rerun scope; watch corpus fact-store-size metric)
- AUDIT-STORE-002: memory-bound `reach --build` on monorepo-scale stores (Low likelihood today)

### Documentation Updates

**Documentation created:**
- `docs/audits/2026-12-12-night-session-3-batch-audit.md`

**Documentation updated:**
- `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md`, `docs/planning/near-term-phase-2.md`, `docs/architecture/storage-and-query.md`, `docs/audits/findings-index.md`

### Commits

**Commit messages:**
```
0560069 - feat(cli,core): reference facts, corpus cache/concept metrics, reach --build
7a6fb46 - feat(cli,core): reference facts, corpus cache/concept metrics, reach --build (#258, squash-merged)
```

**Branch:**
`feature/night-session-2026-12-12-b` (merged; local `main` synced to `7a6fb46`)
