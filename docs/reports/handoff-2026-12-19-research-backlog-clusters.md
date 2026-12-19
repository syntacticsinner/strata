# Handoff: research session — backlog question clusters (2026-12-19)

## Task Summary

**What was the task?**
Autonomous `research` session (`/kickoff research`, medium effort, no
focus) per `docs/development/agent-session-types.md`: answer open
external questions from `docs/planning/research-backlog.md` and
`docs/risks-and-unknowns.md`, one coherent cluster per round.

**What did you accomplish?**
Six research notes answering or sharpening 15 backlog/unknown rows
across five rounds; all artifacts committed on per-round branches with
open PRs. Stop condition reached: remaining in-scope questions are
decision-acceptance-gated, internal-measurement-gated, or user-research
gated — no externally-answerable questions remain in near-term scope.

**Status:**
- [x] Complete (session scope; see deferrals below)

## Rounds and artifacts

| Round | Cluster | Note(s) | PR |
|---|---|---|---|
| 0 | Pending docs (pre-session) | `docs/decisions/concept-evidence-layers.md` + index/X52/concepts.md links — user-restored from stash, committed as `docs/concept-evidence-layers` | #405 |
| 1 | Plugin & execution | `research/wasm-plugin-runtime-options.md` — Wasmtime embed, core-WASM single-call ABI, Extism-style manifest (hash, memory cap, WASI denied); 3 backlog rows → Answered; added missing `plugin-runtime.md` decisions-index row | #404 |
| 2 | Storage/search/query | `research/search-substrate-tokenizers-and-projections.md` — unicode61 stays, index-time identifier splitting for camelCase gap, trigram dual-table only on measured need; explicit graph-projection triggers | #406 |
| 3 | Corpus/scale/reliability | `research/scale-budgets-and-large-project-handling.md` — peer-anchored budgets (lancet/Zoekt/repowise), ~1–2MiB file-cap + per-file budget + generated-preamble rules, failure/recovery Deferred | #407 |
| 4 | Security/release + lockfile residual | `research/release-versioning-policy-evidence.md` (SARIF/SCIP/LSP → six policy rules) + `research/bun-lockfile-format-status.md` (`bun.lockb` upstream-deprecated → detect-and-advise, no parser) | #409 |
| 5 | Declarative rule language | `research/declarative-rule-language-options.md` — Datalog-over-facts, non-recursive first (Angle), rules-as-data, no OO surface (QL trap); `risks-and-unknowns` "Analysis language design" → Resolved (direction) | #410 |

## What Remains (next batches, in priority order)

1. **Decision-acceptance gated** (human call, not research): promote
   `evidence-first`, `provenance-evidence-envelope`,
   `diagnostics-model`, `storage-normalization`,
   `plugin-payload-catalog`, `analysis-orchestration`,
   `loop-induction-bounds`, `induction-bounds-analysis`,
   `error-path-analysis`, `tsconfig-package-extends`,
   `fact-entity-id-relativization`, `concept-evidence-layers` (PR #405).
2. **Internal measurement gated:** corpus-scale FTS5/search benchmarks,
   `corpus run` wall-time/RSS vs the new scale-budget anchors,
   projection-trigger measurements.
3. **User-research gated:** latent developer needs (S1–S6), product
   wedge details, privacy/consent model.
4. **Consumer gated:** SCIP/Glean/Kythe adapter selection, change-plan
   payload, MCP/agent-facing surface ordering.
5. **Deferred triggers:** signed plugins (ecosystem demand),
   failure/recovery semantics (service mode), runtime evidence
   (LT7), non-code substrates (N4).

## Candidate work-session increments surfaced by research

- `[scan] max_file_bytes` + skip-visibility diagnostic (size_bytes is
  recorded but never gates parsing — verified `core/src/scan.rs`)
- `bun.lockb` detect-and-advise diagnostic (no parser — upstream
  deprecated)
- Identifier-aware `search_text` splitting for camelCase FTS5 recall
- WASM sandbox spike per `wasm-plugin-runtime-options.md` once
  `plugin-payload-catalog` is accepted
- Write the versioning policy into a decision record or compatibility
  doc per `release-versioning-policy-evidence.md`

## Notes for the next agent

- **Merge-order conflicts:** PRs #404/#406/#407/#409/#410 all append
  rows to `docs/research/README.md`'s index table and edit
  `research-backlog.md` — whichever merges later will need trivial
  table-conflict resolution (keep all rows).
- **User WIP observed mid-session:** the user popped the
  concept-evidence-layers stash, committed it via PR #405 path, worked
  on `fix/audit-core-001-suppresswarnings` (based on
  `research/scale-budgets`), and left `stash@{0}` ("round3-scale-budgets",
  fully-applied redundant stash — drop at user's discretion) plus an
  untracked audit file `docs/audits/2026-12-19-prs401-403-x18-x19-batch-audit.md`.
- **Cadence deferrals:** retro trigger (~5 sessions) not evaluable
  session-locally — deferred; audit trigger N/A (research session, no
  roadmap items completed); decision records drafted as Proposed only
  where conclusions enabled them (none required this session — all
  conclusions extended existing Accepted/Proposed positions).
- **Verification:** docs-only changes; Strata-state claims verified
  against `core/src/fact_store.rs`, `core/src/scan.rs`,
  `core/src/deps.rs`, `cli/src/main.rs`. No code built or tested.

## Where to Look

- Question queue: `docs/planning/research-backlog.md` (statuses
  refreshed through 2026-12-19 on the PR branches)
- Unknowns: `docs/risks-and-unknowns.md` (4 resolved 2026-12-19
  plan-session + 1 direction-resolved this session)
- Notes index: `docs/research/README.md`
