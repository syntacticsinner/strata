# Handoff — Kickoff work session (large): X4 SARIF export

**Date:** 2026-12-12
**Session type/effort:** work / large (autonomous kickoff loop)
**Resume point:** Round 3 complete and merged. Next kickoff selects the
Round 4 batch — do not re-survey; the queue below is current.

## What shipped this session

### Round 3 (merged, PR #293 → `f5536e7`) — capability X4 first slice

- `core::sarif::sarif_log`: SARIF 2.1.0 log emitter over `(fact_type,
  Fact)` pairs covering the seven X3 finding families plus `diagnostic`
  facts.
  - `ruleId` = fact type / `diagnostic.<kind>` (the `producer.rule`
    direction diagnostics v2 proposes, derived from stable fields
    until v2 `rule_id` lands)
  - `partialFingerprints["strata/finding"]` = X3 `FindingKey` rendering
  - level mapping: definite `uninitialized_use` + `Severity::Error` →
    `error`; warnings/possible → `warning`; info → `note`; unknown →
    `none`
  - 0-based positions → 1-based SARIF regions; positionless facts
    (`unreachable_block`, `dead_branch`) emit no region
- `strata findings <facts.db> --sarif` prints the log to stdout
  (envelope bypass like `export`); mutually exclusive with
  `--record`/`--baseline`; `--type`/`--function` filters apply to
  findings, diagnostics always included (documented).
- Decision record `docs/decisions/sarif-export.md`; X4 → Implemented
  in capability-extensions; decisions README index row;
  repository-map entries for `core::findings`/`core::sarif`/
  `cli::findings` (also backfilled missing `uninitialized_uses`/
  `UninitializedUse` entries); project-status bullet + changelog.

## Verification

`cargo build`/`test --workspace`/`clippy -D warnings`/`fmt --check`
green locally and in CI (PR #293). 5 core emitter tests + 1 CLI wiring
test; manual smoke produced valid SARIF with regions/fingerprints.

## Completed vs remaining

X3+X4 lifecycle cluster first slices both landed. Remaining
deferrals (in `sarif-export.md` / `finding-baselines.md`):

- X3: two-live-store diff, `analyze`/`corpus run` gating flag,
  duplicate-row sensitivity.
- X4: diagnostics v2 `rule_id` supersedes derived diagnostic ruleIds;
  `fixes`/`codeFlows`/`taxa`/`helpUri` metadata.
- X5 external-finding ingestion (rustc JSON / ruff / eslint →
  `diagnostic` facts) — next lifecycle item; converges on the
  `producer.rule` vocabulary.
- X2 project-level dead-code/orphan detection — needs entry-point
  model decision.
- Older queue: F2 remainder (ambiguous), D2 remainder (large), D6
  item-5 continuation (resource-lifecycle findings).

## Cadence state

- Decision records this session: `sarif-export.md` (+ X3's
  `finding-baselines.md` last session).
- Audit trigger: cumulative roadmap items since last scoped audit —
  check `docs/development/agent-cadence.md` (every 3–5 items) before
  next batch closes; X1/X3/X4 are capability-catalog items, arguably
  not roadmap "items" — use judgment, record deferral if skipped.

## Where to look

- `core/src/sarif.rs` — emitter + tests
- `cli/src/findings.rs` — `--sarif` mode, `fact_pairs`/`collect` split,
  `run_text_modes`
- `docs/decisions/sarif-export.md` — mapping rules + limitations
- `docs/planning/capability-extensions.md` — X-row status table
