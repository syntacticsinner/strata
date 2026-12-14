# Handoff — 2026-12-14 — Next Round (large kickoff, rounds 1–3)

## Task Summary

**What was the task?**
Continue the interrupted `large` `work` kickoff on Strata
(`docs/development/agent-session-types.md` → `agent-kickoff-prompt.md`):
select phase-chunk batches per round, verify, commit, PR at boundaries,
run until a real stop condition.

**What did you accomplish?**
Three rounds landed on branch `feat/next-round`, open as
[PR #337](https://github.com/syntacticsinner/strata/pull/337) (CI green
at time of writing):

1. **Round 1 — roadmap 4.3 corpus-run resilience** (`792b34a`):
   `corpus run` text mode streams per-entry lines
   (`run_with_progress`/`format_entry_line`); `--results-dir` writes
   atomic per-entry `EntryRun` JSON as each finishes; `--baselines`
   writes moved inside the run loop; `--max-rss-mb` reports remaining
   entries `skipped` (fails exit status) once peak RSS (VmHWM) exceeds
   the limit.
2. **Round 2 — capability X11 first slice + null-vs-undefined**
   (`187a4f4`): `maybe_null_analysis`, the eighteenth CFG analysis —
   may-lattice over null-ish literals reporting join-discarded
   maybe-null uses as `null_use` facts under
   `analysis="maybe-null-analysis"` (disjoint from `null-analysis` via
   parallel must-env exclusion). `ConstValue::Undefined` distinguishes
   JS/TS `undefined`; `is_nullish()` shared predicate;
   `CACHE_FORMAT_VERSION` 2→3. Decision:
   `docs/decisions/maybe-null-analysis.md`.
3. **Round 3 — M1/Q3 findings pagination** (`833ebee`):
   `strata findings` list `--limit N`/`--cursor N` offset pagination
   over the sorted finding set with `page.*` envelope metadata;
   rejected on non-list modes.

**Status:**
- [x] Complete (three rounds; session paused at a clean boundary —
  all work committed and pushed)

## What You Inspected

**Files examined:**
- `docs/development/implementation-roadmap.md` — phase status; picked
  4.3 remainder, X11, M1/Q3 as batches
- `docs/planning/capability-extensions.md` — X-item statuses; X11 was
  Proposed → now Implemented (first slice)
- `docs/planning/mid-term-phase-3-4.md`, `near-term-phase-2.md` —
  M1/Q3 contract, G1 pagination gaps
- `core/src/dataflow.rs` — `null_analysis` structure (must-lattice,
  intersection joins, universe boundary) reused for maybe-null
- `core/src/fact_store.rs`, `core/src/passes.rs`, `core/src/profiles.rs`
  — fact variants, pass registry (auto-covered via `ANALYSES` +
  explicit `dataflow_pass` entry added), editor profile subset
  (maybe-null intentionally excluded)
- `cli/src/corpus.rs`, `cli/src/main.rs`, `cli/src/findings.rs` —
  runner/report/envelope plumbing
- `core/src/cache.rs` — `CACHE_FORMAT_VERSION` salt mechanism

**Documentation read:**
- `docs/development/agent-session-types.md`, `agent-kickoff-prompt.md`,
  `agent-cadence.md` (prior session; procedure followed)
- `docs/decisions/corpus-manifest.md`, `plugin-payload-catalog.md`,
  `uninitialized-use-analysis.md` (decision format)

**Areas investigated:**
- Open audit findings — AUDIT-CLI-003/004 are Resolved per
  `findings-index.md`; only AUDIT-ARCH-001 (design question) and
  wontfix AUDIT-DF-001 remain open
- vscode corpus OOM — confirmed memory-bound; `--max-rss-mb` is the
  in-repo mitigation

## What You Changed

**Files created:**
- `docs/decisions/maybe-null-analysis.md` — X11 decision record
- `docs/reports/handoff-2026-12-14-next-round.md` — this file

**Files modified:**
- `cli/src/corpus.rs` — `RunOptions` (+`results_dir`, `max_rss_mb`),
  `run_with_progress`, `finish_entry`/`write_entry_result`/
  `skipped_run`/`format_entry_line`, per-entry baseline writes, RSS
  guard, 3 new tests
- `cli/src/main.rs` — `--results-dir`/`--max-rss-mb` corpus flags,
  streamed text output, skipped-aware exit code, `--limit`/`--cursor`
  findings flags, usage text
- `cli/src/dataflow.rs` — `maybe-null-analysis` arm (shared with
  null-analysis), import
- `cli/src/findings.rs` — `limit`/`cursor` options, list pagination,
  mode validation, `PageInfo` envelope, 1 new test
- `core/src/dataflow.rs` — `ConstValue::Undefined` + `is_nullish()`,
  `null_must_envs`/`null_cfg_shape` extraction, `maybe_null_envs`/
  `maybe_null_analysis`, ANALYSES + NullUse docs, 5 new tests
- `core/src/passes.rs` — `dataflow.maybe-null-analysis` pass entry
- `core/src/cache.rs` — `CACHE_FORMAT_VERSION` "2"→"3"
- `frontends/src/js/cfg.rs` — `undefined`→`Undefined`, `null`→`Null`,
  test update
- Docs: `implementation-roadmap.md` (4.3 status, 2.2 eighteen
  analyses, maybe-null bullet, Last updated), `project-status.md`
  (3 changelog entries + date), `analysis-engines.md`,
  `detection-capabilities.md`, `decisions/README.md`,
  `capability-extensions.md` (X11 row), `corpus-manifest.md`,
  `near-term-phase-2.md` (pagination note)

**Dependencies added:** none.

## Resume State

**Current position:**
- Active task/increment: none — all three rounds committed (`792b34a`,
  `187a4f4`, `833ebee`) and pushed; PR #337 open, CI green
- Exact next action: select Round 4 batch per `large` effort and
  continue the kickoff loop (see candidates below)
- Todo/done state: rounds 1–3 done; cadence handoff written; batch
  audit deferred (see Deferrals)

**Durable state already written:**
- [x] Roadmap/status docs updated through rounds 1–3
- [x] This handoff saved to `docs/reports/`
- [x] Deferrals recorded below

**Compression safety:**
- [x] Current task is checkpointed at a verifiable boundary (clean
  tree, pushed branch, green PR)
- [x] No in-progress task is expected to span context compression
- [x] Next agent should reread this handoff + `git log main..HEAD`
  before continuing

## What Remains

**Unfinished work:**
- [ ] Round 4+ batch selection — kickoff loop continues until a real
  stop condition (scope exhausted / blocked / runtime cannot continue)

**Round 4+ candidates (unverified priority order):**
- X9 error/exception-flow CFG edges for non-Rust languages (Rust `?`
  done via `rust-try-cfg-edges` decision) — per-language modeling doc
  + one lowering is the proposed cheapest probe
- X10 loop induction-variable → trip-count inference (`for i in 0..n`
  interval upgrade on Rust) — hard soundness-wise; scope carefully
- Cursor/keyset pagination for other list commands (`entities`,
  `symbols`, `diagnostics`, `versions`, `deps` — survey which lack
  bounds; `findings` done this session)
- Plugin protocol v2 persistent/streaming (2.5 "Remaining") — bigger
  design surface, needs care re: trust model
- 2.3 storage remainder: finer-grained invalidation scopes, indexes
  for remaining fact families, materialized graph projections (E-gap)
- `strata coverage` command (diagnostics-model "future" query)
- vscode corpus full callgraph/concepts coverage — needs streaming/
  bounded project-load design; do NOT rerun full vscode corpus on the
  8 GB host (OOM risk; `--max-rss-mb` now mitigates but won't complete
  the entry)
- `corpus run --resume`/skip-fresh-results (builds on `--results-dir`)

**Known issues:**
- `maybe_null_analysis` kills maybe-nullness on unmodeled RHS —
  `x = f()` where `f` may return null is a documented miss (X12
  territory); do not "fix" by seeding all `value: None` defs (finding
  flood — rejected in the decision record)
- `CACHE_FORMAT_VERSION` bump invalidates all content caches once —
  expected, warm reruns re-lower
- Host has ~8 GB RAM; avoid memory-heavy corpus/analyze runs without
  `--max-rss-mb` or scoped `--only`

**Technical debt:**
- Batch change-level audit for this branch's 3 commits is deferred —
  cadence trigger (3–5 items) reached; run `/audit` or record deferral
  next session
- `run_text_modes` request JSON doesn't include `limit`/`cursor` in
  `strata findings` envelope request params (minor normalization gap)

**Follow-up tasks:**
- [ ] Merge PR #337 when CI green (squash per repo convention;
  conventional title already set)
- [ ] Next kickoff round per candidates above
- [ ] Consider `--max-rss-mb` default or docs note for corpus runs on
  small hosts

## Where to Look

**For the next person working on this:**
- Start here: this handoff, then `git log main..feat/next-round`
- Key files: `cli/src/corpus.rs` (`run_inner`/`finish_entry`),
  `core/src/dataflow.rs` (`maybe_null_analysis` ~line 3440,
  `null_must_envs`), `cli/src/findings.rs` (`run_text_modes` list
  branch ~line 850)
- Key functions/modules: `corpus::run_with_progress`,
  `dataflow::maybe_null_analysis`, `findings::run_text_modes`
- Related decisions: `docs/decisions/maybe-null-analysis.md`,
  `corpus-manifest.md`, `plugin-payload-catalog.md`
- Related research: `docs/planning/capability-extensions.md` (X9/X10/
  X12 next depth items), `mid-term-phase-3-4.md` (M1 remainder, M2 LSP)

**For understanding the context:**
- Background: `docs/development/implementation-roadmap.md` §2.2/§4.3,
  prior handoff `docs/reports/handoff-2026-12-14-corpus-baseline-refresh.md`
- Architecture: `docs/architecture/analysis-engines.md`
- Prior work: PRs #335 (AUDIT-SEC-001), #336 (corpus perf/reliability)

## Verification Performed

**Tests run:**
```bash
cargo test -p strata-cli corpus::        # 11 passed (3 new)
cargo test -p strata-cli findings::      # 8 passed (1 new)
cargo test -p strata-core dataflow::tests::  # 110 passed (5 new)
cargo test -p strata-frontends           # 413 passed
cargo clippy -p strata-core -p strata-frontends -p strata-cli --all-targets
cargo fmt -p strata-cli (and core/frontends earlier)
```

**Results:**
- All green; end-to-end smoke: `strata dataflow /tmp/mn.py
  --analysis maybe-null-analysis` reports the join-discarded use;
  `null-analysis` on the same file reports 0 (disjointness verified);
  definite-null case still reported by `null-analysis` only.
- `corpus run --results-dir --max-rss-mb 0` smoke on c-sample fixture
  emitted streamed line + `<slug>.json` result.
- CI on PR #337: build/test/clippy/fmt, cargo deny, unused deps,
  conventional-title — all COMPLETED green at last check.

**Not verified:**
- Full `cargo test` workspace run this session (per-crate suites ran;
  `/verify` equivalent was run piecemeal — run full suite before merge
  if not already covered by CI, which it is)
- Real-corpus `--max-rss-mb` abort path on vscode (unit-tested only;
  intentionally not rerun on this host)
