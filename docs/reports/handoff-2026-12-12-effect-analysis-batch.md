# Handoff: Effect-Analysis Batch and Change-Level Audit

**Date:** 2026-12-12
**Session type:** Autonomous `/kickoff` work session (Round 3)

## Task Summary

**What was the task?**
Continue the autonomous kickoff loop on the Strata roadmap: implement roadmap 2D/D6 item 5's first slice (file-local `effect-analysis` over `CallRecord`s), discharge owed cadence decision records, verify, PR, merge, then run the cadence change-level audit.

**What did you accomplish?**
- Implemented `effect_analysis` in `core::dataflow`: per-language effect-vocabulary tables (Io/Alloc/Lock/etc.), `EffectKind`/`EffectSite`/`FunctionEffects`, per-file direct effects + resolved-callee propagation fixpoint over `CallRecord`s, `ANALYSES` registry entry, `dataflow.effect-analysis` pass, CLI `--analysis effect-analysis` dispatch, `Fact::FunctionEffects` JSON fact with roundtrip test, ~6 unit tests
- Wrote three owed decision records: `null-analysis.md`, `keyset-cursor-tokens.md`, `effect-analysis.md` (+ README index)
- Updated docs: roadmap, project-status, repository-map, representations.md
- Verified: `cargo build --workspace --all-targets`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check` — all green; smoke-tested `--json` output on Python/Rust samples
- PR #281 merged as `4979c2e`; PR #282 merged as `6b99efc`
- Ran the cadence change-level audit over PRs #278/#279/#281: report at `docs/audits/2026-12-12-null-keyset-effect-batch-audit.md`; findings-index updated

**Status:**
- [x] Complete (round items + audit + cadence obligations all discharged)

## What You Inspected

**Files examined:**
- [x] `core/src/dataflow.rs` — `FunctionGraph`/`CallRecord` shapes, `reachable_blocks`, `interprocedural_summaries` fixpoint pattern, existing vocab-adjacent helpers
- [x] `core/src/fact_store.rs` — `Fact` enum arms, `function_summary` serialize/parse pattern, `SearchCursor`/`ReachCursor` keyset page SQL
- [x] `cli/src/dataflow.rs`, `cli/src/main.rs` — dispatch arms, `sk:`/`rk:` cursor token parse/format
- [x] `frontends/src/*/cfg.rs` — `ConstValue::Null` literal recording across the eight lowerings
- [x] `docs/audits/` template/scales/finding-format + prior batch audits for conventions

**Areas investigated:**
- [x] Effect vocabulary design — per-language callee-name tables keyed on resolved call targets; segment-boundary matching to limit false positives
- [x] Keyset cursor correctness — ascending predicates match `ORDER BY`; entity ids containing `::` survive `rk:` tokens via first-colon split
- [x] `null_analysis` must-analysis soundness — universe boundary, intersection joins, reachable filter, kill-on-other-def

## What You Changed

**Files created:**
- `docs/decisions/{null-analysis,keyset-cursor-tokens,effect-analysis}.md` — owed decision records (PR #281)
- `docs/audits/2026-12-12-null-keyset-effect-batch-audit.md` — batch audit report (PR #282)
- `docs/reports/handoff-2026-12-12-effect-analysis-batch.md` — this file

**Files modified:**
- `core/src/dataflow.rs` — `EffectKind`, `EffectSite`, `FunctionEffects`, per-language vocab tables, `effect_analysis` + tests
- `core/src/fact_store.rs` — `Fact::FunctionEffects` + JSON serialize/parse + roundtrip test
- `core/src/passes.rs` — `dataflow.effect-analysis` file-scoped pass entry
- `cli/src/dataflow.rs` — dispatch arm + ext→language map + JSON `sites[].kinds` label normalization (AUDIT-DF-007 fix)
- `cli/src/concepts.rs` — comment noting `function_effects` is informational (not a finding family)
- `docs/{development/implementation-roadmap.md,project-status.md,repository-map.md,architecture/representations.md,architecture/decisions/README.md,audits/findings-index.md}` — status/count/audit-index updates

## Resume State

**Current position:**
- Active task/increment: none — Round 3 batch fully merged and audited
- Exact next action: next `/kickoff` work round — roadmap 2D/D6 item 5 continuation (cross-file effect propagation or vocabulary expansion are the natural next slices) or next unblocked roadmap item
- Todo/done state: all round-3 items complete; cadence audit complete; no in-flight work

**Durable state already written:**
- [x] Roadmap/status docs updated through effect-analysis first slice
- [x] Audit report + findings index updated
- [x] Handoff written (this file)

**Compression safety:**
- [x] Current task is checkpointed at a verifiable boundary (all work merged to `main`)
- [x] No in-progress task spans context compression
- [x] Next agent should reread `docs/project-status.md` + roadmap before continuing

## What Remains

**Unfinished work:**
- [ ] 2D/D6 item 5 continuation — effect-analysis is file-local only; cross-file propagation, richer vocab, or per-language gaps are candidate next slices
- [ ] `analysis-engines.md` inventory update — blocked: file carries foreign uncommitted edits from a concurrent docs workstream (AUDIT-DOC-002)

**Known issues:**
- AUDIT-DOC-002 (Open): `docs/architecture/analysis-engines.md` says "fifteen analyses" and lacks the `effect-analysis` bullet — update after foreign edits land
- AUDIT-DF-001 (Open, pre-existing): `return_summary` name-keyed seeding theoretical over-claim — documented assumption

**Technical debt:**
- Effect vocab is heuristic/name-keyed — documented limitations in `docs/decisions/effect-analysis.md`; false positives possible on same-named callees

**Follow-up tasks:**
- [ ] Decide next roadmap slice at next kickoff — check `docs/development/implementation-roadmap.md` 2D/D6 item 5 and sibling items

## Where to Look

**For the next person working on this:**
- Start here: `docs/project-status.md` (current inventory) and `docs/development/implementation-roadmap.md` (2D/D6 item 5)
- Key files: `core/src/dataflow.rs` (`effect_analysis` ~line 3800+, vocab tables), `cli/src/dataflow.rs` (dispatch arm ~line 1380)
- Key symbols: `EffectKind`, `EffectSite`, `FunctionEffects`, `effect_analysis`, `EffectSummarySet`
- Related decisions: `docs/decisions/effect-analysis.md`, `docs/decisions/null-analysis.md`, `docs/decisions/keyset-cursor-tokens.md`

**For understanding the context:**
- Background: `docs/architecture/analysis-engines.md` (engine portfolio — note AUDIT-DOC-002 staleness)
- Prior audits: `docs/audits/2026-12-12-null-keyset-effect-batch-audit.md`

## Verification Performed

**Tests run:**
```bash
cargo build --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

**Results:**
- All tests passed (workspace green; 6 new effect-analysis tests + fact roundtrip)
- Build and lint clean; fmt clean

**Manual checks:**
- [x] `strata dataflow /tmp/eff/t.py --analysis effect-analysis --json` — direct + propagated effects correct; `sites[].kinds` now `["io"]` consistent after #282
- [x] `strata analyze` picks up `effect-analysis` automatically via `ANALYSES`

## What You Learned

**Surprises or discoveries:**
- `FunctionGraph::deferred` is a structural flag (not name-based) — set by all eight lowerings; deferred graphs get effect summaries but are never resolution targets
- `rk:`/`sk:` cursor tokens split on first `:` only, so entity ids containing `::` round-trip correctly
- `analysis-engines.md` has uncommitted foreign edits — do not edit/commit it until that workstream lands (AUDIT-DOC-002 tracks the needed update)

**Things that didn't work:**
- Initial `sites_truncated` logic inferred truncation from site count — replaced with a proper overflow flag

**Process improvements:**
- Foreign-modified files: record the needed doc update as an audit finding rather than editing — worked as intended

## Uncertainty

**What you couldn't verify:**
- Corpus-scale cost of `effect_analysis` on large repos — file-local fixpoint is bounded but unmeasured at scale
- Vocab-table false-positive rate on real codebases — heuristic by design; documented in the decision record

**Assumptions made:**
- Callee-name vocabulary matching is acceptable for the first slice (decision record documents this)

**Open questions:**
- Should effect summaries eventually feed `strata analyze` findings (e.g., I/O-in-pure contexts)? — roadmap-level question for later slices

## Risks

**Risks introduced:**
- None significant — additive analysis + informational fact only; no finding families added

**Existing risks this affects:**
- Heuristic vocab classification could produce false-positive effect claims — mitigated by documented-subset labeling and no consumer-facing findings yet

## Documentation Updates

- `docs/project-status.md`, `docs/development/implementation-roadmap.md`, `docs/repository-map.md`, `docs/architecture/representations.md` — updated in #281/#282
- `docs/audits/findings-index.md` — AUDIT-DF-007 resolved, AUDIT-DOC-002 open; totals updated
- Deferred: `docs/architecture/analysis-engines.md` (foreign uncommitted edits — AUDIT-DOC-002)
