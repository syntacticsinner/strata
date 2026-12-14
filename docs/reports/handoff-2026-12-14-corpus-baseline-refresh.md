# Handoff — Corpus Baseline Refresh and 4.2/4.3 Perf Work

## Task Summary

**What was the task?**
Continue the three-round autonomous `work` kickoff on the Strata repo: Round 1 = roadmap 4.2 corpus measurement/baseline refresh; Round 2 = roadmap 4.4 AUDIT-SEC-001 depth guard (done earlier, PR #335 merged); Round 3 = roadmap 4.3 reliability + 4.2 scalability fixes. Cadence checkpoints: batch audit (done via /review pass) and end-of-session handoff/report.

**What did you accomplish?**
- Completed the full nine-entry corpus measurement with `--with-callgraph --with-dataflow --with-concepts` on the **release** binary; all `corpus/baselines/*.json` refreshed (vscode covers entities+dataflow only — see below).
- Landed the Round 3 reliability slice (entry-error propagation, `first_seed_error`, empty-evidence panic fix).
- Found and fixed four real scalability bugs the corpus exposed: dataflow const-env O(n²) fixpoint, serial `classify`, per-directory overlapping call-evidence project seeds, and repeated tree-sitter re-walks in JS/TS project call-graph resolution.
- Everything is committed and pushed on `perf/corpus-baseline-refresh`; **PR #336 is open and mergeable** (no CI checks configured on the repo).

**Status:**
- [x] Complete (with one documented partial: vscode callgraph/concepts metrics)

## What You Inspected

**Files examined:**
- `cli/src/corpus.rs` — `collect_metrics` stage order (scan → entities → callgraph → dataflow → concepts), `collect_callgraph` seed selection, `collect_concepts`
- `cli/src/concepts.rs` — `build_profiles_and_variants`, per-language `*_call_evidence` loaders, `load_concept_call_graphs`, `merge_call_evidence`
- `core/src/concepts.rs` — `classify`, `evaluate_lowered`, `LoweredProfile`, predicate evaluation
- `core/src/dataflow.rs` — `const_envs_seeded` sweep fixpoint
- `frontends/src/js_project.rs` — `ModuleProject::load`/`call_graph`/`resolve_exported`/`resolve_path`/`resolve_method`/`class_method`
- `frontends/src/js.rs`, `frontends/src/ts.rs` — `JsFile`/`TsFile` accessors
- `frontends/src/{python,go,c,cpp,java}_project.rs` — project file-discovery scope (recursive vs. link-cluster vs. import-closure)
- `corpus/manifest.toml`, `docs/development/implementation-roadmap.md`

**Areas investigated:**
- Why `corpus run` kept getting killed: JSON is emitted only at end-of-run, and the vscode entry's callgraph seed retains every TS file's tree+source — >5.5 GiB RSS, which OOM-crashed the 8 GiB dev host four times.
- ptrace/perf are blocked (`ptrace_scope=1`, `perf_event_paranoid=4`) — stage attribution required env-gated `STRATA_CORPUS_TRACE` eprintln instrumentation instead.

## What You Changed

**Files created:**
- `corpus/baselines/adversarial-sample.json` — new baseline (entry had none)
- This handoff — `docs/reports/handoff-2026-12-14-corpus-baseline-refresh.md`

**Files modified:**
- `core/src/dataflow.rs` — const-env fixpoint → worklist iteration + regression test
- `cli/src/corpus.rs` — `collect_metrics` → `Result`; parallel entities stage; parallel callgraph seed builds; `first_seed_error`; `STRATA_CORPUS_TRACE` stage/seed timing
- `cli/src/concepts.rs` — parallel per-language call-evidence seed loading; `top_level_seed_files` dedup for Python/JS/TS; trace timers; empty-member-list panic fix
- `core/src/concepts.rs` — `classify` parallelized (rayon `flat_map_iter`, order-preserving); `LoweredProfile` pre-lowercases calls/called_by/stages/depends_on/required_by; alternatives indexed by entity
- `core/Cargo.toml`, `Cargo.lock` — added `rayon = "1.10"` to strata-core
- `frontends/src/js_project.rs` — `export_cache` RefCell memoizing top-level `resolve_exported` results
- `frontends/src/js.rs`, `frontends/src/ts.rs` — `OnceCell` memoization for symbols/imports/local_imports/requires/exports/call_sites
- `corpus/baselines/*.json` (all nine) — refreshed metrics
- `corpus/manifest.toml` — vscode `known_limitations` notes the memory bound
- `docs/development/implementation-roadmap.md` — 4.2 status block

**Dependencies added:**
- `rayon` in `strata-core` (already a workspace dep of `strata-cli`)

## Resume State

**Current position:**
- Active task/increment: none — kickoff rounds complete; PR #336 open awaiting review/merge
- Exact next action: merge PR #336 (squash per repo convention), then pick next roadmap item
- Todo/done state: Round 1 (4.2 measurement) done-with-vscode-caveat; Round 2 (4.4) done/merged; Round 3 (4.3+4.2 fixes) done; cadence checkpoints done (audit via /review, this handoff)

**Durable state already written:**
- [x] Roadmap 4.2/4.3 status updated
- [x] This handoff
- [x] vscode memory limitation recorded in manifest + roadmap

**Compression safety:**
- [x] Current task checkpointed at a verifiable boundary (all work committed/pushed)
- [x] Next agent should reread `docs/development/implementation-roadmap.md` §4.2 and this handoff

## What Remains

**Unfinished work:**
- [ ] vscode callgraph/concepts metrics — blocked by host memory, not code correctness
- [ ] Merge PR #336

**Known issues:**
- vscode `corpus run --with-callgraph --with-concepts` exceeds ~8 GiB RAM: `ModuleProject::load` retains `source`+tree-sitter `Tree` for every file in a seed's subtree, and call-graph resolution retains per-file derived views. Watchdog-killed at 5.5 GiB RSS. A streaming/chunked project-load or on-disk fact pipeline is the real fix (multi-session effort).
- `corpus run` emits JSON only at end — any crash loses the whole run's progress. Per-entry `--only` runs (script pattern in `/tmp/corpus-entries7.sh`) are the workaround; consider per-entry incremental output as a 4.3 follow-up.
- Baselines were measured on the **release** binary; `runtime_ms`/`memory_bytes` are not comparable to earlier debug-binary baselines.

**Technical debt:**
- `JsFile`/`TsFile` `OnceCell` caches increase peak memory (retained derived Vecs) — traded for the CPU win; contributes to the vscode memory wall.
- `classify` still materializes all `Classification`s (with evidence strings) before returning; fine at current scale.

**Follow-up tasks:**
- [ ] Merge PR #336
- [ ] vscode full-coverage run on a bigger host, or implement bounded/streaming project loading (roadmap 4.2/4.3)
- [ ] Consider `corpus run` per-entry JSON emission for crash resilience
- [ ] Audit pass on the perf diff already done once via /review; a formal `docs/audits` entry may be warranted if cadence requires

## Where to Look

**For the next person working on this:**
- Start here: `docs/development/implementation-roadmap.md` §4.2 status block
- Key files: `cli/src/corpus.rs` (`collect_metrics`, `collect_callgraph`, `collect_concepts`), `cli/src/concepts.rs` (`build_profiles_and_variants`, `top_level_seed_files`), `core/src/concepts.rs` (`classify`, `LoweredProfile`), `frontends/src/js_project.rs` (`call_graph`, `resolve_exported`)
- Key functions: `top_level_seed_files`, `load_concept_call_graphs`, `ModuleProject::call_graph`, `resolve_exported`, `const_envs_seeded`, `classify`
- PR: https://github.com/syntacticsinner/strata/pull/336

**For understanding the context:**
- Background: roadmap §4.2 (corpus), §4.3 (reliability), §4.4 (security — done in PR #335)
- Process: `docs/development/agent-cadence.md`, `docs/development/agent-session-types.md`

## Verification Performed

**Tests run:**
```bash
cargo build --workspace --all-targets
cargo test --workspace          # all green (413 frontend + cli/core suites)
cargo clippy --workspace --all-targets -- -D warnings   # clean
cargo fmt --all -- --check      # clean
```

**Manual checks:**
- [x] Corpus run per entry on release binary — 8/9 `ok` with full metrics; vscode `ok` with entities+dataflow
- [x] `cluster.c` dataflow straggler: `constant-propagation` >90s → 0.76s; `branch-pruning` >90s → 1.53s
- [x] Baseline JSONs inspected — verdict distributions, callgraph edges, dataflow facts all populated

## What You Learned

**Surprises or discoveries:**
- The "slow corpus" was never one bug — it was a stack: O(n²) dataflow fixpoint → serial classify → per-dir overlapping project seeds → per-call tree re-walks. Each fix exposed the next layer.
- `ModuleProject`/`PythonProject`/`JavaProject` loaders scan seed dirs **recursively**, so per-dir seeds are massively overlapping; only Go (import-closure) and C/C++ (link cluster) are not subtree-scoped — dedup must not be applied to them.
- JS/TS `call_sites()`/`symbols()`/`exports()`/`imports()` re-walked the tree-sitter tree on *every call* — project resolution invoked them thousands of times per file.
- The dev host (8 GiB) cannot hold vscode's callgraph project in memory regardless of CPU fixes — this is a memory-architecture limitation, not a tuning problem.

**Things that didn't work:**
- Debug binary for corpus runs — ~3× slower and higher RSS; release is required for viable measurement.
- `pkill -f 'pattern'` inside a compound command — matched the invoking shell's own command line; kill by explicit PID instead.
- ptrace/perf sampling of the running corpus process — blocked by `ptrace_scope=1`/`perf_event_paranoid=4`; env-gated eprintln tracing was the workable alternative.

**Process improvements:**
- `corpus run` should emit per-entry results incrementally (or support `--only` natively in manifest order) — three crashes each lost hours of work before per-entry runs were adopted.
- Consider a memory watchdog or `systemd-run -p MemoryMax=` wrapper for corpus runs on small hosts.

## Uncertainty

**What you couldn't verify:**
- Whether vscode callgraph/concepts would complete given enough RAM/time — the straggler seed never finished even after the algorithmic fixes; only an upper bound (>5.5 GiB, >10 min debug) is known.
- Whether the top-level seed dedup changed concept classifications on axios/pytest — baselines were regenerated so current numbers are self-consistent, but no old-vs-new semantic diff was computed (old baselines lacked these metric sections entirely).
- PR #336 CI status — repo reports no checks; mergeability confirmed via `gh pr view`.

**Assumptions made:**
- Seed dedup for Python/JS/TS preserves file coverage (ancestor project subtree ⊇ descendant) — verified by reading each loader's discovery code; resolution *quality* may differ slightly in edge cases (e.g., Python module names are seed-dir-relative).
- `resolve_exported` memoization is semantics-preserving — only empty-`visited` (top-level) results are cached; recursive calls bypass it.

**Open questions:**
- Should the vscode manifest entry get a reduced `expected_capabilities` (drop `callgraph.ts`) to match the partial baseline?
- Is a streaming project-load architecture worth a decision record (4.2 follow-up)?

## Risks

**Risks introduced:**
- Concept call-evidence seed reduction changes `strata concepts`/`analyze` output on real JS/TS/Python repos (fewer resolution contexts) — low likelihood of user-visible regression, medium impact; documented in commit b1c3ada and roadmap.
- `OnceCell` caches raise peak RSS — already factored into the vscode limitation; other entries unaffected.
- Rayon's global pool in `strata-core` assumes the CLI-installed 256 MiB-stack pool; library consumers embedding `strata-core::concepts::classify` get default stacks — deep `evaluate_lowered` recursion is shallow, so risk is low.

**Existing risks this affects:**
- AUDIT-SEC-001 depth guard — the new parallel classify path uses the same `DepthGuard`-bounded evaluation; no new recursion introduced.

## Documentation Updates

**Documentation created:**
- This handoff

**Documentation updated:**
- `docs/development/implementation-roadmap.md` — 4.2 status block with fixes landed and vscode caveat
- `corpus/manifest.toml` — vscode `known_limitations` memory note

**Documentation that needs updating:**
- `docs/project-status.md` — may warrant a line noting corpus baselines refreshed through 2026-12-14 (check whether it tracks baseline currency)
- `docs/reports/` — a milestone report may be appropriate once PR #336 merges (the `report` skill covers this)

## Commits

**Commit messages:**
```
b92f2f1 chore(corpus): refresh baselines for all manifest entries
9ee841c perf(frontends): memoize JS/TS derived views per file
b60e198 perf(frontends): memoize JS/TS export resolution in call graphs
b1c3ada perf(concepts): seed call-evidence projects at top-level dirs only
2b9fe48 perf(concepts): add STRATA_CORPUS_TRACE sub-stage timing
6e94776 perf(concepts): parallelize classify profile evaluation with rayon
9b9f7a9 perf(concepts): precompute lowered call and stage evidence once per profile
6d3f5dc fix(concepts): skip empty call-evidence member lists gracefully
9059f8a perf(dataflow): iterate const-env fixpoint with a worklist
d96d601 perf(corpus): parallelize entities metrics and concept call-evidence seeds
a36fc1a perf(concepts): index classify alternatives by entity
58ba1ee fix(corpus): report first callgraph seed error in metrics
682486e fix(corpus): surface metric collection failures as entry errors
```

**Branch:**
`perf/corpus-baseline-refresh` (PR #336, open, mergeable)
