# Handoff — Kickoff Work Session (Findings Lifecycle + Eval Harnesses, Rounds 6–9)

## Task Summary

**What was the task?**
Autonomous `/kickoff night` work session: run the per-round loop over
the capability-catalog findings-lifecycle and evaluation-harness
queues (`docs/planning/capability-extensions.md`) plus the open
audit-finding queue, verify each increment, PR at round boundaries,
merge on green CI.

**What did you accomplish?**
Four rounds, four PRs — three merged, one pending at handoff time:

- **Round 6 (PR #309, merged `ee17529`):** AUDIT-CLI-004 fix —
  `core::dataflow::use_def_chains` now emits a chain for *every*
  definition (empty `uses` for defs reaching no use), so
  `dead_store`/`unused_variable` `derived_from` links resolve to a
  stored fact instead of 0 by construction. X35 remainder —
  `core::explain::link_debt` + `strata explain-debt` second section
  resolves every `derived_from` link in the store
  (`resolve_links`) and reports resolved/dangling counts per owning
  fact family with samples — link *correctness* now measured next to
  link *presence*.
- **Round 7 (PR #310, merged `5c85de7`):** AUDIT-CLI-003 fix —
  `core::workarounds` needles carry `Mode::{Anywhere,Anchored}`;
  bare-word suppression markers (`nolint`/`noqa`/`nosonar`/
  `noinspection`/`suppresswarnings`/`csoff`/`cson`) must begin
  comment content (after `directive_start` strips `/ * # - ! < > @`
  decoration); `checkstyle` replaced by `checkstyle.off`/`.on` +
  `CSOFF`/`CSON`; `:`-adjacent whitespace normalized so `gofmt:off`/
  `pylint : disable` hit. Residual: sentence-initial prose still
  hits — deferred to X36 measurement.
- **Round 8 (PR #311, merged `0181253`):** X36 first slice —
  `core::planted` expectation manifests (`[[expect]]`:
  file/analysis/fact/contains) + `cli::eval` +
  `strata eval <expect.toml> [--root DIR] [--min-recall F] [--json]`.
  Groups expectations by file, runs each `dataflow::ANALYSES` name
  through the real `cli::dataflow::run` pipeline into a per-file
  temp store, matches fact type + payload substring, reports
  HIT/MISS/ERROR with per-analysis recall. Fixture
  `tests/fixtures/planted-bugs/` = 23 hand-planted defects across
  rust/python/go/c/js; **baseline recall 18/23 (78.3%)** — the 5
  misses are documented coverage gaps (see Remaining). Decision
  `docs/decisions/planted-bug-eval.md`.
- **Round 9 (PR #312, OPEN at handoff):** X39 first slice —
  `core::disagree` (`DiagRef`/`Agreement`/`agreement()`) +
  `cli::disagree` + `strata disagree <db> [--json]`: positional
  `(file, row)` agreement between Strata-produced `diagnostic`
  facts and ingested `rustc`/`ruff`/`eslint` diagnostics; per-side
  totals + strata-only/external-only lists. Decision
  `docs/decisions/inter-analyzer-agreement.md`.

**Status:**
- [x] Complete through Round 9 pending PR #312 CI/merge
- [ ] Session stopped on context budget after four verified rounds

## What You Inspected

- `core/src/dataflow.rs` (`use_def_chains`, `unreachable_blocks`,
  `uninitialized_uses`, taint source/sink model)
- `core/src/explain.rs` (`provenance_debt`, `resolve_links`,
  `fact_ref` scheme)
- `core/src/workarounds.rs` (marker needle table, boundary matching)
- `core/src/ingest.rs` (rustc/ruff/eslint producers → `diagnostic`
  facts), `cli/src/ingest.rs`, `core/src/diagnostics.rs`
- `cli/src/dataflow.rs` (`DataflowOptions`, replace-on-rerun,
  `dataflow.parse` diagnostic producer)
- `core/src/corpus.rs`, `cli/src/corpus.rs` (manifest schema,
  baselines)
- `docs/planning/capability-extensions.md` queue state

## What You Changed

See PRs #309–#312. Key new surfaces:

- `strata eval <expect.toml>` — planted-bug recall harness
- `strata disagree <db>` — inter-analyzer positional agreement
- `strata explain-debt` — gained link-resolution section
- `tests/fixtures/planted-bugs/` — eval fixture corpus
- Decisions: `planted-bug-eval.md`, `inter-analyzer-agreement.md`

## Verification Performed

- `cargo fmt --check`, `cargo clippy --workspace --all-targets --
  -D warnings`, `cargo test --workspace` — clean on every round
- `strata eval tests/fixtures/planted-bugs/expect.toml` → 18/23
- `strata explain` resolves `fact:use_def_chain` premise links
- GitHub CI green on #309/#310/#311; #312 pending at handoff

## Remaining Work — Next Batch to Select

From `docs/planning/capability-extensions.md`:

- **PR #312**: wait for CI, merge (squash), delete branch.
- **X36 remainder**: mutation *generation* (`strata corpus mutate`,
  A16 machinery); planted-bugs misses could also feed analyzer fixes
  (below).
- **Analyzer gaps the eval harness now measures** (candidates for a
  work round):
  - `unreachable_blocks` only flags CFG-orphan blocks; dead
    statements after `return` in the same block are missed
    (3/3 planted expectations MISS).
  - `uninitialized_uses` requires ≥1 local `Definition`; C `int x;`
    and JS `let x;` declarations emit no def → variable not "local"
    → systematically missed (2/4 MISS).
- **X39 remainder**: semantic matching (rule-id/message similarity),
  typed finding families in the agreement report, disagreement
  corpus fixtures.
- **X37** cross-revision finding churn (speculative; LT6 partial +
  corpus baselines landed).
- **X34 remainder**: findings-delta PR comments.
- **X28 remainder**: file-path suppression scoping — still blocked
  on diagnostics-model `rule_id`.
- **X30** coverage maps — blocked on diagnostics-model `rule_id`.
- **X31** finding calibration labels — research session type.
- **Speculative**: X33 daemon, X41 MCP, X42 merge preview, X44
  NL→query, X45 change-plan payload.

## Deferrals Recorded

- X36 mutation generation deferred (eval/scoring slice landed).
- X39 semantic matching + typed-finding coverage deferred.
- AUDIT-CLI-003 residual: sentence-initial prose hits deferred to
  X36-measured precision/recall work.
- X30/X28-path-scoping remain blocked on `rule_id` (diagnostics v2).

## Where to Look

- Queue: `docs/planning/capability-extensions.md` (X-rows carry
  per-item status/gaps)
- Decisions: `docs/decisions/planted-bug-eval.md`,
  `inter-analyzer-agreement.md`
- Eval fixture + baseline: `tests/fixtures/planted-bugs/`
- Audit index: `docs/audits/findings-index.md` (AUDIT-CLI-003/004
  now Resolved; no open CLI findings remain from the
  findings-lifecycle batch)
