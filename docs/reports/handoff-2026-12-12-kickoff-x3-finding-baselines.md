# Handoff — Kickoff work session (large): X3 finding baselines

**Date:** 2026-12-12
**Session type/effort:** work / large (autonomous kickoff loop)
**Resume point:** Round 2 complete and merged. Next kickoff selects the
Round 3 batch — do not re-survey; the queue below is current.

## What shipped this session

### Round 1 (merged earlier, PR #290 → `a4f42b2`)

Three Rust CFG lowering precision fixes found by dogfooding the X1
`uninitialized-uses` analysis (self-scan 188 → 160 findings):

1. Flattened-subtree `let_declaration`/`for`/`let_condition`/`match_arm`
   patterns in `collect_uses` routed through `collect_pattern_uses` —
   pattern bindings no longer recorded as uses (phantom
   `?`-destructuring findings).
2. `gen_expr`'s `macro_invocation` arm now binds pending result defs —
   `let is_null = matches!(...)` no longer drops the def.
3. `build_closure` expression bodies route through `gen_expr` instead
   of flat `uses_of` — `|f| match f {...}` lowers properly, killing
   phantom capture uses.

### Round 2 (merged, PR #291 → `15661e1`) — capability X3 first slice

- `core::findings`: `FindingKey` (fact type + function + subject +
  qualifier; positions excluded), `FindingBaseline`
  (`strata-findings-baseline/1`), `diff_findings` multiset semantics.
  Finding families: `dead_store`, `unused_variable`,
  `unreachable_block`, `dead_branch`, `tainted_use`, `null_use`,
  `uninitialized_use`.
- `strata findings <facts.db>`: list (`--type` repeatable,
  `--function`, `--json`), `--record <path>`, `--baseline <path>` —
  baseline mode exits `FAILURE` on new findings (CI gate).
- Decision record `docs/decisions/finding-baselines.md`; also added
  missing `uninitialized-use-analysis` row to the decisions README
  index; corrected stale `strata-build-model/1` "blocked" note in
  `near-term-phase-2.md` (payload already landed via `cli::buildmodel`).

## Verification

`cargo build`/`test --workspace`/`clippy -D warnings`/`fmt --check` all
green locally and in CI (PR #291 checks passed). Manual smoke of the
record→baseline→gate flow verified (exit 0 unchanged, exit 1 on new).

## Completed vs remaining

X3 is a first slice. Remaining X3-adjacent work (all deferred in the
decision record):

- Two-live-store diff (`strata findings db-a --against db-b`) — the
  catalog's literal wording; `FindingKey` model supports it.
- `analyze`/`corpus run`-integrated gating flag.
- SARIF export (X4) can adopt `FindingKey` as `partialFingerprints`.
- Duplicate-row sensitivity: fact stores don't dedup across runs;
  intended usage is a fresh store per CI run.

## Next batch to select (Round 3)

From `docs/planning/capability-extensions.md` (status column is
current — re-check before selecting):

- **X4 SARIF export for findings** — natural follow-on to X3;
  `diagnostic` + analysis facts → SARIF 2.1.0. Check
  `docs/decisions/diagnostics-model.md` (Proposed) for `rule_id`
  expectations first.
- **X5 external-finding ingestion** (rustc JSON / ruff / eslint →
  `diagnostic` facts) — lifecycle cluster continuation.
- **X2 project-level dead-code/orphan detection** — `entities` + call
  graphs on one corpus project; needs an entry-point model decision.
- Roadmap items not yet surveyed this session: re-check
  `docs/development/implementation-roadmap.md` Phase 2 remainders and
  `docs/planning/near-term-phase-2.md` "Remaining" notes (Java Tier 3,
  TS module resolution, etc.).

Prior handoff queue items still open: F2 remainder (ambiguous — needs
scoping), D2 remainder (large), D6 item-5 continuation
(resource-lifecycle findings beyond I/O/allocation/lock).

## Cadence state

- Decision records landed this session: `finding-baselines.md`
  (X3), plus decisions-README index rows backfilled for
  `uninitialized-use-analysis`.
- Audit trigger: not fired this session (1 roadmap item); cumulative
  count since last scoped audit should be checked against
  `docs/development/agent-cadence.md` before the next batch closes.

## Where to look

- `core/src/findings.rs` — identity/diff model + unit tests
- `cli/src/findings.rs` — command + record/baseline gate + tests
- `cli/src/main.rs` `Some("findings")` arm (~line 3857) + usage block
- `docs/decisions/finding-baselines.md` — semantics + limitations
- `docs/planning/capability-extensions.md` — X-row status table
