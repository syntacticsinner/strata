# Handoff — Roadmap 4.1 Perf Batches 9–10 Session (4.1 batch sequence complete)

## Task Summary

**What was the task?**
Continue the `/kickoff work large` session on roadmap 4.1 lossless performance batches: finish the deferred B7 analyze-side dataflow compute/store split, then B8 digest-skip incremental reruns — the last items in the perf plan's batch sequence.

**What did you accomplish?**
Implemented, verified lossless, documented, and merged two batches:

- **PR #331 (`28b4535`) — B7 dataflow compute/store split.** `cli::dataflow::run_analysis_inner` no longer touches `FactStore`: a `FactDestination` (`Collect`/`Sink`) gathers `(fact, variant)` pairs while output renders into a buffer. New `compute_file`/`compute_prepared`/`emit_file_computation` API; analyses within a file run under `par_iter` (ordered collect); `analyze --with-dataflow` computes files in `par_iter` chunks of 128 with serial per-file `transact` writes. `strata dataflow`/`eval` route through the same pipeline.
- **PR #332 (`a8ee16a`) — B8 digest-skip incremental.** `analyze --with-dataflow` hashes each file's dataflow inputs in `par_iter` (`cli::dataflow::file_digest`/`DigestContext`) and skips files whose digest matches the new `input_digests` fact-store table — no parse, analysis, delete, or insert for unchanged files. Warm ripgrep dataflow stage 30.06s → 0.003s; total analyze 45.3s → 18.1s.

Both PRs had green CI; post-merge CI on `main` verified green for #331 and was running at handoff time for #332.

**Status:**
- [x] Complete — roadmap 4.1's planned batch sequence (B1–B5, B7, B8) has landed; B6 remains re-scoped-open by design

### What You Inspected

**Files examined:**
- `cli/src/dataflow.rs` — `run_analysis_inner`'s sixteen fact-producing branches, `prepare`, `compute_file`/`emit_file_computation` (B7 split, then B8 digest additions)
- `cli/src/analyze.rs` — `run_dataflow` chunk loop → three-phase digest/compute/emit; `AnalyzeSummary`/`AnalyzeOptions`
- `cli/src/main.rs` — analyze `--json`/text summary output
- `core/src/fact_store.rs` — `init_schema`, `delete_for_source`/`delete_for_source_and_variant` variant semantics, `transact`
- `core/src/config.rs` — `ProjectConfig::discover`/`fingerprint`/`provenance_assumption`, `fnv1a64`
- `core/src/cache.rs` — `ContentCache`, `Fnv1a`, `tree_key` memoization
- `cli/src/eval.rs` — `run_many` caller (throwaway per-file DBs)

**Areas investigated:**
- Digest correctness audit: `run_analysis_inner` is pure over `Prepared` — every input enumerated (content, ext, compile defines + db path, config provenance, variant, profile, entity base, cache dir, analysis set, crate version)
- `delete_for_source` is variant-agnostic and producer-scoped → digest key is `(scope, source)` with variant folded into the digest value; non-analyze emit paths must invalidate
- `use-def-chains` `MAX_DERIVED_FROM` truncation nondeterminism — pre-existing (baseline binary differs from itself on pytest); fixed during B7 by ordering `uses` deterministically

### What You Changed

**Files modified (PR #331):**
- `cli/src/dataflow.rs` — compute/store split (+745/−350 restructure)
- `cli/src/analyze.rs` — `run_dataflow` parallel compute
- `docs/development/implementation-roadmap.md`, `docs/planning/performance-and-efficiency.md`, `docs/project-status.md` — ninth-batch entries

**Files modified (PR #332):**
- `core/src/fact_store.rs` — `input_digests` table + `input_digests`/`put_input_digest`/`delete_input_digest` + roundtrip test
- `core/src/config.rs` — `fnv1a64` made `pub` for CLI digest components
- `cli/src/dataflow.rs` — `ANALYZE_DIGEST_SCOPE`, `DigestContext`, `FileDigest`, `file_digest`, `config_provenance` memo; `emit_file_computation` invalidates the digest row on every store-backed emit
- `cli/src/analyze.rs` — `run_dataflow` three-phase (parallel digest → serial partition → parallel compute/serial emit + digest record on full success); `dataflow_skipped` summary field
- `cli/src/main.rs` — `dataflow_skipped` in `--json` + text output
- `cli/tests/integration.rs` — `analyze_dataflow_digest_skip_rerun`
- Same three docs — tenth-batch entries

**Files created:**
- `docs/reports/handoff-2026-12-13-perf-batches-9-10.md` — this handoff

**Dependencies added:** none.

### Resume State

**Current position:**
- Active task/increment: none — both batches merged; roadmap 4.1 batch sequence complete
- Exact next action: roadmap 4.1 has no remaining planned batches. Open follow-ups recorded in perf-plan §7 / roadmap §4.1: B6 analysis session (re-scoped — only if a measured consumer needs it), unsupported-language cache-key skip (large non-source files still read + hashed for cache keys before frontend returns `None`), and digest-skip extension to the other `analyze` passes (entities ~11s and concepts ~6.9s now dominate warm ripgrep analyze)
- Todo/done state: all planned 4.1 batches done

**Durable state already written:**
- [x] Roadmap/status/perf-plan docs updated through batch 10
- [x] Session notes/handoff updated (this file)
- [x] Deferrals recorded: B6 re-scoped, other-pass digest-skip, unsupported-language cache-key skip

**Compression safety:**
- [x] Current task checkpointed at verifiable boundary (clean `main` at `a8ee16a`)
- [x] No in-progress task spans compression

### What Remains

**Unfinished work:**
- [ ] B6 `ParsedFile` analysis session — deliberately re-scoped open; only worth it if a measured consumer still needs shared parses (post-cache warm runs are write/compute-bound, not parse-bound)
- [ ] Digest-skip for entities/concepts/callgraph/versions/deps passes — each needs its own per-fact-family input audit (the §6 risk called out for B8); dataflow was the dominant cost and is done
- [ ] Unsupported-language cache-key skip — non-source files are read + content-hashed for cache keys before the frontend declines them

**Known issues:**
- `.strata/facts.db` inside `target/corpus-checkouts/ripgrep` is generated benchmark pollution — exclude from profiling
- `use-def-chains` `derived_from` truncation ordering was made deterministic in B7; pytest still shows run-to-run diffs on the *baseline* binary for other reasons — always A/B against same-binary reruns when claiming byte-identity
- Warm-run config warnings: skipped files no longer re-print `strata.toml` warnings (discovery happens in the digest phase, quietly); missed files still warn via `compute_file` — intentional noise reduction, noted for reviewers

**Follow-up tasks:**
- [ ] Pick next roadmap item outside 4.1 (4.2 corpus / 4.3 reliability / 4.4 security hardening are the remaining §4 rows)

### Where to Look

**For the next person working on this:**
- Start here: `docs/planning/performance-and-efficiency.md` §7 landed-status entries (batches 1–10 tell the whole story)
- Digest machinery: `cli/src/dataflow.rs` (`DigestContext`, `file_digest`, `ANALYZE_DIGEST_SCOPE`), `core/src/fact_store.rs` (`input_digests` table)
- Parallelism contract: `docs/decisions/rayon-parallelism.md` — pure compute in `par_iter` ordered collect → serial deterministic writes
- Extending digest-skip: mirror `file_digest`'s input audit per pass; `emit_file_computation`'s invalidation is the pattern to replicate (any store-backed rewrite must drop the scope's digest row)

**For understanding the context:**
- Prior handoffs: `docs/reports/handoff-2026-12-13-perf-batches-4-6.md`, `handoff-2026-12-13-perf-batches-7-8.md`
- PRs: #328 (callgraph+concepts parallelism), #329 (corpus dataflow parallelism), #330 (prior handoff), #331 (B7 analyze split), #332 (B8 digest-skip)

### Verification Performed

**Tests run:**
```bash
cargo fmt --check
cargo build --workspace
cargo test --workspace        # all green incl. new input_digests + digest_skip tests
cargo clippy --workspace --all-targets -- -D warnings
```

**Results:**
- All tests passed; CI green on PRs #331/#332 and post-merge `main` (#331 confirmed; #332 running at handoff)

**Manual checks:**
- [x] B7 lossless A/B — ripgrep `analyze --with-dataflow` fact store identical excl. `created_at` (114,581 rows); pytest identical modulo pre-existing nondeterminism
- [x] B8 lossless A/B — warm digest-skip fact-store *set* identical to fresh cold run (112,666 unique rows excl. `id`/`created_at`, 0 diffs)
- [x] B8 skip accounting — warm run: 0 runs / 1785 skipped / 0 failures; one-file `strata dataflow` rewrite → next analyze 17 runs / 1768 skipped (exactly that file recomputed)
- [x] Perf — warm ripgrep dataflow stage 30.06s → 0.003s; total analyze 45.3s → 18.1s (debug build)

### What You Learned

**Surprises or discoveries:**
- `delete_for_source` clears *all* variants for a producer+source — the digest key must not carry a variant column; folding variant into the digest value is the correct granularity
- Any store-backed fact rewrite outside the digest-tracked run must invalidate the digest row — solved by putting `delete_input_digest` inside `emit_file_computation` itself so every present and future caller is covered
- `ProjectConfig::provenance_assumption()` (project + global path/fingerprint strings) is a complete, cheap fingerprint of everything config can contribute to facts — no need to serialize the whole struct
- Warm analyze is now bound by entities (~11s) and concepts (~6.9s) on ripgrep — the next perf frontier if 4.1-style work continues

**Things that didn't work:**
- Nothing blocked; the B7 refactor was large but the `entities::compute_file_entities`/`FileComputation` pattern mapped cleanly onto `dataflow`

### Uncertainty

**What you couldn't verify:**
- Post-merge CI for #332 was still running when this handoff was written (PR CI was green; #331's post-merge run confirmed the pattern)
- Digest-skip on C/C++ repos (compile-command `find_for_file` per file is the main residual cost) — ripgrep A/B was Rust-only; correctness is covered by design but no corpus measurement yet
- Behavior under `--cache` interplay: cache hits change only parse diagnostics (documented limitation); digest treats `cache_dir` as an input so switching cache modes invalidates correctly, but hit/miss divergence within one cache dir is inherited from the pre-existing cache contract
