# Handoff — Roadmap 4.1 Fourth–Sixth Lossless Performance Batches (kickoff work session)

## Task Summary

**What was the task?**
`/kickoff work large continue` — continue the roadmap 4.1 performance
plan (`docs/planning/performance-and-efficiency.md`) through repeated
rounds until a stop condition.

**What was accomplished?**
Three PRs merged to `main` this session, all verified
(test/clippy/fmt green in CI) and benchmarked on the ripgrep corpus
checkout:

- **PR #323** (`cd09829`) — third perf batch (landed in the prior
  session, PR'd + merged here): determinism fix, callgraph
  memoization, cache completion, read-path pushdown.
- **PR #324** (`d3357d2`) — fourth batch: shared default cache
  `<root>/target/.strata-cache` for `analyze`/`concepts`/`entities`
  (`--cache`/`STRATA_CACHE_DIR`/`--no-cache`/`STRATA_NO_CACHE`),
  per-kind `CacheKindStats` → `cache_kinds` corpus metric, `analyze`
  `stages_ms`, `journal_mode=WAL`+`synchronous=NORMAL`. Decisions:
  `default-analysis-cache.md`, `fact-store-pragmas.md`.
- **PR #325** (`691e1a7`) — fifth batch: `load_dataflow_evidence` uses
  `FactStore::query_index_rows_for_types` (index-column projection, no
  payload deserialization); `rayon` parallelism for
  `extract_entities` per-file compute with serial ordered store
  writes (`decisions/rayon-parallelism.md`). Analyze `entities` stage
  26.4s → 15.2s on ripgrep.

**Status:**
- [x] Session loop ran 4 rounds; each closed with a merged PR
- [x] Stop reason: remaining scoped work (dataflow compute/store
  split, B6 session, B8 digest-skip) exceeds what fits safely in one
  context window — durable resume state written here per kickoff
  rules; NOT a claim that scope is exhausted.

## What You Inspected

- `cli/src/{analyze,entities,concepts,calls,dataflow,corpus,main,
  cache_dir(new),lib}.rs`, `core/src/{cache,fact_store,dataflow,
  scan,variant}.rs`, `frontends/src/{callgraph,project}.rs`
- Warm-run stage profile via new `analyze --json` `stages_ms` on
  `target/corpus-checkouts/ripgrep` (the measurement that re-scoped
  B6 and prioritized B7)

## What You Changed

All changes are merged on `main` (see Commits). Highlights:

- `cli/src/cache_dir.rs` (new) — cache-dir resolution precedence
- `core/src/cache.rs` — `CacheKindStats` + shared `Arc<Mutex>` stats
- `cli/src/corpus.rs` — `cache_kinds` per-entry metric (diffed from
  stats snapshots)
- `cli/src/analyze.rs` — `stages_ms` per pass
- `core/src/fact_store.rs` — WAL/NORMAL pragmas;
  `query_index_rows_for_types` + `FactIndexRow`
- `cli/src/concepts.rs` — `load_dataflow_evidence` rewritten on the
  projection (variant satisfaction still in Rust)
- `cli/src/entities.rs` — parallel compute / serial store split
- `cli/Cargo.toml` — `rayon = 1.12`
- Docs: 3 new decision records, plan §7 landed-status (fourth/fifth
  batches), roadmap + project-status changelog entries

## Resume State

**Current position:**
- Branch: `main`, clean, up to date with `origin/main` (`691e1a7`)
- Exact next action: **Round 5 = dataflow compute/store split** —
  the dominant remaining warm cost (`dataflow` stage ~70s of ~103s
  total warm `analyze --with-dataflow --with-callgraph` on ripgrep).

**Durable state already written:**
- [x] Plan §7 "Landed status" records batches 4–5 + the B6 re-scope
  finding + B8 still open
- [x] Roadmap §4.1 + project-status changelog entries through batch 5
- [x] This handoff

**Compression safety:**
- [x] All work committed + merged; nothing in-flight
- [x] Next agent should reread plan §7 before selecting the next batch

## What Remains

**Next batch to select (in priority order):**

1. **B7 continuation — `cli::dataflow` compute/store split.**
   `run_analysis_inner` (~1350 lines, ~20 `insert_with_variant` sites)
   interleaves fact computation and store writes per analysis.
   Split into: per-(file,analysis) pure fact computation → ordered
   collect → serial `transact` writes. Same pattern as
   `extract_entities`. Expected: dataflow stage ~70s → ~15-25s on
   ripgrep (12 analyses × ~90 files parallel over cores, writes
   serial). Also hoist `discover_config` out of per-file `run_many`
   (currently rediscovered per file — minor).
2. **B7 continuation — `concepts`/`callgraph`/`corpus` stages**
   (10.6s/6.8s warm) if the dataflow split lands cleanly; same
   ordered-collect-serial-write contract.
3. **B6 re-scoped** — §3.1 `ParsedFile` session is likely NOT worth
   the churn post-cache (warm runs are write/compute-bound; scans are
   ~0.1s; parses are cache hits). Revisit only if a measured consumer
  (editor/M3) needs intra-run sharing. Recorded in plan §7.
4. **B8 — digest-skip incremental** — last; needs per-fact-family
   input audit + decision record. Only after B7 measured.
5. **Small remainders:** `cli::dataflow::prepare` opens
   `ContentCache` per file (one `create_dir_all` per file — pass the
   opened cache through `DataflowOptions`); corpus `tree_key`
   re-hashes per seed (memoize file hashes per run); `strata diff`/
   `findings --base` still uncached (deliberate — see
   default-analysis-cache.md).

**Decision records still owed:** digest-skip semantics (B8);
`AnalysisSession` placement only if B6 is revived.

## Where to Look

- Plan + landed status: `docs/planning/performance-and-efficiency.md` §7
- Decisions: `docs/decisions/{default-analysis-cache,fact-store-pragmas,rayon-parallelism}.md`
- Key code: `cli/src/dataflow.rs` (`prepare`/`run_many`/
  `run_analysis_inner`), `cli/src/entities.rs`
  (`compute_file_entities`/`FileComputation` — the parallel pattern to
  copy), `core/src/fact_store.rs` (`transact`,
  `query_index_rows_for_types`), `core/src/cache.rs` (`stats()`)
- Benchmark recipe: `strata analyze target/corpus-checkouts/ripgrep
  --with-dataflow --with-callgraph --json` → `stages_ms`

## Verification Performed

- `cargo build/test/clippy/fmt` — all green locally AND in CI for
  each PR
- Warm `analyze` stage timings recorded above (entities 26.4→15.2s;
  other stages unchanged as expected)
- `strata entities` output parity (files/symbols identical;
  variant-path integration tests pass)

**Not verified:** byte-identical fact-store diff for the rayon
entities path (row order preserved by construction + serial ordered
writes; corpus metrics identical). A store A/B (`strata analyze` twice,
`sqlite3 .dump | sort` diff) is a cheap follow-up if desired.

## What You Learned

- **Measurement beats planning:** the B6 `ParsedFile` session was the
  plan's "biggest refactor" but post-cache measurements show warm runs
  are dominated by fact writes + analysis compute — the session's
  remaining value is mostly JSON decode. Always re-measure before
  committing to the largest refactor.
- `analyze`'s new `stages_ms` made this visible immediately — the
  §3.8 instrumentation paid for itself in one session.
- The parallel pattern that works here: pure per-file compute →
  `par_iter` indexed collect → serial `transact` writes in original
  order. `FactStore` stays `!Sync`; determinism preserved.

## Uncertainty

- rayon speedup on non-ripgrep checkouts (caddy/postgres/vscode) not
  measured — expect similar shape (per-file CPU-bound).
- Whether `dataflow`'s split yields the estimated ~3-4× (analysis
  compute may itself be cheap vs fact serialization+insert; measure
  after split — if inserts dominate, WAL pragma already helped and
  further gains need batch-size or payload work, not parallelism).

## Risks

- `rayon` global pool: memory = ~num_cpus × per-file products;
  corpus `memory_bytes` metric will show it on next corpus run.
- `entities` parallel path changes *when* compile-command resolution
  happens (all upfront vs per-file) — same results, slightly different
  I/O timing; C/C++-heavy repos should be spot-checked.

## Documentation Updates

- `docs/planning/performance-and-efficiency.md` — §7 batches 4–5 +
  B6 re-scope note; §8 two candidates marked decided
- `docs/development/implementation-roadmap.md` — §4.1 changelog ×2
- `docs/project-status.md` — changelog ×2
- `docs/decisions/` — 3 new records (listed above)
- `cli/src/main.rs` usage strings (`--no-cache`)

## Commits

```
691e1a7 perf: evidence index projection + rayon entities parallelism (roadmap 4.1) (#325)
d3357d2 perf: default analysis cache, per-kind metrics, analyze timings, store pragmas (roadmap 4.1) (#324)
cd09829 perf: determinism fix, callgraph memoization, cache completion (roadmap 4.1) (#323)
```
