# Handoff — Night Session Batch 4 (2026-12-12)

## Task Summary

**What was the task?**
Autonomous `work`/`night` session on the Strata roadmap: select a coherent Phase 2 batch, implement it, verify, run the cadence audit, and land it via PR.

**What did you accomplish?**
Completed and merged batch 4 (PR #260, squash `b739ec0`) with three increments:

1. **2D/D4 first interprocedural slice** — `core::dataflow::interprocedural_summaries` computes context-insensitive parameter/return constant summaries over a file's `FunctionGraph` set (`SummaryCell` {unknown, const, overdefined, unit}; call-site evidence joined across resolved callees with exact-label then unique-leaf resolution; ambiguous callees contribute to nothing; unresolved/ambiguous counts reported). Returns evaluate under parameter-constant seeds via `const_envs_seeded`. Persisted as `function_summary` facts; new `dataflow.interprocedural-summaries` pass (`Precision::InterproceduralFlow`, `PassScope::File`) and `strata dataflow --analysis interprocedural-summaries` arm with text/JSON/`--db` parity. Rust-only today.
2. **2H/H4 corpus baseline regression deltas** — `CorpusBaseline::delta_vs` + `EntryRun.baseline_delta`: `strata corpus run --baselines` now consumes the previously dead `previous_baseline` load and reports per-metric `current - previous` diffs (`vs-base:` suffix in text, serialized in `--json`).
3. **AUDIT-STORE-002 resolved** — `FactStore::reachable_build_page` replaces `cli::buildmodel::reachable_build`: build-graph traversal is now a SQL `WITH RECURSIVE` CTE over `json_extract(data,'$.from'/'$.to')` with `name`-column seed resolution — no edge/target rows materialize in Rust, and `reach --build` paginates in SQL like call-graph reach.

**Status:**
- [x] Complete

## What You Inspected

**Files examined:**
- `core/src/dataflow.rs` — `ConstLat`/`const_envs`/`const_transfer`/`Expr::eval` substrate reused for seeded return evaluation; `CallRecord`/`ReturnValue`/`params`/`qualifier` fields confirmed Rust-only
- `core/src/fact_store.rs` — `Fact` enum + `insert_with_variant`/`deserialize_fact`/`index_columns` dispatch sites; `reachable_page` recursive-CTE pattern mirrored for `reachable_build_page`
- `core/src/passes.rs` — pass registry contract; added `Precision::InterproceduralFlow`
- `core/src/corpus.rs` — `CorpusBaseline` schema (seven optional metrics)
- `cli/src/dataflow.rs` — per-analysis dispatch arms; added file-scope summaries arm
- `cli/src/corpus.rs`, `cli/src/main.rs` — baseline load/write loop, corpus-run text/JSON rendering, `reach --build` call site
- `cli/src/buildmodel.rs` — removed unbounded `reachable_build`/`edge_endpoints`
- `docs/planning/near-term-phase-2.md`, `docs/project-status.md` — D4/H4 scope and status claims

**Areas investigated:**
- Whether other frontends populate interprocedural evidence — none do (`params`/`calls`/`returns` are Rust-lowering-only); documented as a stated assumption
- Whether `build_edge` endpoints could use indexed columns — they cannot without a schema migration; `json_extract` CTE chosen instead (escalation path noted in audit)

## What You Changed

**Files created:**
- `docs/audits/2026-12-12-night-session-4-batch-audit.md` — scoped batch audit (result: pass with follow-ups)
- `docs/reports/handoff-2026-12-12-night-session-4-batch.md` — this file

**Files modified:**
- `core/src/dataflow.rs` — summaries engine (~340 lines) + `const_envs_seeded` + 6 unit tests
- `core/src/fact_store.rs` — `Fact::FunctionSummary` variant + arms + round-trip test; `reachable_build`/`reachable_build_page` + traversal/pagination test
- `core/src/passes.rs` — `Precision::InterproceduralFlow`, `dataflow.interprocedural-summaries` entry, relaxed registry test
- `core/src/corpus.rs` — `BaselineDelta`, `CorpusBaseline::delta_vs`, delta test
- `cli/src/dataflow.rs` — `interprocedural-summaries` dispatch arm
- `cli/src/corpus.rs` — `EntryRun.baseline_delta`, delta computation, `format_baseline_delta`, second-run test
- `cli/src/buildmodel.rs` — removed `reachable_build`/`edge_endpoints` + stale imports/test
- `cli/src/main.rs` — `reach --build` → `reachable_build_page`; corpus `vs-base:` output
- `docs/audits/findings-index.md` — STORE-002 resolved; DF-001/DF-002 open; stats updated
- `docs/project-status.md`, `docs/planning/near-term-phase-2.md`, `docs/development/implementation-roadmap.md`, `docs/architecture/analysis-engines.md`, `docs/architecture/storage-and-query.md` — status/planning/architecture updates (analysis count 13→14)

**Dependencies added:** none

## What Remains

**Unfinished work:**
- [ ] `docs/repository-map.md` changelog entry for this batch — **deliberately skipped**: the file carries unrelated uncommitted changes from another session (`.devin` guardrails rework + `docs/development/agent-*.md` "repeated rounds" rewrite, all still dirty in the working tree). Add the 2026-12-12 entry when those land or on a clean tree.
- [ ] Foreign uncommitted changes still in tree: `.devin/config.json`, `.devin/hooks/block_destructive.py`, `.devin/skills/kickoff/SKILL.md`, `.devin/hooks/__pycache__/` (untracked), `docs/development/agent-{cadence,kickoff-prompt,session-types,skills}.md`, `docs/repository-map.md` — not part of this batch; left untouched.

**Known issues (open audit findings):**
- AUDIT-DF-001 — `return_summary` name-keyed `ConstLat` envs could over-claim `Const` if a local shadows a parameter name; narrow trigger, acceptable under the documented name-identity assumption.
- AUDIT-DF-002 — summaries CLI arm clones every `FunctionGraph` per invocation; per-file scope bounds the cost.

**Follow-up tasks:**
- [ ] Extend `params`/`CallRecord`/`ReturnValue` population to other frontends (Python/Go/C/JS/TS/Java/C++) to widen summary coverage — the engine and fact plumbing are frontend-agnostic.
- [ ] Cross-file/corpus-scope summaries — current scope is one file's graph set; calls outside it count as `unresolved_calls`.
- [ ] Consider indexing `build_edge` `from`/`to` via generated columns if corpus baselines show large edge counts (the `json_extract` CTE scans edge rows per recursion level).
- [ ] Add cache counters/concept metrics to the `CorpusBaseline` schema if they should participate in regression deltas.

## Where to Look

**For the next person working on this:**
- Start here: `core/src/dataflow.rs` — `interprocedural_summaries` (~line 3035) and the `SummaryCell`/`InterproceduralSummary` types (~line 2820)
- Key files: `core/src/fact_store.rs` (`Fact::FunctionSummary`, `reachable_build_page`), `cli/src/dataflow.rs` (summaries arm), `cli/src/corpus.rs` (`baseline_delta`), `core/src/passes.rs` (`dataflow.interprocedural-summaries`)
- Batch audit: `docs/audits/2026-12-12-night-session-4-batch-audit.md`

**For understanding the context:**
- Planning: `docs/planning/near-term-phase-2.md` §D4/§H4 (landed-slice notes added)
- Status: `docs/project-status.md` (data-flow bullet + changelog entry)
- Prior audits: `docs/audits/findings-index.md` (STORE-002 resolution trail)

## Verification Performed

**Tests run:**
```bash
cargo build --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

**Results:**
- All tests passed (436 core + workspace suites green)
- Build succeeded; clippy clean; fmt clean
- CI green on PR #260 (build/test/clippy/fmt, cargo deny, conventional title, unused deps)

**Manual checks:**
- [x] `strata dataflow /tmp/demo.rs --analysis interprocedural-summaries` — `inc(41)` → param `x = const 41`, returns `const 42`; `double(21)`/`double(7)` → overdefined; `--db` persists `function_summary` rows queryable by `function` column
- [x] `strata corpus run --baselines` twice on c-sample fixture — second run reports `vs-base:` deltas
- [x] `reachable_build_page` unit test covers forward/reverse/depth-bound/name-seed/unknown/pagination

## What You Learned

**Surprises or discoveries:**
- `core::summaries::FunctionSummary` already existed (syntax-directed digest) — the new type was renamed `InterproceduralSummary` to avoid collision.
- The `name` index column already covers `build_target` facts, so seed resolution needed no schema change; only edge endpoints required `json_extract`.

**Things that didn't work:**
- Nothing blocked; the engine substrate (`const_envs`, `const_transfer`, `Expr::eval`) fit the seeded-evaluation design without modification beyond visibility.

**Process improvements:**
- Foreign uncommitted changes in the tree complicated doc updates (repository-map changelog deferred); sessions may want a pre-flight `git status` hygiene note in the kickoff doc.

## Uncertainty

**What you couldn't verify:**
- `json_extract` CTE performance on a large real `build_edge` set — synthetic test only; monitor via corpus baselines.
- Summary behavior on shadowed parameter names (AUDIT-DF-001) — mechanism clear, trigger unexercised.

**Assumptions made:**
- File-local summary scope is the intended first slice (documented in `assumptions` and pass limitations).
- Variant-agnostic summary facts tagged with base `--variant` only (per-graph variants merged by design).

## Risks

**Risks introduced:**
- `json_extract` per-level edge scans — low likelihood of mattering at current store sizes; mitigation noted (generated-column index escalation).

**Existing risks this affects:**
- AUDIT-STORE-002 closed; no new open high-impact findings (DF-001/DF-002 are low).

## Documentation Updates

**Documentation created:**
- `docs/audits/2026-12-12-night-session-4-batch-audit.md`
- `docs/reports/handoff-2026-12-12-night-session-4-batch.md`

**Documentation updated:**
- `docs/project-status.md`, `docs/planning/near-term-phase-2.md`, `docs/development/implementation-roadmap.md`, `docs/architecture/analysis-engines.md`, `docs/architecture/storage-and-query.md`, `docs/audits/findings-index.md`

**Documentation that needs updating:**
- `docs/repository-map.md` — add the batch-4 changelog entry (blocked by foreign uncommitted changes, see What Remains)

## Commits

**Commit messages:**
```
52a2eff - feat(core,cli): interprocedural constant summaries, corpus baseline deltas, bounded build reach
b739ec0 - feat(core,cli): interprocedural constant summaries, corpus baseline deltas, bounded build reach (#260)
```

**Branch:**
`feature/night-session-2026-12-12-c` (merged, deleted); handoff on `docs/handoff-night-session-4`
