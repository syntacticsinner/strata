# Planning Report — Roadmap and Planning Consistency

**Session type:** `plan` (medium effort)
**Focus:** roadmap and planning consistencies
**Date:** 2026-12-11
**Branch:** `feature/agent-dev-support`

## Scope

Fact-check planning docs against code reality per
`docs/development/agent-session-types.md` (`plan` procedure), reconcile
drift, surface decision candidates, and record verified-unchanged vs.
updated vs. blocked items. Trigger context: the same-day
[`state-of-strata-2026-12-11.md`](state-of-strata-2026-12-11.md) report's
Part 7 findings (F1–F7) had just been fixed in the working tree but the
planning docs had not caught up, and a broader doc-drift sweep was needed.

## What was verified against code

| Claim surface | Evidence checked | Result |
|---|---|---|
| Data-flow analysis count | `cli/src/main.rs` `--analysis` list, `core::dataflow` engines | **13 analyses** (was documented as 6/8/10/12 in different places) |
| CFG-lowering language coverage | `frontends/src/{rust,python,go,c,cpp,js,ts,java}/cfg.rs` | **8 lowerings** (cpp shares `c::cfg` builder; java has its own) |
| Call-edge entity-id relativization (state-report F1) | `core::entity::relativize_entity_id`, `cli::calls::store_call_edges` `rel_base`, `cli::analyze` | Implemented; `call_edge`/`call_candidate` endpoints now join `entities`/`concepts`/`diff` ids |
| `[analysis] enabled` gating (F2) | `cli::analyze` per-pass `engine_disabled` checks | Implemented |
| `deps` engine family (F3) | `core::config::KNOWN_ENGINES`, `cli::main` gating | `"deps"` registered as its own family |
| `concept_override` consumption (F4) | `cli::concepts::{OverrideMap,overrides_from_facts,load_overrides,apply_overrides}`, `strata concepts --db`, `strata query --db` | Implemented; inferred `concept_classification` facts never mutated |
| Version/capability KB breadth (F5) | `core::versions` (package.json/pom.xml/gradle/compile_commands/CMake detection), `core::capabilities::FEATURES` | Extended to JS/TS/Java/C/C++ ecosystems |
| `.strata/` ignore + `--db` parent creation (F6) | `.gitignore`, `cli::analyze` | Implemented |
| CLI usage text (F7) | `cli/src/main.rs` usage strings | Refreshed (full extension lists, `query --db`) |
| Corpus manifest counts | `corpus/manifest.toml` | 12 entries, 9 enabled, 3 disabled — docs said "eight pilots" |
| Closure-capture use recording | `frontends/src/{java,cpp,c}/cfg.rs` | All 8 lowerings emit capture uses (Java/C++ added after AUDIT-SELF-002) |
| Corpus runner/manifest status | `core::corpus`, `cli::corpus`, `corpus/baselines/` | Manifest Accepted; runner + baselines exist (mid-term M4 and research-backlog rows were stale) |
| Java frontend status | `frontends::java`, `java_project`, `java::cfg`, `tests/fixtures/java-sample/` | Landed Tier 1–2 + call graph + CFG (research-backlog row was stale) |

## What changed (docs reconciled)

- `docs/project-status.md` — "all six" → "all eight" frontend/lowering
  claims; "six shared analyses" → "thirteen"; stale `dataflow` usage
  extension list completed; capture-recording bullet extended to C++/Java.
- `docs/repository-map.md` — analysis/CLI inventory counts corrected
  (done earlier in session; verified consistent).
- `docs/development/implementation-roadmap.md` — 2.2 status block:
  "twelve" → "thirteen" analyses; added the missing `taint-analysis`
  (13th) bullet; "all six"/"all seven" lowerings → "all eight";
  fact-id relativization noted under 2.3.
- `docs/planning/near-term-phase-2.md` — 2A/2C/2E/2F/2G/2H "Current state"
  sections rewritten for landed items (F5 human confirmation, entity
  profiles, E1–E5 storage slices, F1/F3/F4/F6 concept work, `strata
  analyze`, corpus runner); corpus count corrected to 9 enabled/12 entries.
- `docs/planning/mid-term-phase-3-4.md` — M1 "Current state" updated for
  `strata-result/1`/`strata-error/1`/pagination; M4 research basis updated
  (manifest + runner + baselines exist).
- `docs/planning/master-plan.md` — "Before more Phase 2 breadth" gates
  annotated: schema-version, entity-identity, normalized-columns, and
  Maven/Gradle items resolved/partially resolved.
- `docs/planning/long-term-vision.md` — LT frontend list → eight;
  analysis-order list marks unused/unreachable and taint as landed;
  agent-surface and storage "Current state" sections updated for
  `strata-result/1`, FTS5, and recursive-CTE reach.
- `docs/planning/integration-contracts.md` — "six frontends" → eight;
  "eight analyses" → thirteen; diagnostics paragraph → eight frontends.
- `docs/planning/research-backlog.md` — Java row → Answered by
  implementation; corpus manifest/runner rows → Answered/updated.
- `docs/architecture/analysis-engines.md` — implemented-engine list
  completed (13 engines, `java::cfg` added); evidence basis refreshed.
- `docs/architecture/representations.md` — `SemanticFile` description,
  CFG/data-flow "Current implementation" paragraphs, concepts paragraph
  updated; date bumped.
- `docs/architecture/storage-and-query.md` — `FactStore` "Current
  implementation" paragraph rewritten for migrations, normalized columns,
  FTS5, reachability, pagination; date bumped.
- `docs/architecture/overview.md` — evidence-basis implementation list
  updated; date bumped.
- `docs/decisions/entity-identity.md` — "current five languages" context
  annotated (now eight frontends).
- `docs/decisions/README.md` — added `fact-entity-id-relativization` row;
  corrected `corpus-manifest` status (Proposed → Accepted, pilot count).
- `docs/audits/findings-index.md` — AUDIT-SELF-002 follow-up updated to
  all eight lowerings.
- New decision record: `docs/decisions/fact-entity-id-relativization.md`
  (**Proposed**) documenting the F1 store-time relativization contract.

## Verified unchanged

- `docs/planning/project-dreaming-synthesis.md`, `docs/planning/README.md`
  — exploratory/historical artifacts; no current-state claims to fix.
- `docs/architecture/{concepts,cross-language,payload-catalog,frontend-model}.md`
  — already current (concepts.md covers relations v1, suites, overrides;
  payload-catalog covers `strata-diagnostics/1`/`strata-result/1`).
- `docs/decisions/*` other than `entity-identity.md` — historical records;
  context-at-decision-time wording left intact.
- `docs/repository-map.md` dated changelog entries — historical log
  entries correctly describe state at their dates.
- `docs/risks-and-unknowns.md` — risk/unknown framing still accurate; no
  resolved unknowns found requiring closure this pass.

## Code changes completed this session

The F1–F7 working-tree batch (uncommitted at session start) was finished
and verified: test call-site signature updates in `cli/tests/integration.rs`
and `cli/src/concepts.rs` tests, `cargo fmt` normalization, and a
`#[allow(clippy::too_many_arguments)]` on `store_call_edges` (repo
convention). Full `/verify` suite: **PASS** — `cargo build --workspace
--all-targets`, `cargo test --workspace` (all suites ok, 0 failures),
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all
-- --check`.

## Open decision candidates

1. **`fact-entity-id-relativization.md` (Proposed, drafted this session)**
   — accept or amend the store-time repo-relative entity-id contract
   before `canonical-build-model.md` lands; the two must not drift.
2. **`canonical-build-model.md` (Proposed, pre-existing)** — still the
   largest Phase-2 architectural gate; F1's fix means BuildProject should
   adopt the relativization contract deliberately.
3. **Corpus-scale performance** — nine pilot baselines exist; whether
   SQLite FTS5/recursive-CTE suffice at larger scale remains unmeasured
   (research-backlog open rows).
4. **`evidence-first` / `provenance-evidence-envelope` promotion** —
   envelope is implemented; promotion decision still open
   (research-backlog row).

## Recommended next work

- Accept/reject the new Proposed decision record; if accepted, note it in
  `canonical-build-model.md` scope.
- `work` session candidate: remaining near-term 2G gaps (persistent
  plugin protocol, remaining payload catalog entries, watch mode) or
  2H corpus benchmark deepening.
- `plan`/`large` follow-up: the dated changelog sections in
  `project-status.md`/`repository-map.md` accumulate stale counts over
  time; consider whether a periodic "current counts" summary block would
  reduce future reconciliation cost.

## Deferrals

- No audits run this session (plan type; findings-index already current).
- `risks-and-unknowns.md` untouched — no entries resolved or newly
  evidenced by this pass.
- Historical decision-record context wording intentionally preserved.
