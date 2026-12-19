# Handoff — 2026-12-19 work session (planning-discovery fixes)

## Task Summary

Autonomous `/kickoff work auto` session, focus: "just the things
discovered in this last planning session" — i.e., the defect candidate
and drift items recorded by the 2026-12-19 `plan` session
(`docs/reports/planning-reconciliation-2026-12-19.md`).

**Status:** Complete — one PR (#415) landed the defect fix plus doc
sync; session stopped because the focused scope is exhausted.

## Produced artifacts

- PR #415 (`eb7278b`) — `fix(concepts): count all finding families in
  dataflow_evidence`
- This handoff

## What you did

Fixed the planning-session defect candidate: `cli::concepts::
load_dataflow_evidence` fetched `DATAFLOW_FINDING_FAMILIES` (which
listed `null_use`) but skipped `null_use` in its match guard —
`null_use` had never contributed counts (verified via
`git show 691e1a7^`), and `none_use`/`err_use`/`uninitialized_use`
were absent from the family list. All nine
`core::findings::FINDING_FACT_TYPES` now count; the guard became a
`debug_assert!` since the fetched set is exactly the family list.
Regression coverage added to
`dataflow_evidence_flows_from_fact_store_to_profiles` (all four
previously-uncounted families asserted per-function and per-file).

Docs synced in the same PR: `architecture/concepts.md`,
`project-status.md`, `near-term-phase-2.md` family lists;
`repository-map.md` `dataflow.rs` entry refreshed to all 26 `ANALYSES`;
roadmap + status log entries.

## Side question answered (no change made)

**Why do PR checks run on docs-only changes, and can they be
suppressed?** `.github/workflows/ci.yml` has `paths-ignore: docs/**,
**.md` only on the `push` trigger — `pull_request:` has no path filter,
so every PR runs full CI. It can't simply be added: all four checks
(`build, test, clippy, fmt`, `conventional PR title`, `cargo deny`,
`unused dependencies`) are **required status checks** on `main`
(verified via branch protection API) — a paths-skipped workflow would
leave them "Expected" forever and block merge. The `push`-side
`paths-ignore` is safe because the PR gate already ran. If docs-only
PR latency matters, the only clean option is a fast-path job condition
inside the workflow (jobs still report success in seconds), not path
filters.

## Verification performed

`cargo build --workspace`, `cargo test --workspace` (all green),
`cargo clippy --workspace --all-targets -- -D warnings`,
`cargo fmt --all -- --check`. CI on #415 green before merge.

## Remaining work / next batch to select

Focused scope ("planning-session discoveries") is exhausted. Open
queue for the next session, unchanged from prior handoffs:

1. `work` session: X16 `reference`-fact `container` attribution slice
   — design specified in `docs/decisions/references-and-external-symbols.md`
   (Proposed, Landed-slices note added 2026-12-19); `Symbol::range`
   enables innermost-range attribution at extraction. Note: the slice
   persists attribution only — no consumer behavior until a resolution
   layer lands, so weigh value vs. deferring until resolution work is
   scheduled.
2. `work` session: X12 payload bindings / TS-union extraction, X9 Go
   error idioms, X21 solver research — all gated/deep per prior
   handoffs.
3. `research` session: open backlog (X21 solver choice, X17 churn
   metric validation) per `docs/planning/research-backlog.md`.

## Uncertainty

- Whether `dataflow_evidence` *should* count `none_use`/`err_use`/
  `uninitialized_use` was inferred from `FINDING_FACT_TYPES` membership
  + the decision record's stated intent for `null_use`; all nine are
  actionable finding families, so inclusion is consistent — but if the
  original author scoped deliberately, the family list is now the single
  place to adjust.
