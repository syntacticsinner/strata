# Decision: Finding Baselines — "New Findings Only" CI Gate (Capability X3 First Slice)

**Status:** Accepted
**Date:** 2026-12-12

## Context and forces

Capability catalog X3 (`docs/planning/capability-extensions.md`)
calls for recording and comparing analysis-finding sets across runs so
CI can gate on *new* findings only — the standard ratchet pattern for
adopting a static analyzer on a codebase with pre-existing noise
(Strata's own self-scan already produces ~160 documented
`uninitialized_use` findings). `strata corpus run --baselines`
records per-project *metrics*, not finding identities, so it cannot
answer "did this change introduce a finding?".

Constraints:

- Findings must be identifiable *stably*: source positions shift with
  unrelated edits, so position cannot be part of identity.
- Fact stores are append-oriented: re-running an analysis without
  scoped invalidation stores duplicate rows for the same logical
  finding, so a naive set comparison misreads re-runs.
- "New findings only" needs a gate semantic — a command that exits
  nonzero when the current run introduces findings the baseline does
  not cover.
- The comparison must be cheap: fact-store queries only, no re-analysis.

## Decision

`core::findings` defines the finding-identity model and
`strata findings` exposes it over a fact store:

- **Finding families** are the actionable `Fact` variants —
  `dead_store`, `unused_variable`, `unreachable_block`,
  `dead_branch`, `tainted_use`, `null_use`, `uninitialized_use`
  (`FINDING_FACT_TYPES`). Evidence/summary facts
  (`constant_propagation`, `interval_bound`, `available_*`,
  `use_def_chain`, `reaching_definition`, `expr_uses`,
  `function_summary`, `function_effects`, ...) describe program state,
  not defects, and are excluded.
- **`FindingKey`** = fact type + function + subject (+ qualifier where
  it changes meaning, e.g. `definite`/`possible` for
  `uninitialized_use`). Positions are excluded by design. Subjects are
  the variable name for variable findings; `block:<n>` /
  `<from>-><to> <guard>` for CFG-structure findings.
- **Baselines compare as multisets** (`diff_findings`): N identical
  keys mean N finding instances, so "new" is a per-key count increase.
  This correctly handles multiple identical findings in one function
  (e.g. two dead stores of `x`), at the cost of sensitivity to
  duplicate fact rows — see Limitations.
- **`strata-findings-baseline/1`** is the on-disk schema
  (`FindingBaseline`): `{schema, findings: [FindingKey]}`.
- **`strata findings <facts.db>`** lists findings (`--type` repeatable,
  `--function` filter, `--json` envelope).
  `--record <path>` writes a baseline; `--baseline <path>` diffs and
  **exits `FAILURE` when `new` is non-empty** — that exit code is the
  CI gate. `--record`/`--baseline` are mutually exclusive.

## Alternatives considered

- **Position-inclusive keys**: rejected — any unrelated edit above a
  finding shifts its position and produces false new/resolved pairs.
- **Set (not multiset) comparison**: rejected — collapses genuinely
  distinct same-subject findings and under-reports regressions.
- **Diff over two fact stores** (X3's literal wording): deferred. The
  baseline file is the cheaper first slice — it also works when the
  "before" state is a committed artifact rather than a second db, and
  composes with X34 (PR/CI integration) which can later diff two live
  stores on top of the same `FindingKey` model.
- **Gating inside `strata analyze`/`corpus run`**: deferred — keeping
  the gate a separate `strata findings` invocation leaves the analysis
  pipeline unchanged and lets CI choose when to enforce.

## Consequences

- CI can ratchet findings per repository: run analyses into a fresh
  fact store, `strata findings db --baseline findings-baseline.json`.
- Baseline files are human-readable JSON and stable across Strata
  upgrades as long as `strata-findings-baseline/1` is supported.
- X34 (PR comments) and X31 (calibration labels) can build on
  `FindingKey`/`FindingDiff` without re-deriving identity.

## Limitations

- **Duplicate rows**: fact stores do not dedup identical facts across
  runs; appending a second analysis run into the same db inflates
  counts and surfaces already-known findings as "new". Intended usage
  is a fresh store per CI run (or producer-scoped invalidation before
  re-analysis). Documented, not enforced.
- **Variant-agnostic**: facts from different configuration variants
  with equal keys collapse into one multiset.
- **CFG-structure subjects** (`unreachable_block`, `dead_branch`)
  carry block indices that can shift when unrelated code changes the
  graph — expect occasional false new/resolved pairs on those types.
- **Not all `Fact` families are findings**: the allowlist is explicit;
  new finding families must be added to `FINDING_FACT_TYPES` and
  `finding_key` together.
- SARIF export (X4) remains a separate slice — baselines key on
  `FindingKey`, which SARIF's `partialFingerprints` can adopt later.
