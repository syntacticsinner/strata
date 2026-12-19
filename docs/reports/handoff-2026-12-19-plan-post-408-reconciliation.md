# Handoff — 2026-12-19 plan session (post-#408 reconciliation)

## Task Summary

Autonomous `/kickoff plan` session (default `medium` effort, no focus).
Fact-checked planning/status/architecture/decision docs against code
reality after the 2026-12-19 `work` wave (PRs #392–#398, #401–#403,
#408, #412) and reconciled drift.

**Status:** Complete — one PR (#413) carrying all reconciliation edits
plus the planning report; session stopped at a docs-consistent boundary.

## Produced artifacts

- `docs/reports/planning-reconciliation-2026-12-19.md` — the medium+
  planning report: verified counts, changed docs, defect candidate,
  reviewed decision candidates, recommended next work
- PR #413 — docs-only reconciliation across 8 files
- This handoff

## What you inspected

- `docs/development/agent-session-types.md` — plan procedure
- `core/src/dataflow.rs` (`ANALYSES` = 26), `core/src/fact_store.rs`
  (`Fact` = 46 variants), `core/src/semantic_model.rs`
  (`SEMANTIC_SCHEMA_VERSION` = 7), `core/src/cache.rs`
  (`CACHE_FORMAT_VERSION` = "13"), `cli/src/main.rs` (~50 commands),
  `cli/src/api.rs`, `cli/src/concepts.rs` (`load_dataflow_evidence`)
- `docs/repository-map.md`, `docs/project-status.md`,
  `docs/planning/{capability-extensions,integration-contracts,
  near-term-phase-2,mid-term-phase-3-4}.md`,
  `docs/architecture/{payload-catalog,analysis-engines}.md`,
  `docs/decisions/references-and-external-symbols.md`

## What changed

All docs-only, on branch `docs/plan-reconciliation-post-408` (PR #413):

- repository-map: ~17 missing CLI subcommand entries + `api.rs` module
  entry + updated `entities`/`deadcode`/`testimpact` descriptions
- project-status: feature-list + log entries for #402/#403/#408
- capability-extensions: X18 (`cfg_attr`, `{...}` form) / X19
  (`--variant-diff`) rows
- integration-contracts / near-term / roadmap: 26 analyses, ~50 commands
- payload-catalog: `strata-result/1` envelope reconciliation + catalog
  table rows for all nine `strata-*/1` schemas
- analysis-engines: 22 → 26 analyses
- references-and-external-symbols decision: Landed slices section

## Defect candidate for the next `work` session

**`dataflow_evidence` undercounts finding families** — details in the
planning report. `cli::concepts::load_dataflow_evidence` fetches
`DATAFLOW_FINDING_FAMILIES` (incl. `null_use`) then skips `null_use` in
its `matches!` filter; `none_use`/`err_use`/`uninitialized_use` are
absent from the family list entirely. Verified the skip predates the
index-projection refactor — `null_use` has never been counted despite
`docs/decisions/null-analysis.md` and `docs/architecture/concepts.md`
claiming it is. Small fix: extend the family list + match arms (all
four families carry `function`), add a regression test.

## Decision candidates — resolved/dismissed

- X16 `reference`-fact joins: existing Proposed decision already
  specifies `container`; `Symbol::range` enables innermost-range
  attribution. Implementation work, not design.
- `api --variant-diff` `"{}"` bucket: correct semantics (agnostic =
  shared across all variants), documented; no decision needed.

## Remaining work / next batch to select

1. `work` session: `dataflow_evidence` family-coverage fix (above) —
   cheapest verified defect available.
2. `work` session: X16 `reference` `container` attribution slice.
3. `research` session: open backlog (X21 solver choice, X17 churn
   validation).
4. Plan drift noted but deferred: `docs/architecture/concepts.md`
   `dataflow_evidence` row documents intent (includes `null_use`) —
   correct once the code fix lands; `payload-catalog.md` `data` shapes
   list is representative, not exhaustive.

## Verification performed

Docs-only changes; every quantitative claim verified against code
before writing (analysis count, schema versions, fact-variant count,
command count, frontend `parse_error` coverage, `null_use` skip
confirmed via `git show 691e1a7^`). CI on PR #413 covers the standard
suite; no code changed so build/test/clippy/fmt results are unaffected
beyond docs lint.

## Uncertainty

- `docs/architecture/concepts.md` and other architecture docs were
  spot-checked, not exhaustively re-verified — `medium` scope covered
  the planning surface plus directly-adjacent contract docs.
- Whether `dataflow_evidence` *should* count `none_use`/`err_use`/
  `uninitialized_use` is a judgment call for the implementing session
  (they are actionable finding families per `core::findings`, so
  inclusion seems intended, but the original author may have scoped
  deliberately).
