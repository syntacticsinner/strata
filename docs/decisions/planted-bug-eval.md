# Decision: Planted-bug expectation manifests (`strata eval`)

**Status:** Accepted
**Date:** 2026-12-13

## Context and forces

Capability X36 (`docs/planning/capability-extensions.md`, dreaming
item D1) calls for a planted-bug/mutation corpus that measures
per-analysis recall — "the evaluation harness every deeper engine
needs". The corpus manifest and baselines landed earlier; what was
missing is a way to say "this file contains defect X, analysis Y
should report it" and score the outcome.

Constraints:

- Expectations must be checkable without new analysis machinery:
  the harness reuses the real `cli::dataflow::run` pipeline (the same
  entry point `strata dataflow` and `strata analyze --with-dataflow`
  use), so a HIT means the shipped path produces the fact, not a
  test-only approximation.
- Matching must be robust to fact-schema evolution: `contains` is a
  substring match over the stored fact payload JSON, so expectations
  target semantic content (variable/function names) rather than
  field layout.
- One `(file, analysis)` pair should be analyzed once regardless of
  how many expectations share it.

## Decision

- **`strata eval <expect.toml> [--root DIR] [--min-recall F]
  [--json]`** loads a `core::planted::ExpectationManifest`
  (`[[expect]]` entries: `file`, `analysis`, `fact`, `contains`),
  groups by file, runs each required `dataflow::ANALYSES` name into a
  per-file temp fact store, and reports HIT/MISS/ERROR per
  expectation plus recall overall and per analysis.
- **`--min-recall`** (0.0–1.0) exits non-zero below threshold so the
  harness can gate CI once baselines stabilize.
- **Fixture**: `tests/fixtures/planted-bugs/` — five language files
  (rust/python/go/c/js) with ~22 injected defects across
  dead-stores, unused-variables, uninitialized-uses,
  unreachable-blocks, taint-analysis, and branch-pruning.
- **Known misses are signal, not noise**: expectations whose planted
  defect falls outside an analysis's documented scope (e.g.
  post-`return` statements are not CFG-orphan blocks;
  uninitialized declarations create no local binding) stay in the
  manifest and show up as MISS — that *is* the recall measurement.
  Current baseline: 19/22 (86.4%) after the 2026-12-13
  `Definition::uninitialized` fix closed the uninitialized-
  declaration gap (the JS `let x;` expectation was removed —
  `undefined`-initialization is not a defect); remaining misses are
  all post-`return` dead statements vs the CFG-orphan scope of
  `unreachable_blocks`.

## Consequences

- Mutation *generation* (`strata corpus mutate`, A16) is deferred:
  this slice covers the scoring side over hand-planted bugs, which
  X36 describes as the first step ("hand-inject 20 bugs; measure
  recall").
- New analyses get recall coverage by adding fixture functions +
  `[[expect]]` rows — no harness changes needed.
- Per-file temp stores keep `contains` matching unambiguous across
  files; stores are deleted after the run.
