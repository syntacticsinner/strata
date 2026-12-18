# Handoff — 2026-12-18 work/small (X10 audit-observation follow-ups)

## Task Summary

Autonomous `work` session at `small` effort (one increment per round,
batched into one PR at the boundary). Continued the capability-catalog
queue where the previous `work/night` session left off: the 2026-12-18
batch audit of PRs #385–#387 logged five observations, two of which
were small, well-scoped follow-ups.

**What you accomplished:**

- **Commit `ca12779` — `induction_exit_bounds` `step <= 0` guard**
  (audit observation 3): the exit analysis relied on producers
  recording positive step magnitudes; a negative producer-recorded
  `LoopInduction.step` would corrupt the overshoot math. Now mirrors
  `trip_count_bounds`' guard. Latent only — no producer records
  non-positive steps — with a regression test
  (`induction_exit_skips_nonpositive_step`).
- **Commit `58e85a6` → PR #390 (squash `62cc430`) — `trip-count`
  `exact` flag** (audit observation 1): `TripCountFact` and
  `Fact::TripCount` gained `exact: bool` — serde-defaulted on the
  analysis payload, `false` on pre-flag stored payloads (conservative).
  Computed by new `loop_has_early_exit`: an edge-scan of the
  `loop_region` block set plus header/latch for successors leaving the
  loop other than the header's guard-failure edge to `region.exit` —
  `break`/`return`/`throw`/`goto` early exits and unrecorded regions
  report `exact = false` (upper bound). CLI text output appends
  "(upper bound)" for inexact counts; `--json` results carry the flag
  via `TripCountFact`'s serde derive.

**Status:** Complete. PR #390 merged to `main` (`62cc430`), CI green,
working tree clean.

## What You Inspected

- `core/src/dataflow.rs` — `induction_region_step` (`:3417`),
  `induction_exit_interval`/`induction_exit_bounds` (`:3496`,`:3565`),
  `TripCountFact`/`trip_count`/`trip_count_bounds` (`:3735`,`:3765`,
  `:3794` pre-edit), `loop_region`/`reachable_blocks`/`predecessors`
  (`:3170`,`:1959`,`:1998`), test helpers `induction_graph`/`exit_graph`
  (`:11816`,`:12102`)
- `core/src/fact_store.rs` — `Fact::TripCount` variant (`:575`),
  serialize (`:2028`), deserialize (`:4472`), `index_columns_value`
  `reference`→`text` name mapping (`:1146`)
- `cli/src/dataflow.rs` — trip-count arm (`:1923-1973`)
- `core/src/explain.rs:274` — positional dedup arm (unaffected, `..`)
- `core/src/testimpact.rs`, `core/src/deadcode.rs`,
  `core/src/semantic_model.rs` — evaluated as round-3 candidates
- `core/tests/security_inputs.rs` — confirmed toml/ingest hostile-input
  coverage already landed (documented 4.4 gap is closed)
- `docs/audits/2026-12-18-prs385-387-x10-exit-flip-tripcount-batch-audit.md`
  — observations 1 and 3 resolved here; 2, 4, 5 remain (2 and 4 are
  latent/doc-only; 5 is a maintainability note)

## What You Changed (all merged via PR #390)

- `core/src/dataflow.rs` — `step <= 0` guard in
  `induction_exit_bounds`; `TripCountFact.exact`;
  `loop_has_early_exit`; `exact` computation in `trip_count_bounds`;
  3 new/updated tests
- `core/src/fact_store.rs` — `Fact::TripCount.exact` field +
  serialize/deserialize (`"exact"` payload key; missing → `false`)
- `cli/src/dataflow.rs` — pass `exact` into `Fact::TripCount`; text
  output "(upper bound)" suffix
- `docs/decisions/induction-bounds-analysis.md` — amendment covering
  both changes
- `docs/planning/capability-extensions.md` — X10 row updated
- `docs/project-status.md` — dated entry appended

## Resume State

- Active task: none — session ended at a clean boundary after the PR
  merge.
- Exact next action: pick the next batch per the candidates below —
  prefer a `plan` or `research` session for the gated items, or find
  the next cheap `work` slice.

## What Remains — next-batch candidates

The cheap X10 producer/consumer slices and both actionable audit
observations are now exhausted. Remaining catalog items (unchanged
from the prior handoff, all deeper or gated):

- **X9** Go error idioms (`if err != nil`) — needs a non-CFG
  mechanism; producer depth decision
- **X12** payload bindings / user enums — `variant_refinements`
  payload-binding extension; user-enum extraction per language
- **X16** remainder — `reference`-fact joins are blocked: `Fact::
  Reference` carries no enclosing-function/entity attribution (only
  `file_path`/`row`/`col`), so test→reference joins need a producer-
  or fact-schema change first; `#[test]` attribute recognition needs
  a `Symbol` attribute schema change (SEMANTIC_SCHEMA_VERSION bump)
- **X19** public API/ABI surface — `Symbol` has no visibility field;
  per-language visibility model needed first
- **X21** bounded symbolic execution — solver choice is a research-
  backlog question
- **X28/X30** remainders — diagnostics-v2 `evidence`-keyed
  suppression / `CoverageGap` facts; gated on decision acceptance
- Roadmap 4.4 remainder — real sandboxing for `sandbox-required`
  plugins (WASM per the sandboxing research note); research/design-
  gated

These are `plan`/`research`-session material per the cadence doc —
the cheap `work` slices from the X10 arc and its audit are done.

## Where to Look

- Induction arc decisions: `docs/decisions/loop-induction-bounds.md`,
  `docs/decisions/induction-bounds-analysis.md` (amendment log is the
  canonical history; latest amendment covers `exact` + step guard)
- X10 catalog row: `docs/planning/capability-extensions.md` line 42
- Source: `core/src/dataflow.rs` — `loop_has_early_exit` (~`:3792`),
  `trip_count_bounds` (~`:3840`), `TripCountFact` (~`:3735`)
- Prior handoff:
  `docs/reports/handoff-2026-12-18-work-night-x10-exit-flip-tripcount.md`
- Audit whose observations this session resolved:
  `docs/audits/2026-12-18-prs385-387-x10-exit-flip-tripcount-batch-audit.md`

## Verification Performed

```bash
cargo test --workspace                                        # all green
cargo clippy --workspace --all-targets -- -D warnings         # clean
cargo fmt --all -- --check                                    # clean
./target/debug/strata dataflow /tmp/tc/t.c --analysis trip-count
# f: while (i<10){i++} → trip-count 10 (exact)
#   while (j<10){if(s>3)break;j++} → trip-count 10 (upper bound)
./target/debug/strata facts /tmp/tc/db.sqlite --type trip_count --json
# payloads carry "exact": true / false; pre-flag rows deserialize as false
```

CI: PR #390 all checks green, squash-merged as `62cc430`.

## Uncertainty / notes for next agent

- `loop_has_early_exit` treats any non-header edge leaving the loop
  region set as an early exit. Lowerings that route the guard-
  failure edge from a non-header block (e.g., latch-positioned
  conditions) would conservatively report `exact = false` — the safe
  direction, but worth knowing if a future producer shape yields
  surprising `upper bound` output.
- `exact` is computed only when `ind.region` is `Some`; producers
  that record inductions without regions (none today for the
  constant-step shapes) would always report inexact.
- `TripCountFact` remains store/`--json`-only; no `strata explain`
  or findings consumer reads `trip_count` facts yet.
- Audit observations 2 (`ind.step` precedence — latent ordering
  assumption) and 5 (recognizer-tail duplication across 6 frontends
  × 2 loop forms) remain open; both are maintainability notes, not
  defects.
