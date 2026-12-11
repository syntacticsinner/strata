# Handoff — research session (auto effort), 2026-12-11

## Task Summary

**What was the task?**
Autonomous `research` session via `/kickoff research auto` — pick open
external questions by decision-impact and answer them per
`docs/development/research-protocol.md`.

**What did you accomplish?**
Selected the two highest-decision-impact near-term backlog questions — the
TypeScript semantic-producer shape and the C/C++ libclang tier evaluation —
and answered both with fresh primary-source research (the TypeScript 7
native port and 7.1 API RC changed the landscape days before this session).
Produced two research notes, one Proposed decision record, and updated all
tracking indexes. Also corrected a stale backlog row (query API contract)
verified against an Accepted decision.

**Status:**
- [x] Complete

## Question selection rationale (auto effort)

Priority order per `agent-session-types.md`: focus (none) → near-term
backlog → risks/unknowns → decision-record open questions → roadmap
unknowns. Chosen:

1. **TypeScript producer shape** — gated the deferred "optional
   TypeScript-Compiler-API producer" in `next-frontend-depth.md`; time-sensitive
   because TS 7.0 shipped 2026-07 and the 7.1 API RC landed 2026-12-04.
2. **C/C++ libclang evaluation** — completed the last open piece of the
   compile-DB-first ordering question; determines whether the gated libclang
   spike is worth running on corpus evidence.

Deferred: all other near-term Partially-answered rows await *decision
acceptance* or *internal implementation*, not external research; mid/long-term
Open rows (LSP complement strategy, performance budgets, release policy) are
lower decision-impact for the current Phase 2 gates. `risks-and-unknowns.md`
Unknowns are mostly internal/design questions not externally answerable.

## What You Inspected

**Files examined:**
- `docs/development/agent-session-types.md`, `agent-cadence.md`,
  `research-protocol.md`, `handoff-template.md` — session procedure
- `docs/planning/research-backlog.md` — question queue and statuses
- `docs/risks-and-unknowns.md` — externally-answerable Unknowns
- `docs/project-status.md`, `docs/development/implementation-roadmap.md` —
  current implementation state and gated work
- `docs/decisions/next-frontend-depth.md`,
  `docs/decisions/structured-query-results.md` — prior decisions and status
- `docs/research/frontend-and-search-substrate-options.md`,
  `docs/research/README.md` — existing coverage to avoid duplication

**External sources (accessed 2026-12-11):**
- devblogs.microsoft.com TypeScript 7.0 announcement
- microsoft/TypeScript#64709 (7.1 API status/versioning plan)
- microsoft/typescript-go API client architecture + `api/async/api.ts`
- TypeScript wiki "Standalone Server (tsserver)"
- clang.llvm.org LibClang docs, doxygen (Index.h, TranslationUnit flags)
- llvm-project PR #67928, LLVM discourse threads on libclang template gaps
- crates.io `clang-sys` 1.9.1 docs

## What You Changed

**Files created:**
- `docs/research/typescript-semantic-producer.md` — hybrid answer; plugin-
  subprocess producer on TS 7 API client
- `docs/research/cpp-libclang-semantic-tier.md` — libclang viable, corpus-
  gated, coverage ceilings documented
- `docs/decisions/typescript-semantic-producer.md` — Proposed decision:
  producer = plugin on `typescript/sync`, `strata-facts/1` output,
  plugin provenance, TS 6 adapter deferred
- `docs/reports/handoff-2026-12-11-research-session.md` — this file

**Files modified:**
- `docs/research/README.md` — index rows + evidence basis for both notes
- `docs/planning/research-backlog.md` — TS row → Answered; C/C++ compile-DB
  row → Answered; stale "query API" row Open → Answered (verified
  `structured-query-results` Accepted + implemented); completed-notes table
- `docs/decisions/next-frontend-depth.md` — added libclang note to evidence
  links, cross-linked the new TS decision, bumped last-updated

**Dependencies added:** none. **Config changes:** none.

## Cadence artifacts

- Research notes: produced (2) — required for external-unknown triggers.
- Decision record: produced as **Proposed** (`typescript-semantic-producer.md`)
  — conclusions enable a decision; not accepted on the user's behalf.
- Backlog/index freshness: updated in the same commit set.
- `risks-and-unknowns.md`: no status changes — the libclang finding informs
  but does not resolve "Compiler integration instability" (still Open).
- Deferrals: none required; all scoped questions answered.

## What Remains / Where to Look

- **Next research candidates** (unchanged queue): near-term Partially
  answered rows now mostly await decision acceptance, not research — see
  `docs/planning/research-backlog.md`. Mid-term Open rows: LSP/editor
  complement strategy, performance budgets, large-project handling,
  storage/scale decision, release/versioning policy.
- **Decision to review:** `docs/decisions/typescript-semantic-producer.md`
  (Proposed) and the still-Proposed `next-frontend-depth.md` — both need
  user acceptance before implementation.
- **Implementation gate:** the TS producer and libclang spike are both
  corpus-evidence-gated per `next-frontend-depth.md`; run `strata corpus`
  pilots before building either.

## Uncertainty

- TS 7.1 API is RC-stage; stable expected ~2 weeks out. The Proposed
  decision depends on the client-library surface, which upstream commits to
  backward-compatibility only from 7.1 stable.
- Claim that TS 7 ships no standalone `tsserver` binary is from a secondary
  source; irrelevant to the decision (LSP rejected as producer interface
  regardless) but noted in the research note.
- libclang template-argument degradation evidence includes a 2018 community
  source; structural gaps (instantiation traversal, value template args)
  confirmed by still-open upstream work as of 2026-03.

## Verification Performed

Docs-only session — no code changed, so no build/test run required. Verified:
- All internal links resolve to existing files (notes, decisions, backlog).
- Backlog statuses match the evidence cited (decision record statuses read
  directly, not assumed).
- `git status` reviewed; only session artifacts committed (pre-existing
  uncommitted work from prior sessions left untouched).

## Commits

See `git log` — research docs committed separately from the unrelated
dirty tree (`cli/`, `core/`, `.devin/` changes from prior sessions).
