# Handoff — 2026-12-19 — Plan Session: Planning-Docs Reconciliation

## Task Summary

**What was the task?**
Autonomous `plan` session (`/kickoff plan night extra large`, focus "extra large and long"): fact-check planning docs against code reality per `docs/development/agent-session-types.md`, applied across `docs/development/implementation-roadmap.md`, `docs/risks-and-unknowns.md`, `docs/planning/*`.

**What did you accomplish?**
One PR, **#399** (squash-merged as `02c1fb5`), three commits on `docs/plan-reconcile-roadmap-risks`:

- `056a12e` — roadmap Status annotations verified against code (2.1 "Mostly complete", 2.2 26-analysis note, 2.3/2.4/2.6/2.7 annotations, Phase-3 LSP/graph-explorer/web-UI marked "Not started (verified 2026-12-19)", dated log entry); `risks-and-unknowns.md` — four Unknowns resolved with evidence (storage = SQLite+ContentCache no graph DB; compiler priorities = 8 frontends landed; concept representation = `core::concept_file` TOML; graph DB vs indexes = indexes over SQLite).
- `078dbdb` — dated "Progress since this plan" addenda in `near-term-phase-2.md` (Phase 2 exit assessment) and `mid-term-phase-3-4.md` (M1–M8 progress + Phase 3 precondition check — met); `integration-contracts.md` reconciliation (§1 reference facts landed, §5 schema v7 + attributes/visibility, §6 ~20 analyses not 13, §10 pagination list + `api`, §12 `rule_id` landed, §13 corpus state, evidence basis re-verified 2026-12-19).
- `9dab0f6` — `capability-extensions.md` X2 row (visibility roots landed — remainder now `#[no_mangle]`/`pub use`), `README.md` last-updated bump.

**Status:**
- [x] Complete

## What You Inspected

**Files examined:**
- `docs/development/implementation-roadmap.md`, `docs/risks-and-unknowns.md` — Status annotations and Unknowns vs code
- `docs/planning/{near-term-phase-2,mid-term-phase-3-4,integration-contracts,capability-extensions,research-backlog,master-plan,performance-and-efficiency,README,project-dreaming-synthesis}.md` — full fact-check sweep
- `core/src/dataflow.rs` (`ANALYSES` = exactly 26 entries; ~22 `pub fn` analysis entry points incl. `effect_analysis`), `core/src/fact_store.rs` (`Fact` enum = 46 variants; normalized columns caller/callee/function/name/concept/module/ecosystem/diag_kind), `core/src/semantic_model.rs` (`SEMANTIC_SCHEMA_VERSION` history v2–v7), `core/src/diagnostics.rs` (`rule_id` field + `with_rule_id`), `cli/src/main.rs` (usage lines — ~35 commands incl. `api`, `dossier`, `bundle`, `impact`, `test-impact`, `clusters`, `workarounds`, `disagree`, `eval`, `ingest`, `oracles`, `explain`/`explain-debt`, `passes`, `corpus`), `corpus/manifest.toml` (13 entries, 3 `enabled = false` → 10 enabled: 9 language pilots + adversarial polyglot), `docs/decisions/*.md` status fields (provenance-evidence-envelope, storage-normalization, plugin-payload-catalog, diagnostics-model, typescript-semantic-producer, next-frontend-depth all still **Proposed** — backlog "awaiting acceptance" claims verified accurate)

**Documentation read:**
- `docs/development/agent-session-types.md`, `agent-kickoff-prompt.md`, `agent-cadence.md` — session procedure
- `docs/development/handoff-template.md` — this document

**Areas investigated:**
- `docs/planning/` — every doc fact-checked; `long-term-vision.md` and `project-dreaming-synthesis.md` are aspirational/exploratory (no verifiable claims to reconcile); `research-backlog.md` statuses verified current against decision-record statuses; `performance-and-efficiency.md` landed-status log current through eleventh batch (B1–B8 except re-scoped B6)

## What You Changed

**Files modified (all in PR #399):**
- `docs/development/implementation-roadmap.md` — verified Status annotations + dated log entry
- `docs/risks-and-unknowns.md` — four Unknowns resolved with code evidence
- `docs/planning/near-term-phase-2.md` — "Progress since this plan (through 2026-12-19)" addendum; corrected fact-family count to 46; Last updated → 2026-12-19
- `docs/planning/mid-term-phase-3-4.md` — same-style addendum; M1–M8 progress + Phase 3 precondition check; Last updated → 2026-12-19
- `docs/planning/integration-contracts.md` — seven stale "Current state"/"Status" sections refreshed (§1, §5, §6, §10, §12, §13, evidence basis)
- `docs/planning/capability-extensions.md` — X2 remainder column; Last updated → 2026-12-19
- `docs/planning/README.md` — Last updated → 2026-12-19

**Files created:**
- `docs/reports/handoff-2026-12-19-plan-planning-reconciliation.md` — this file

## Resume State

**Current position:**
- Active task/increment: none — plan session scope exhausted at a merged `main` boundary
- Exact next action: none required; recommend `/kickoff work` for the next implementation round or `/kickoff research` for open backlog questions
- Todo/done state: all planning docs fact-checked and reconciled; PR #399 merged; handoff committed

**Durable state already written:**
- [x] Roadmap/status docs updated through the 2026-12-19 reconciliation
- [x] Session notes/handoff updated (this file)
- [x] Deferrals/blockers recorded (none — no blockers this session)

**Compression safety:**
- [x] Current task is checkpointed at a verifiable boundary (merged PR, clean `main`)
- [x] No in-progress task is expected to span context compression
- [x] Next agent should reread `docs/development/implementation-roadmap.md` + `docs/planning/capability-extensions.md` before selecting the next batch

## What Remains

**Unfinished work:**
- None for this session — the plan-type fact-check pass covered every planning doc with verifiable claims.

**Known issues:**
- None introduced (docs-only change).

**Technical debt:**
- `integration-contracts.md` "Proposed contract" sections intentionally retain forward-looking items (entity UIDs, diagnostics v2, scheduler, sandboxing) — these are plans, not staleness.
- Five decision records remain **Proposed** awaiting acceptance: `provenance-evidence-envelope`, `storage-normalization`, `plugin-payload-catalog`, `diagnostics-model`, `typescript-semantic-producer`, `next-frontend-depth` — backlog statuses already reflect this; acceptance is a user/maintainer call.

**Follow-up tasks:**
- [ ] `/kickoff work` next round candidates (unchanged from prior handoff): X16 `reference`-fact joins (consumer-side join of `reference` facts into test-impact/dead-code precision), X12 payload bindings, X9 Go error-idiom non-CFG mechanism, X21 symbolic execution (solver research first), X28/X30 remainders, roadmap 4.4 sandboxing
- [ ] `/kickoff research` candidates from `research-backlog.md`: open items include LSP-vs-query-service ordering details, performance budgets, large-project handling, storage/scale decision trigger, rule-language design

## Where to Look

**For the next person working on this:**
- Start here: `docs/development/implementation-roadmap.md` — canonical queue with verified Status annotations
- Key files: `docs/planning/capability-extensions.md` (X1–X51 catalog, current through 2026-12-19), `docs/planning/integration-contracts.md` (refreshed current-state sections), `docs/risks-and-unknowns.md` (four resolved, five remain open)
- Related decisions: `docs/decisions/symbol-visibility.md`, `docs/decisions/dead-code-entry-points.md`, `docs/decisions/references-and-external-symbols.md`
- Related research: `docs/research/` notes linked from `research-backlog.md`

**For understanding the context:**
- Background: prior handoff `docs/reports/handoff-2026-12-19-work-night-x16-x19-api.md`
- Architecture: `docs/architecture/overview.md`
- Prior work: PRs #392–#399 (X16/X19/api implementation arc + this reconciliation)

## Verification Performed

**Tests run:**
- None — docs-only change; CI (`build, test, clippy, fmt`, `cargo deny`, `conventional PR title`, `unused dependencies`) ran on PR #399 and passed before squash-merge.

**Results:**
- All CI checks passed on PR #399 (4/4 green)
- `git status` clean on `main` at `02c1fb5`

**Manual checks:**
- [x] `ANALYSES` count = 26 verified against `core/src/dataflow.rs`
- [x] `Fact` enum variant count = 46 verified against `core/src/fact_store.rs`
- [x] Corpus enabled entries = 10 (9 pilots + adversarial) verified against `corpus/manifest.toml`
- [x] Decision-record statuses spot-checked — backlog "awaiting acceptance" claims accurate
- [x] All CLI command names cited in mid-term addendum verified against `cli/src/main.rs` usage lines

## What You Learned

**Surprises or discoveries:**
- `Fact` enum has 46 variants, not ~30 — near-term addendum initially undercounted; corrected before merge.
- `integration-contracts.md` had seven independently stale sections (§1, §5, §6, §10, §12, §13) — the doc's per-section "updated" dating made targeted refresh tractable.
- `research-backlog.md` and `performance-and-efficiency.md` were already current — the 2026-12-09/12-13 reconciliation notes and landed-status logs did their job.

**Things that didn't work:**
- None.

**Process improvements:**
- The per-section `(updated YYYY-MM-DD)` convention in `integration-contracts.md` proved effective for surgical fact-checking — worth keeping.

## Uncertainty

**What you couldn't verify:**
- `long-term-vision.md` / `project-dreaming-synthesis.md` internal consistency — treated as aspirational docs; no verifiable claims were checked line-by-line.
- Whether "Phase 3 entry preconditions are met" will hold after the next implementation round — the check is dated 2026-12-19 and code moves fast.

**Assumptions made:**
- "~20 named analyses" in §6 counts `pub fn` analysis entry points in `dataflow.rs` (22 found); the doc phrasing uses "~" deliberately.
- Decision records marked Proposed are intentionally un-accepted; no action taken to promote them.

**Open questions:**
- Should any of the six Proposed decision records be promoted to Accepted? — maintainer call, flagged in risks/unknowns-adjacent docs.

## Risks

**Risks introduced:**
- None — documentation-only changes, all claims verified against code before writing.

**Existing risks this affects:**
- None materially; the reconciliation reduces doc-vs-code drift risk for future planning sessions.

## Documentation Updates

**Documentation created:**
- `docs/reports/handoff-2026-12-19-plan-planning-reconciliation.md` — this file

**Documentation updated:**
- `docs/development/implementation-roadmap.md`, `docs/risks-and-unknowns.md`, `docs/planning/{near-term-phase-2,mid-term-phase-3-4,integration-contracts,capability-extensions,README}.md` — see What You Changed

**Documentation that needs updating:**
- None identified — the planning-doc surface was fully swept this session.

## Commits

**Commit messages:**
```
02c1fb5 - docs(planning): reconcile roadmap statuses + resolve four unknowns (#399)
```
(PR #399 squash-merged three branch commits: `056a12e`, `078dbdb`, `9dab0f6`)

**Branch:**
`main` (branch `docs/plan-reconcile-roadmap-risks` deleted on merge)
