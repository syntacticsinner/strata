# Handoff — Roadmap 4.1 Perf Batches 7–8 Session

## Task Summary

**What was the task?**
Continue an interrupted `/kickoff work large` session on roadmap 4.1 lossless performance batches: check what the interrupted agent missed after its post-#327 squash merge, then continue the batch program.

**What did you accomplish?**
Resumed the leftover callgraph/concepts parallelism diff (batch 7), verified it lossless, documented it, and merged it as PR #328 (`eaf024c`). Then implemented and merged a new batch 8 — parallel corpus dataflow metrics — as PR #329 (`41553d8`). Both PRs had green CI and green post-merge CI on `main`.

**Status:**
- [x] Complete

### What You Inspected

**Files examined:**
- `cli/src/analyze.rs` — `run_callgraph` parallel seed processing with ordered collect + serial fact writes
- `cli/src/corpus.rs` — `collect_callgraph` and new `collect_dataflow`/`collect_file_dataflow`
- `cli/src/concepts.rs` — `compute_file_profiles`, `build_profiles_and_variants`, `entity_variants` parallelism
- `cli/src/dataflow.rs` — fact-producing branches inside `run_analysis_inner` (the deferred analyze-side split)
- `corpus/manifest.toml` — 9 enabled entries + adversarial fixture; ripgrep has warm cache
- `docs/development/implementation-roadmap.md`, `docs/planning/performance-and-efficiency.md`, `docs/project-status.md`

**Areas investigated:**
- Corpus dataflow stage profile — parse/CFG + all 12 `dataflow::*` analyses per file were the dominant warm-ripgrep cost (~7.7s of ~18.2s)
- `FactStore` is `!Sync`; parallelism contract is pure compute in `rayon::par_iter` with ordered collect, then serial deterministic writes/merge

### What You Changed

**Files modified (batch 7, PR #328):**
- `cli/src/analyze.rs`, `cli/src/corpus.rs`, `cli/src/concepts.rs` — callgraph seed par_iter, concepts profile/variant par_iter; all temporary `DEBUG`/`PROFILE` eprintln instrumentation removed before commit
- `docs/development/implementation-roadmap.md`, `docs/planning/performance-and-efficiency.md`, `docs/project-status.md` — seventh-batch entries

**Files modified (batch 8, PR #329):**
- `cli/src/corpus.rs` — `collect_dataflow` refactored: per-file `collect_file_dataflow` runs `cached_cfg_graphs` + all 12 dataflow analyses via `par_iter` indexed collect; serial merge preserves determinism
- Same three docs — eighth-batch entries

**Files created:**
- `docs/reports/handoff-2026-12-13-perf-batches-7-8.md` — this handoff

**Dependencies added:** none (rayon already a cli dep).

### Resume State

**Current position:**
- Active task/increment: none — both batches merged and post-merge CI green
- Exact next action: pick the next roadmap 4.1 item — the analyze-side dataflow compute/store split in `cli/src/dataflow.rs` (`run_analysis_inner`'s 16 fact-producing branches), deliberately left open as too large for batch 8; B8 digest-skip is the last remaining item after that
- Todo/done state: batches through #329 done; analyze-side dataflow split and digest-skip open

**Durable state already written:**
- [x] Roadmap/status docs updated through batch 8
- [x] Session notes/handoff updated (this file)
- [x] Deferrals/blockers recorded in perf-plan §7 and roadmap §4.1 notes

**Compression safety:**
- [x] Current task is checkpointed at a verifiable boundary (clean `main` at `41553d8`, all CI green)
- [x] No in-progress task is expected to span context compression
- [x] Next agent should reread `cli/src/dataflow.rs` `run_analysis_inner` and `docs/planning/performance-and-efficiency.md` §7 before continuing

### What Remains

**Unfinished work:**
- [ ] Analyze-side dataflow compute/store split — `run_analysis_inner` computes and writes facts interleaved across 16 branches; needs the same compute-in-parallel / serial-write split that batch 8 applied to corpus. Large refactor; was explicitly deferred.
- [ ] B8 digest-skip — last remaining roadmap 4.1 item per the perf plan.

**Known issues:**
- `.strata/facts.db` inside `target/corpus-checkouts/ripgrep` is an untracked generated file that pollutes profiling (a PROFILE line showed ~4.65s read). Benchmarks should use clean checkouts or exclude it.

**Follow-up tasks:**
- [ ] Continue roadmap 4.1 batch program (analyze-side dataflow split, then digest-skip)
- [ ] Stray `./--help/` directory — checked during this session; no longer present (resolved)

### Where to Look

**For the next person working on this:**
- Start here: `cli/src/dataflow.rs` — `run_analysis_inner` fact-producing branches
- Key files: `cli/src/analyze.rs` (`run_callgraph` pattern to mirror), `cli/src/corpus.rs` (`collect_file_dataflow` as the working parallel-collect reference)
- Parallelism contract: pure compute in `par_iter` ordered collect → serial deterministic writes/merge; `FactStore` is `!Sync`
- Related docs: `docs/planning/performance-and-efficiency.md` §7, `docs/development/implementation-roadmap.md` §4.1

**For understanding the context:**
- Prior handoff: `docs/reports/handoff-2026-12-13-perf-batches-4-6.md`
- PRs: #327 (tree_key memoization), #328 (callgraph+concepts parallelism), #329 (corpus dataflow parallelism)

### Verification Performed

**Tests run:**
```bash
cargo fmt --check
cargo build --workspace
cargo test --workspace
cargo clippy --workspace -- -D warnings
cargo machete  # via CI "unused dependencies"
```

**Results:**
- All tests passed (workspace suite, 400+ cli tests)
- Build, clippy, fmt clean; CI green on both PRs and post-merge `main` runs

**Manual checks:**
- [x] Lossless A/B on ripgrep corpus — batch 7: 56,954 fact rows ordered-identical excluding `created_at`; metrics identical (7966 edges, 71492 facts, 3251 classifications, 3767 profiles)
- [x] Lossless A/B batch 8 — corpus dataflow metrics identical (71492 facts, 3341 graphs); warm ripgrep dataflow stage 7661ms → 4367ms, total corpus 18243ms → 15190ms
- [x] Warm ripgrep corpus baseline vs current: 18.75s → 18.26s; fmt entry warm 3.50s → 2.95s

### What You Learned

**Surprises or discoveries:**
- Corpus dataflow was the dominant warm-ripgrep cost — parallelizing it cut the stage ~43% and total corpus time ~17%
- The generated `.strata/facts.db` inside the ripgrep checkout dominates read profiling; exclude it from benchmarks
- `gh pr checks --watch` reported "no checks" immediately after PR creation; `gh pr view --json statusCheckRollup` and `gh run watch <run-id>` worked reliably

**Things that didn't work:**
- Full analyze-side compute/store split was assessed as too large for a single batch — deferred rather than rushed

### Uncertainty

**What you couldn't verify:**
- Cold-cache corpus timing for batch 8 was not separately benchmarked (warm-cache A/B only)
- Whether the analyze-side split yields comparable gains — depends on how much of `analyze` time is dataflow compute vs. fact-store writes

**Assumptions made:**
- Ordered `par_iter` collect + serial merge is sufficient for determinism — validated by byte-identical fact-store comparison on ripgrep

### Risks

**Risks introduced:**
- Parallel dataflow increases peak memory per file batch — bounded by rayon's default thread pool; low likelihood, low impact

### Documentation Updates

**Documentation updated:**
- `docs/development/implementation-roadmap.md` — §4.1 changelog + batch notes for batches 7–8
- `docs/planning/performance-and-efficiency.md` — §7 landed-status entries
- `docs/project-status.md` — perf batch status

### Commits

**Commit messages:**
```
eaf024c - perf: parallelize callgraph seeds and concepts profiles (roadmap 4.1) (#328)
41553d8 - perf: parallelize corpus dataflow metrics (roadmap 4.1) (#329)
```

**Branch:**
`main` (both landed via squash-merge PRs)
