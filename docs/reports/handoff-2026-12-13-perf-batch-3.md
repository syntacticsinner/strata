# Handoff — Roadmap 4.1 Third Lossless Performance Batch

## Task Summary

**What was the task?**
Continue the performance/efficiency work from
`handoff-2026-12-13-kickoff-perf-batches.md`: implement the batches in
`docs/planning/performance-and-efficiency.md` (B1–B6) without any
information/functionality loss, verify on the ripgrep corpus
checkout, and update docs.

**What did you accomplish?**
Landed commit `176afbf` on `docs/handoff-perf-batches` covering B1,
B3, B4a, B4b, B5 (partial), B2 (mostly), and a partial B6. Measured
ripgrep `corpus run --with-callgraph --with-dataflow --with-concepts`:
~104s → ~39.9s cold-ish / ~5.9s fully warm, with byte-identical
metrics (7966 call edges / 1105 resolved / 6861 unresolved, 71492
dataflow facts / 3341 graphs, 3250 classifications / 3766 profiles).

**Status:**
- [x] Complete (for the landed scope; B6 full session, B7 parallelism,
  and B8 incremental remain by design — see What Remains)

## What You Inspected

**Files examined:**
- `core/src/fact_store.rs` — insert/import column extraction,
  `query_fact_rows`, `delete_for_source`, `facts_for_function`,
  migrations
- `core/src/cache.rs` — `ContentCache` kinds (`graphs`, `semantic`,
  `calls`), `tree_key`, `file_content_key`
- `cli/src/concepts.rs` — `ProjectContext`, `build_profiles_and_variants`,
  all eight `*_call_evidence` fns, `entity_variants`,
  `semantic_file_and_diagnostics_cached`, `classify_repository`
- `cli/src/calls.rs` — `call_graph_cache_key`, `cached_call_graph`,
  `build_call_graph`
- `cli/src/corpus.rs` — `collect_metrics`, `collect_callgraph`,
  `collect_dataflow`, `collect_concepts`, `cfg_graphs`
- `cli/src/analyze.rs`, `cli/src/dataflow.rs`, `cli/src/findings.rs`,
  `cli/src/explain.rs`, `cli/src/eval.rs`, `cli/src/main.rs`,
  `cli/src/entities.rs`, `frontends/src/{callgraph,project}.rs`,
  `core/src/dataflow.rs`, `core/src/findings.rs`,
  `core/src/build/project.rs`

**Documentation read:**
- `docs/planning/performance-and-efficiency.md` — the plan being
  executed (now carries a "Landed status" section)
- `docs/development/implementation-roadmap.md` §4.1 — changelog
  convention for perf batches
- `docs/project-status.md` — changelog convention

**Areas investigated:**
- Whether `delete_for_source`'s `LIKE` prefix misses
  `idx_producer_source` — it does not; the `(producer, source)`
  composite covers the producer prefix and LIKE only filters within
  it. No change needed.
- Whether concepts C/C++ call evidence can share `strata calls`
  cache entries — it cannot: `calls` graphs apply compile-command
  defines (`call_graph_with_defines`), concepts uses plain
  `call_graph()`. Solved with a distinct `calls-concepts:` key seed.
- Whether `eval`'s `data.contains` can map to SQL `LIKE` — no,
  `LIKE` is case-insensitive; used `instr(data, ?)` instead.

## What You Changed

**Files created:**
- `docs/planning/performance-and-efficiency.md` — the perf plan
  (created in the prior planning session, committed here)
- `docs/reports/handoff-2026-12-13-perf-batch-3.md` — this handoff

**Files modified (all in commit `176afbf`):**
- `core/src/dataflow.rs` — `reaching_definitions` sorts reaching sets
  by `(row, col, variable)` for deterministic output (B1)
- `frontends/src/callgraph.rs` — `funcs_map` memoizes
  `file_functions`; imports map borrowed not cloned;
  `function_entity`/`entity_variant`/`import_glob`/
  `resolve_path_callee` take the map (B3)
- `frontends/src/project.rs` — `module_of` reverse index (B3)
- `cli/src/concepts.rs` — `makefile_target_text` hoist in
  `load_context`/`stage_evidence` (B4a); `ProjectContext.cache` +
  `set_cache`; all eight `*_call_evidence` fns route through
  `calls::cached_concept_call_graph`; `build_profiles_and_variants`
  uses `semantic_file_and_diagnostics_cached`; `entity_variants`
  split into `file_entity_variants` (cached, `variants` kind,
  C/C++ defines folded into key) + `compute_file_variants`;
  `classify_repository_with_cache` added (B2)
- `cli/src/calls.rs` — `call_graph_key_scope` refactor;
  `concept_call_graph_cache_key`, `ConceptCallGraph`,
  `build_concept_call_graph`, `cached_concept_call_graph` (B2/B3)
- `cli/src/corpus.rs` — `collect_callgraph`/`collect_dataflow`/
  `collect_concepts` take `Option<&ContentCache>`;
  `cached_cfg_graphs` helper stores agnostic-variant graph entries (B2)
- `cli/src/analyze.rs` — `AnalyzeOptions.cache_dir`; one shared
  `ContentCache` across entities/concepts/dataflow/callgraph phases;
  one shared plain `scan_repository` for dataflow+callgraph with
  preserved error semantics (B2/B6)
- `cli/src/main.rs` — `--cache <dir>` for `analyze` and `concepts`;
  usage strings (B2)
- `cli/src/findings.rs` — `fact_pairs`/variant-diff use
  `query_by_type_and_function`/`query_by_type_with_variants_and_function`;
  `AnalyzeOptions` literal updated (B5)
- `cli/src/explain.rs` — function filter pushed into SQL (B5)
- `cli/src/eval.rs` — expectations use
  `FactStore::has_fact_payload_containing` (`instr`) instead of
  exporting all facts (B5)
- `cli/src/entities.rs` — unchanged this batch (already accepted a
  cache param)
- `core/src/cache.rs` — `#[derive(Clone)]` on `ContentCache`;
  `variants_key` (B2)
- `core/src/fact_store.rs` — value-based column extractors +
  `skips_index_parse` + `fact_index_columns` single-parse path in
  `insert_with_variant`/`import_facts`; `query_fact_rows`/`query_facts`
  gained `function: Option<&str>`; new public
  `query_by_type_and_function`,
  `query_by_type_with_variants_and_function`,
  `has_fact_payload_containing` (B4b/B5)
- `cli/tests/integration.rs` — `cache_dir: None` in five
  `AnalyzeOptions` literals
- `docs/development/implementation-roadmap.md`,
  `docs/project-status.md` — changelog entries
- `docs/planning/README.md` — link to the plan

**Dependencies added:** none.

**Configuration changes:** none (new `--cache <dir>` CLI flags only).

## Resume State

**Current position:**
- Active task/increment: none — batch committed and verified
- Exact next action: user decides whether to open a PR (branch
  `docs/handoff-perf-batches`, one commit ahead of `main`'s
  `197aa4a`... actually the branch also carries the earlier docs
  commit; check `git log main..HEAD` before PR)
- Todo/done state: B1, B3, B4a, B4b, B5(partial), B2(mostly),
  B6(partial) done; B6-full, B7, B8 open by design

**Durable state already written:**
- [x] Roadmap/status docs updated through the third batch
- [x] Session notes/handoff updated (this file)
- [x] Deferrals/blockers recorded in the plan's "Landed status" section

**Compression safety:**
- [x] Current task is checkpointed at a verifiable boundary (commit +
  green tests + benchmark numbers)
- [x] No in-progress task is expected to span context compression
- [x] Next agent should reread `docs/planning/performance-and-efficiency.md`
  §7 "Landed status" before continuing

## What Remains

**Unfinished work:**
- [ ] B6 full — shared in-process analysis session (§3.1 of the plan):
  one scan + lazily-shared parsed files/products across
  entities/dataflow/concepts/callgraph phases. Largest refactor;
  the plan sequences it after caches prove the product set.
- [ ] B7 — rayon parallelism (§3.6): ordered collect + serial store
  writes for determinism; needs a decision record.
- [ ] B8 — content-digest incremental reruns (§3.7): riskiest
  correctness surface; last by design.
- [ ] B2 remainder — shared *default* cache dir (decision-record
  candidate: `target/.strata-cache` vs platform cache dir vs explicit
  `--cache` only) and per-kind cache hit/miss metrics (today only the
  `semantic` kind feeds `cache_hits`/`cache_misses`).
- [ ] B4 remainder — SQLite pragma decision (`journal_mode=WAL`,
  `synchronous`) for the derived-facts store.
- [ ] B5 remainder — `load_dataflow_evidence` still deserializes all
  rows of each finding family (variant-constraint satisfaction can't
  push to SQL cheaply); `query_by_type*` projection/index work
  (M5 P6 — benchmark before adding storage).

**Known issues:**
- `strata analyze --with-dataflow` still parses + CFG-lowers every
  file per run when `--cache` is absent; cache is opt-in everywhere.
- Corpus `cache_hits`/`cache_misses` only count the `semantic` kind;
  graphs/calls/variants hits are invisible in metrics.
- Warm-run stage times on ripgrep: dataflow 3.5s, concepts 1.8s —
  analyses still recompute on cached products by design.

**Technical debt:**
- `call_graph_key_scope` fingerprints whole trees per seed; corpus
  callgraph with 8 seeds in one crate re-hashes the same `.rs` files
  8× (still ≪ the saved 23s, but memoizable).
- `cli::dataflow::prepare` opens `ContentCache` per file inside
  `analyze`'s loop (one `create_dir_all` per file — negligible, but a
  shared handle would be cleaner).

**Follow-up tasks:**
- [ ] Decision records for: shared default cache location, rayon dep,
  SQLite pragmas, digest-skip semantics, `AnalysisSession` placement
  (see plan §8).
- [ ] `/report`-worthy milestone if the session/B7/B8 land.

## Where to Look

**For the next person working on this:**
- Start here: `docs/planning/performance-and-efficiency.md` — §7
  "Landed status" lists exactly what is done vs open per batch
- Key files: `core/src/{fact_store,cache,dataflow}.rs`,
  `cli/src/{concepts,calls,corpus,analyze,dataflow}.rs`,
  `frontends/src/{callgraph,project}.rs`
- Key functions: `fact_index_columns`, `skips_index_parse`,
  `query_fact_rows`, `cached_concept_call_graph`,
  `concept_call_graph_cache_key`, `build_concept_call_graph`,
  `cached_cfg_graphs`, `file_entity_variants`,
  `semantic_file_and_diagnostics_cached`, `ProjectContext::set_cache`,
  `classify_repository_with_cache`
- Related decisions: `docs/decisions/compile-command-variants.md`
  (why concepts call graphs must not share `calls` cache entries)
- Prior work: `docs/reports/handoff-2026-12-13-kickoff-perf-batches.md`

**For understanding the context:**
- Background: roadmap §4.1 + `docs/planning/mid-term-phase-3-4.md`
  (M5 perf goals P1–P6, benchmark-gate rule)
- Architecture: `docs/architecture/overview.md`

## Verification Performed

**Tests run:**
```bash
cargo test --workspace        # all pass (8 test-result groups, 0 failed)
cargo clippy --workspace --all-targets -- -D warnings   # clean
cargo fmt --check             # clean
cargo check --workspace       # clean
```

**Benchmark (debug build, ripgrep checkout):**
```bash
target/debug/strata corpus run corpus/manifest.toml \
  --only ripgrep --with-callgraph --with-dataflow --with-concepts --json
```
- Run 1 (new artifact kinds cold, semantic warm): 39.9s —
  stages: callgraph 10.5s, concepts 16.1s, dataflow 12.8s,
  entities 0.34s, scan 0.11s
- Run 2 (fully warm): 5.9s — stages: callgraph 0.27s,
  concepts 1.77s, dataflow 3.46s, entities 0.28s, scan 0.10s
- Baseline before this batch: ~104s total (callgraph 33.1s,
  concepts 55.1s, dataflow 11.3s, entities 0.3s)
- Metrics identical across runs and vs baseline.

**Manual checks:**
- [x] Verified all eight `*_call_evidence` fns use plain
      `call_graph()` (no defines) before caching them under a
      distinct key seed
- [x] Verified skip-set fact types carry no indexable payload fields
      (`build_unit`/`package_dependency`/`build_target` intentionally
      NOT skipped — their `canonical_payload` forms feed `name`)
- [x] `instr` vs `LIKE` case-sensitivity checked for eval pushdown

## What You Learned

**Surprises or discoveries:**
- The single biggest cold-run win was not caching but the B3
  memoization: callgraph 33s→10.5s and concepts 55s→16s *while still
  populating* the new cache kinds.
- `FunctionGraph`/`CallGraph`/`SemanticFile`/`Variant` already derive
  serde, so every needed artifact kind was cacheable with zero new
  types except `ConceptCallGraph` (needed for Java `src_root`).
- Corpus `cached_cfg_graphs` stores agnostic variants safely ONLY
  because the corpus cache dir (`target/.strata-corpus-cache`) is
  disjoint from user `--cache` dirs — documented in the helper.

**Things that didn't work:**
- `continue` inside `unwrap_or_else` closure in `run_callgraph` —
  rewrote as `let Ok(graph) = built else { continue }`.
- Python regex extraction of fact-type payloads for the skip-set
  audit — replaced by direct reads of each `Fact` arm +
  `build/project.rs` struct definitions.

**Process improvements:**
- The verify loop (fmt → check → test → clippy → benchmark) caught
  only mechanical issues; the real risk was semantic (cache-key
  collisions, variant defines) — addressed by distinct seeds and
  key-name define folding.

## Uncertainty

**What you couldn't verify:**
- Byte-identical *fact-store* output for `strata analyze --cache`
  runs (corpus metrics verified identical; analyze's store contents
  not diffed this batch — prior batches verified store equality;
  cache paths produce the same products by construction but a store
  A/B would close the loop).
- Warm-cache behavior on non-ripgrep corpus entries (only ripgrep
  measured).
- Whether `query_by_type_and_function`'s SQL filter is observably
  faster on finding-heavy stores (pushdown is correct-by-construction;
  no benchmark was run on `findings --function`).

**Assumptions made:**
- `function` column == payload `function` field for all finding fact
  types (true: column is derived from the same field at insert and
  backfilled by migration).
- `Variant::agnostic()` graph variants in corpus cache entries are
  never read (true: `cached_cfg_graphs` discards them).
- `strata diff`'s `load_context`/`build_profiles` calls stay
  uncached (acceptable; diff is not a hot repeat path).

**Open questions:**
- Should `strata analyze` get a *default* cache location so repeat
  runs are fast without flags? (decision-record candidate)
- Should corpus cache-hit metrics count all kinds, not just
  `semantic`?

## Risks

**Risks introduced:**
- Cache-key correctness for `calls-concepts:` seeds — mitigated by
  reusing `call_graph_key_scope` (same roots/exts as `calls`) and a
  distinct seed; C/C++ additionally omit the compile-commands
  fingerprint because defines are never applied (correct: the graph
  does not depend on them).
- `variants` cache entries for C/C++ fold `defined_macros()` into the
  key name — same contract as `graphs_key` in `cli::dataflow`.
- `entity_variants` refactor changed insert-order within a file's
  entries from BTreeMap-ordered to Vec-ordered, but the final merge
  is into a `BTreeMap` — output identical.

**Existing risks this affects:**
- The `reaching` nondeterminism fix changes stored fact payload
  ordering vs older stores — intentional (determinism); baselines
  comparing raw JSON could see diffs on rerun, which is the point.

## Documentation Updates

**Documentation created:**
- `docs/planning/performance-and-efficiency.md` — perf plan with
  landed-status section
- `docs/reports/handoff-2026-12-13-perf-batch-3.md` — this handoff

**Documentation updated:**
- `docs/development/implementation-roadmap.md` — §4.1 pointer +
  changelog entry
- `docs/project-status.md` — changelog entry
- `docs/planning/README.md` — plan link
- `cli/src/main.rs` usage strings for `analyze`/`concepts --cache`

**Documentation that needs updating:**
- `docs/architecture/` cache/artifact docs if any describe the
  artifact kinds exhaustively — check whether `variants` kind and
  `calls-concepts:` seed need listing (grep for "semantic"/"graphs"
  kind docs).

## Commits

**Commit messages:**
```
176afbf - perf: determinism fix, callgraph memoization, cache completion (roadmap 4.1)
```

**Branch:**
`docs/handoff-perf-batches` (also carries the earlier docs commit
`197aa4a` — the perf work is one commit on top)
