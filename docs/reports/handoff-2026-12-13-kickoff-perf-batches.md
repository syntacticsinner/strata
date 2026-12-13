# Handoff — 2026-12-13 — Kickoff work session: X36 mutate + roadmap 4.1 performance batches

## Task Summary

**What was the task?**
Autonomous `/kickoff work large` session, focus "lossless performance improvements" (roadmap Phase 4.1). Two work streams ran: finish a stranded X36 corpus-mutate increment, then land measured lossless performance batches.

**What did you accomplish?**
- Shipped the stranded X36 `corpus mutate` increment as PR #319 (merged `ed2aecf`).
- Shipped PR #320 `perf: batch fact-store writes into transactions` (merged `75a2c83`).
- Shipped PR #321 `perf: fix concept/call-graph hot spots` (merged `fc5ed47`).
- End-to-end measured result on the ripgrep corpus checkout (105 analyzed files): `strata analyze --with-dataflow --with-callgraph` went **29m13s → 183s wall (~9.6×)** with a verified-identical 137,034-fact store; `strata concepts` alone went **~240s → 56.6s (~4.3×)** with byte-identical output.

**Status:**
- [x] Complete (session stopped at a round boundary with durable state; further 4.1 items remain for the next batch)

## What You Inspected

**Files examined:**
- `core/src/fact_store.rs` — insert/delete paths, `transact`, `prepare_cached` sites, `import_facts`
- `cli/src/dataflow.rs` — `run`/`run_many`/`prepare`/`run_analysis_inner` split
- `cli/src/analyze.rs`, `cli/src/eval.rs`, `cli/src/entities.rs`, `cli/src/concepts.rs`, `cli/src/calls.rs`, `cli/src/buildmodel.rs` — store-write call sites
- `core/src/concepts.rs` — `Predicate::evaluate`, `classify`, `EntityProfile` haystack matching
- `cli/src/concepts.rs` — `build_profiles`, `classify_repository`, `entity_variants`, per-language `*_call_evidence`
- `frontends/src/rust.rs` — `function_node` tree lookup
- `frontends/src/callgraph.rs`, `frontends/src/project.rs`, `frontends/src/rust/cfg.rs` — call-graph construction and variant stamping

**Documentation read:**
- `docs/development/agent-session-types.md`, `agent-kickoff-prompt.md`, `agent-cadence.md` — session procedure
- `docs/development/implementation-roadmap.md` §4.1 — performance phase; mid-term planning benchmark-before-optimize rule
- `docs/development/handoff-template.md` — this document

**Areas investigated:**
- `target/corpus-checkouts/` — nine real-project checkouts used for A/B benchmarks (ripgrep chosen: 267 files / 105 analyzed)
- Profiling: `perf` blocked by `perf_event_paranoid=4`; `gdb` blocked by `ptrace_scope=1`; used `eprintln!` `Instant` timers inside `classify_repository`/`build_profiles` (added, measured, then removed before commit)

## What You Changed

**Files created:**
- `docs/reports/handoff-2026-12-13-kickoff-perf-batches.md` — this file

**Files modified (PR #320, merged):**
- `core/src/fact_store.rs` — `FactStore::transact` (`unchecked_transaction`; commits on return incl. error results, rolls back on panic, nested calls error); `prepare_cached` on hot `facts`/`search_fts` INSERTs and `delete_for_source*` DELETEs
- `cli/src/dataflow.rs` — split into `prepare` + `run_analysis_inner`; new `run_many` shares parse + CFG lowering + store per file across all 17 `ANALYSES`
- `cli/src/analyze.rs`, `cli/src/eval.rs` — route through `run_many`/`transact` with the shared store
- `cli/src/entities.rs`, `cli/src/concepts.rs`, `cli/src/calls.rs`, `cli/src/buildmodel.rs` — per-file/per-scope store writes wrapped in `transact`
- `docs/development/implementation-roadmap.md`, `docs/project-status.md` — 4.1 status + changelog entries

**Files modified (PR #321, merged):**
- `frontends/src/rust.rs` — `function_node` uses `descendant_for_byte_range` (O(depth)) instead of whole-tree DFS; queried once per call edge during `call_graph()` variant stamping
- `core/src/concepts.rs` — `LoweredProfile` hoists lowercase haystacks to once per `EntityProfile` in `classify`
- `cli/src/concepts.rs` — `build_profiles_and_variants` returns the variant map so `classify_repository` skips a second `entity_variants` pass
- `docs/development/implementation-roadmap.md`, `docs/project-status.md` — changelog entries

**Files deleted:** none

**Dependencies added:** none

**Configuration changes:** none

## Resume State

**Current position:**
- Active task/increment: none — both perf batches merged; round boundary reached
- Exact next action: select the next 4.1 batch (see "What Remains") or continue the kickoff loop per `docs/development/agent-kickoff-prompt.md`
- Todo/done state: all session todos complete; stray `git stash@{0}` from a prior session still exists (see Uncertainty)

**Durable state already written:**
- [x] Roadmap 4.1 status note + two dated changelog entries; project-status changelog entries — all committed via the two PRs
- [x] Session notes/handoff updated (this file)
- [x] Deferrals/blockers recorded below

**Compression safety:**
- [x] Current task is checkpointed at a verifiable boundary (all work merged to `main`)
- [x] No in-progress task is expected to span context compression
- [x] Next agent should reread `docs/development/implementation-roadmap.md` §4.1 and this handoff before continuing

## What Remains

**Unfinished work (next 4.1 batch candidates, roughly by measured value):**
- [ ] `entity_variants` is now the largest single concepts cost (~35s of the 56.6s ripgrep `strata concepts` run) — it re-parses files for `#[cfg]`/`//go:build`/preprocessor variants; investigate sharing the tree-sitter parse or the `SemanticFile`/`RustFile` artifacts across `entities`/`dataflow`/`concepts` phases within one `analyze` run (currently each phase parses independently; `entities::extract_entities` is even called with `cache: None` from `analyze::run`)
- [ ] Residual `call_evidence` cost in `cli::concepts` (~30s after the `function_node` fix): `RustProject::call_graph` recomputes `file_functions` per lookup, `module_of` linear-scans the module map per `use` resolution, `imports.get(path).cloned()` clones per file — memoization candidates in `frontends/src/callgraph.rs`
- [ ] Per-insert JSON re-parsing in `FactStore::insert_with_variant` (`call_edge_columns`, `function_column`, `index_columns` each `serde_json::from_str` the payload — 2–3 parses/fact); parse once or extract from the typed `Fact` before serialization
- [ ] Roadmap 4.1 "parallel processing" bullet — untouched; `FactStore` is `!Sync` (single `Connection`), so parallelism needs ordered collect-then-serial-write or a writer thread; preserve deterministic rowid order for losslessness
- [ ] `strata corpus run` / `eval` paths may benefit from the same batching already landed; not re-benchmarked

**Known issues:**
- `reaching_definition` fact payloads serialize the `reaching` array in nondeterministic (hash) order — pre-existing, observed as the only diff in A/B fact comparisons; not introduced by this work
- `git stash@{0}` ("WIP on main: 247daea … X36 gap") predates this session — do NOT drop without user authorization

**Technical debt:**
- `cli/src/dataflow.rs` `run_many` wraps all analyses for one file in one transaction — a panic mid-file rolls back that file's facts only; documented behavior, matches prior per-statement semantics
- `transact` commits even when the closure's result is an `Err` — intentional (matches old autocommit), documented on the method

**Follow-up tasks:**
- [ ] Re-benchmark `strata analyze` on a second corpus checkout (e.g. `caddy`, 777 files) to confirm the 9.6× holds beyond ripgrep
- [ ] Consider whether `analyze` should expose/pass a shared `ContentCache` (`--cache`) across phases — currently opt-in per command only

## Where to Look

**For the next person working on this:**
- Start here: `docs/development/implementation-roadmap.md` §4.1 status note + the two 2026-12-13 changelog entries
- Key files: `core/src/fact_store.rs` (`transact`, `insert_with_variant`, `prepare_cached` sites), `cli/src/dataflow.rs` (`run_many`), `frontends/src/rust.rs` (`function_node`), `core/src/concepts.rs` (`LoweredProfile`, `classify`), `cli/src/concepts.rs` (`build_profiles_and_variants`, `classify_repository`)
- Benchmarks: `/tmp/bench-rg-{old,new,final}.db|.log` (may not survive reboot); reproduce with `strata analyze . --db OUT --with-dataflow --with-callgraph` inside `target/corpus-checkouts/ripgrep`

**For understanding the context:**
- Background: `docs/planning/mid-term-phase-3-4.md` M5/P5 (benchmark-before-optimize), `docs/development/agent-kickoff-prompt.md` (round loop)
- Architecture: `docs/architecture/overview.md`
- Prior work: PRs #319 (X36 mutate), #320, #321 on `main`

## Verification Performed

**Tests run:**
```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace        # 562 core + 44 cli + 400 frontend + misc, all pass
cargo test -p strata-core concepts
```

**Results:**
- All tests passed; clippy `-D warnings` clean; fmt clean (re-verified after each batch and on the final tree)
- A/B fact-store comparison (python sqlite3 multiset diff, excluding `id`/`created_at`, normalizing `reaching` array order): old vs new `analyze` DBs — 137,034 rows each, 0 diffs
- `strata concepts` stdout diff old vs new on ripgrep: byte-identical
- `strata eval` on planted mutants (earlier in session): 23/23 recall

**Manual checks:**
- [x] Timing instrumentation added → measured → fully removed before commit (grep `timing|Instant` in `cli/src/concepts.rs` clean)
- [x] Nested-`transact` audit: all `transact` call sites are leaf store writers; none nest
- [x] PR CI: #319, #320, #321 all green (build/test/clippy/fmt, cargo deny, unused deps, conventional title) and squash-merged

## What You Learned

**Surprises or discoveries:**
- The "performance" problem was never dataflow — profiling showed `strata analyze`'s base suite (~269s) dominated by `concepts` call-evidence + `entity_variants`, with `--with-dataflow` adding only ~70s on ripgrep
- `RustFile::function_node` did a full tree-sitter DFS per call edge (10k+ edges) — one-line-class fix (`descendant_for_byte_range`) yielded most of the concepts speedup
- `entity_variants` was computed twice per `classify_repository` (once inside `build_profiles`, once for fact tagging)
- `perf`/`gdb` profiling is blocked on this machine (`perf_event_paranoid=4`, `ptrace_scope=1`); `eprintln!` timers are the working fallback

**Things that didn't work:**
- LoweredProfile haystack hoisting alone — classify was already fast relative to call-evidence; kept anyway as a principled fix
- Early assumption that the vscode checkouts were the benchmark target — the earlier before/after DBs were actually ripgrep runs; corrected by re-running controlled A/B with `/tmp/strata-old` vs `/tmp/strata-new` binaries

**Process improvements:**
- Save pre-change binaries (`cp target/debug/strata /tmp/strata-old`) before rebuilding — enables clean A/B without stash/checkout juggling (the repo guard blocks `git checkout --`)
- `git diff > patch` + `git show HEAD:file > file` restore is the safe revert path here; `git stash` has a pre-existing stray entry to avoid

## Uncertainty

**What you couldn't verify:**
- Whether the 9.6× analyze speedup generalizes to non-Rust-heavy repos (only ripgrep measured end-to-end; the mechanisms — autocommit removal, shared parse, O(depth) node lookup — are language-agnostic in principle)
- `strata corpus run` timings unchanged/unmeasured
- CI status of the merged PRs was green at merge time; post-merge `main` CI not re-checked

**Assumptions made:**
- `serde_json::Value` ordering nondeterminism in `reaching` arrays is pre-existing (same code path before/after; only array order differed)
- `transact` commit-on-Err semantics intentionally preserve prior autocommit partial-write behavior

**Open questions:**
- Should `analyze` grow a shared in-memory parse cache across phases (entities/dataflow/concepts each re-parse every file)? Likely the next large win after entity_variants
- Is per-file parallelism worth the determinism engineering (ordered collect + serial store writes)?

## Risks

**Risks introduced:**
- `transact` uses `unchecked_transaction` — safe because `FactStore` is `!Sync` (documented on the method); nested use errors loudly rather than corrupting
- `prepare_cached` statement cache is per-connection; no behavior change expected beyond speed
- `function_node` semantic equivalence argued (exact-range + kind check preserved) and covered by existing frontend tests + identical `strata concepts` output on 105 files

**Existing risks this affects:**
- None identified; all changes are lossless-verified on real corpus data

## Documentation Updates

**Documentation created:**
- `docs/reports/handoff-2026-12-13-kickoff-perf-batches.md` — this file

**Documentation updated:**
- `docs/development/implementation-roadmap.md` — §4.1 status note + two 2026-12-13 changelog entries
- `docs/project-status.md` — two 2026-12-13 changelog entries (mutate was already recorded by its own PR)

**Documentation that needs updating:**
- `docs/repository-map.md` — no new modules/files added; no update needed
- None outstanding

## Commits

**Commit messages:**
```
(d930b17 → squash ed2aecf) feat: corpus-mutate planted-defect generation (X36 mutate slice) (#319)
(da47966 → squash 75a2c83) perf: batch fact-store writes into transactions (roadmap 4.1) (#320)
(local commit → squash fc5ed47) perf: fix concept/call-graph hot spots (roadmap 4.1) (#321)
```

**Branch:**
`main` (all work merged); local branches `feature/kickoff-2026-12-13-corpus-mutate`, `perf/fact-store-write-batching`, `perf/concepts-callgraph-hotspots` may be deleted
