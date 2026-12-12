# Audit: null-analysis, keyset cursors, and effect-analysis batch

**Audit title:** Change-level audit of the null-analysis / keyset-cursor / effect-analysis batch (PRs #278, #279, #281)
**Audit type:** Change-level audit (correctness, contracts, tests, docs)
**Audit scale:** Change-level audit
**Auditor:** Devin
**Date:** 2026-12-12
**Scope:** The three merged PRs' diffs — `core/src/dataflow.rs` (`null_analysis`, `effect_analysis`), `core/src/fact_store.rs` (`null_use`/`function_effects` facts, `SearchCursor`/`ReachCursor` keyset pages), `cli/src/dataflow.rs`/`cli/src/main.rs` dispatch and cursor-token handling, `core/src/passes.rs`, `cli/src/concepts.rs`, all eight CFG lowerings' `ConstValue::Null` recording, and the accompanying docs/decision records. Not audited: unrelated foreign uncommitted doc edits in the working tree.
**Timebox:** Single session

## Context and objectives

Cadence rule: a change-level audit after every 3–5 roadmap items. This batch covers roadmap 2D/D6 item 4 (`null_analysis`), 2G/G1 remainder (keyset cursors), and 2D/D6 item 5 first slice (`effect_analysis`), plus the owed decision records for the first two.

## Evidence inspected

**Code:**
- [x] `core/src/dataflow.rs` — `null_analysis` fixpoint (universe boundary, intersection joins, reachable filter, `null_transfer_def`/`null_apply_defs`), `effect_analysis` (vocab tables, `vocab_entry_matches`, `call_effect_kinds` receiver join, fixpoint propagation, site bounding, deferred/ambiguous/unresolved handling)
- [x] `core/src/fact_store.rs` — `null_use`/`function_effects` serialize+deserialize arms, `SearchCursor`/`ReachCursor`/`search_keyset_page`/`reachable_keyset_page`/`reachable_build_keyset_page` SQL and keyset predicates
- [x] `cli/src/main.rs` — `sk:`/`rk:` token parse/format, legacy-offset fallback paths
- [x] `cli/src/dataflow.rs` — `effect-analysis` dispatch arm, ext→language mapping
- [x] `core/src/passes.rs` — `dataflow.null-analysis`/`dataflow.effect-analysis` registry entries
- [x] `frontends/src/{c,go,java,js,python}/cfg.rs` — `ConstValue::Null` literal recording diffs
- [x] `cli/src/concepts.rs` — `null_use` finding-family membership; `function_effects` correctly excluded as informational

**Tests:**
- [x] `cargo test --workspace` — all green (8 new effect-analysis/vocab tests, `function_effects` fact roundtrip, keyset page tests, null-analysis tests)
- [x] `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check` — clean
- [x] Manual smoke: `strata dataflow` on Python/Rust samples — direct + propagated effects, `--json`, `--db` persistence verified

**Docs:**
- [x] `docs/decisions/{null-analysis,keyset-cursor-tokens,effect-analysis}.md` + README index
- [x] `docs/development/implementation-roadmap.md`, `docs/project-status.md`, `docs/repository-map.md`, `docs/architecture/representations.md` inventory updates
- [x] `docs/architecture/analysis-engines.md` — checked for the effect-analysis bullet (see AUDIT-DOC-002)

**Coverage limits:** Vocab-table correctness was reviewed structurally, not exhaustively per entry; corpus-scale effect-analysis cost was not measured; foreign uncommitted doc changes in the worktree were not audited.

## Findings

**Finding 1 (AUDIT-DF-007):**

- **ID:** AUDIT-DF-007
- **Finding:** `strata dataflow --analysis effect-analysis --json` emits effect-kind spellings inconsistently — top-level `effects`/`direct` arrays use `EffectKind::label()` (`"io"`/`"allocation"`/`"lock"`) while `sites[].kinds` serialize the enum via serde (`"Io"`/`"Allocation"`/`"Lock"`). Fact-store payloads consistently use the serde form, so only the CLI JSON view mixes conventions.
- **Affected area:** `cli/src/dataflow.rs` effect-analysis JSON arm
- **Evidence:** `cli/src/dataflow.rs` — `s.effects.iter().map(|k| k.label())` vs raw `"sites": s.sites` serialization; verified in `--json` smoke output (`"effects": ["io"]` alongside `"kinds": ["Io"]`)
- **Impact:** Low — cosmetic inconsistency; consumers matching on kind strings see two spellings within one payload
- **Likelihood:** Certain on `--json` use
- **Confidence:** High — directly observed
- **Type:** Observed defect (minor)
- **Recommended next action:** Map `sites[].kinds` through `label()` in the JSON arm (or document the dual spelling)
- **Status:** Open
- **Follow-up link:** TBD

**Finding 2 (AUDIT-DOC-002):**

- **ID:** AUDIT-DOC-002
- **Finding:** `docs/architecture/analysis-engines.md` inventory is stale — the "Core analyses" bullet list and the "fifteen analyses" count omit `effect-analysis` (and the file carries unrelated uncommitted foreign edits in the worktree, so it was not updated in PR #281).
- **Affected area:** `docs/architecture/analysis-engines.md` (~lines 26–31, ~230)
- **Evidence:** `git show main:docs/architecture/analysis-engines.md` — lists through `null-analysis`/`interprocedural-summaries`, count says fifteen; `docs/architecture/representations.md` had the same staleness and was fixed in this audit
- **Impact:** Low — documentation drift only
- **Likelihood:** Certain until updated
- **Confidence:** High
- **Type:** Observed defect (documentation)
- **Recommended next action:** Add the `effect-analysis` bullet and bump the count to sixteen once the foreign workstream's uncommitted edits to the file land (or coordinate the merge)
- **Status:** Open
- **Follow-up link:** TBD

## Summary

**Overall assessment:** The batch is in good shape. `null_analysis` correctly implements a must-analysis (universe boundary, intersection joins, reachable-block filtering, kill-on-any-other-def); `effect_analysis` reuses the proven summary-resolution/fixpoint pattern with honest stated assumptions and bounded outputs; keyset cursors use correct ascending keyset predicates matching their `ORDER BY` clauses, with legacy offsets preserved. Tests, decision records, and most docs kept pace.

**Key themes:** File-local summary analyses now share a consistent shape (resolution tables, fixpoint unions, entity/deferred handling); vocabulary/heuristic classifications carry explicit limitation text rather than overclaiming.

**Positive observations:** Segment-boundary vocab matching avoids common false positives; `sites_truncated` overflow flag is tracked properly (not inferred); deferred graphs correctly summarize-but-never-resolve; cursor tokens round-trip entity ids containing `::` via first-colon split; `function_effects` correctly stays out of `DATAFLOW_FINDING_FAMILIES`.

**Areas of concern:** Two minor items — the JSON kind-spelling inconsistency (AUDIT-DF-007) and the `analysis-engines.md` inventory drift (AUDIT-DOC-002).

## Recommendations

**Immediate actions:**
- [ ] Normalize `sites[].kinds` to `label()` spelling in the effect-analysis JSON arm (or accept and document) — owner: next dataflow session
- [ ] Update `analysis-engines.md` inventory after foreign edits land — owner: whoever merges the capability-docs workstream

**Process improvements:**
- [ ] When a docs file carries foreign uncommitted changes, record the needed update as an audit finding rather than editing — worked as intended here

## Follow-up

Owner: next kickoff session. Repeat: at the next 3–5-item cadence boundary.

## Audit history

| Audit | Type | Scale | Date | Findings | Auditor |
|-------|------|-------|------|----------|---------|
| 2026-12-12-null-keyset-effect-batch-audit.md | Change-level audit of null-analysis / keyset-cursors / effect-analysis batch (PRs #278–#281) | Change-level audit | 2026-12-12 | 2 | Devin |
