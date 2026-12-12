# Agent Session Types

This document defines the **session types** the `kickoff` skill
(`.devin/skills/kickoff/SKILL.md`) supports. A session type determines *what kind
of work* an autonomous session does; an effort level determines *how much work
each round selects*.

Every session runs as **repeated rounds**: select a batch of work sized by the
effort level → complete it (verify, commit, PR at the boundary) → immediately
select the next batch. Completing a batch is never a stop condition — kickoff
means the loop continues until a real stop condition (below) is hit. Effort
levels size the **batch chosen per round**, not the session total; context
compression between tasks or rounds is allowed when state is durable and does
not end the session.

```
/kickoff [type] [effort] [focus]
```

- **type** — `work` (default), `research`, or `plan`
- **effort** — `small`, `medium` (default), `large`, `night`, or `auto`;
  batch size per round is defined per type below — never as a duration
- **focus** — optional hint (question, phase, subsystem, doc) narrowing the
  selection within the type

Effort levels describe the **size of each round's batch, never duration** —
agents cannot estimate time reliably, so levels are defined by how much work is
selected per round, not how long it takes. Each round's batch is a **minimum,
not a ceiling**: finish the batch fully before moving on, but keep going to the
next round rather than stopping. A session that stops while actionable scoped
work remains (other than via a documented blocker or forced runtime
termination after durable state is saved) has failed — silently ending after
one round is not a kickoff.

Audits are deliberately **not** a session type: `/audit <scale> [focus]` is a
single-purpose skill that already covers them. A `work` session may still *owe*
an audit via the cadence rules — that is a checkpoint inside the session, not
the session's goal.

## Rules shared by all session types

1. **Startup:** read `AGENTS.md`, `docs/project-status.md`, and the canonical
   docs for the session type (below). Check `.devin/skills/` for matching
   skills and invoke them.
2. **Autonomy:** do not ask the user questions; decide from the documentation.
   Architectural choices still produce decision records per
   [`../decisions/README.md`](../decisions/README.md).
3. **Cadence:** [`agent-cadence.md`](agent-cadence.md) applies to every session
   type — its triggers require the artifact or a recorded deferral.
4. **Docs freshness:** update the docs a session type's output invalidates, in
   the same commit — per the cadence doc's freshness table.
5. **Context continuity:** context compression between tasks or rounds is
   allowed and expected on long sessions. Before each task/round boundary,
   leave durable state in commits, roadmap/status docs, handoffs/session
   notes, or other persistent files — including explicit todo/done/next-step
   lists — so compression cannot lose work. If compression occurs, resume
   from those artifacts and continue. Never stop merely because context is
   nearly exhausted, and never let one task span a compression boundary.
6. **Stop conditions:** stop only when the type's scope is exhausted (no
   actionable items remain in scope), work is blocked on something only the
   user can provide, or the runtime cannot continue (forced termination) —
   never merely because a round's batch is done or context is nearly
   exhausted. Always end with a handoff per
   [`handoff-template.md`](handoff-template.md) saved to `docs/reports/`,
   listing produced artifacts, completed-vs-remaining work so the next session
   resumes without re-surveying, and any deferrals.
7. **Git:** follow [`../decisions/branching-strategy.md`](../decisions/branching-strategy.md)
   and the kickoff prompt's batching rules — local conventional commits per
   increment, PRs at coherent boundaries, never push to `main`.

## `work` — implementation sessions (default)

Roadmap execution. Canonical procedure:
[`agent-kickoff-prompt.md`](agent-kickoff-prompt.md) — follow it exactly,
including its startup procedure, autonomy rules, token-economy and
context-continuity rules, per-round loop, and stop conditions.

| Effort | Batch size per round |
|---|---|
| `small` | One increment within a roadmap item per round; verify; commit; then select the next item |
| `medium` | One complete roadmap item per round **plus** its remaining increments and adjacent same-phase items; verify per increment; one PR at the round boundary |
| `large` | A phase chunk per round — multiple roadmap items, a whole sub-phase, or a subsystem cut across items; batched PRs per round; milestone report at end |
| `night` | A large multi-item batch per round — several roadmap items plus next-phase starts where dependencies allow; cadence checkpoints enforced every 3–5 completed items; full handoff + report at session end |
| `auto` | Agent selects batch size by value/risk judgment each round; records selection rationale in the handoff |

## `research` — external-evidence sessions

Answer open external questions that unblock decisions or implementation.
This is the autonomous form of the `research` skill applied to a *queue* of
questions rather than a single one.

**Question sources, in priority order:**

1. `focus` argument, if it names a question or topic
2. [`../planning/research-backlog.md`](../planning/research-backlog.md) —
   `Open` and `Partially answered` rows, near-term before mid/long-term
3. [`../risks-and-unknowns.md`](../risks-and-unknowns.md) — `Unknown` entries
4. Open questions inside [`../decisions/`](../decisions/) records
5. Roadmap items whose Status annotations flag unresolved unknowns

**Per-question procedure** — follow
[`research-protocol.md`](research-protocol.md) exactly: check
[`../research/README.md`](../research/README.md) for existing notes first,
use primary sources, write the note in the protocol's format, update the
backlog status, and link decision records. When a conclusion enables a
decision, draft the record as `Proposed` (don't silently accept it).

| Effort | Batch size per round |
|---|---|
| `small` | One question per round |
| `medium` | A coherent cluster of 3–8 related questions per round (e.g., one full backlog section) |
| `large` | All open near-term backlog questions in scope per round, plus mid-term questions that gate them |
| `night` | Near-term, mid-term, and externally-answerable long-term backlog per round — may also resolve `Unknown`s in `risks-and-unknowns.md` |
| `auto` | Agent picks the question batch by decision-impact each round; records prioritization rationale in the handoff |

**Session output:** research notes, updated `research-backlog.md` statuses,
updated `risks-and-unknowns.md` where resolved, decision records drafted as
`Proposed` where conclusions enable them, index updates in
`docs/research/README.md`. A `large`/`night` research session should also
produce a short synthesis in `docs/reports/` summarizing what is now known,
what remains open, and which decisions are unblocked.

**Stop conditions:** the scoped questions are answered or explicitly deferred
(no questions remain in scope); remaining questions need access only the user
has; or the runtime cannot continue after durable state is saved — a completed
round's batch is not a stop. Handoff must list answered vs. deferred questions
and the next questions in priority order so the next session resumes without
re-surveying.

## `plan` — planning-and-reconciliation sessions

Keep the planning artifacts truthful: roadmap statuses, `docs/planning/*`,
decision candidates, and known-unknowns. This is the session type for the
"reevaluation" phases — fact-checking docs against code reality and replanning.

**Sources, in priority order:**

1. `focus` argument (e.g., a phase, a subsystem, a planning doc)
2. [`implementation-roadmap.md`](implementation-roadmap.md) — Status
   annotations vs. actual code state
3. [`../project-status.md`](../project-status.md) and
   [`../repository-map.md`](../repository-map.md) — drift from reality
4. [`../planning/`](../planning/) — master plan, horizon docs, backlog statuses
5. [`../audits/findings-index.md`](../audits/findings-index.md) — open findings
   that imply replanning

**Procedure:**

1. **Fact-check before writing.** Verify status claims against the code —
   grep/read evidence, run read-only commands. Never update a status you
   haven't verified; mark unverifiable claims as such.
2. **Reconcile:** update roadmap Status annotations, project-status,
   repository-map, and planning docs so implemented/proposed/experimental are
   correctly distinguished.
3. **Resolve or re-scope:** close resolved unknowns in
   `risks-and-unknowns.md`; re-scope roadmap items whose assumptions changed;
   defer items explicitly rather than silently dropping them.
4. **Surface decision candidates:** list architectural choices the evidence now
   supports, and draft decision records as `Proposed` for the significant ones
   (per cadence rules). Do not accept decisions on the user's behalf.
5. **Report:** `medium`+ sessions write a planning report to `docs/reports/`
   covering what was verified, what changed, open decision candidates, and
   recommended next work.

| Effort | Batch size per round |
|---|---|
| `small` | One planning doc or one roadmap section reconciled per round |
| `medium` | One phase or subsystem end-to-end per round, including adjacent stale docs it touches (status + planning docs) |
| `large` | Full planning refresh per round: roadmap, project-status, repository-map, all horizon docs, findings index |
| `night` | `large` plus restructuring proposals for **every** phase whose assumptions failed evidence per round — as `Proposed` decision records, not silent rewrites |
| `auto` | Agent decides which planning surface to reconcile each round — most stale or most decision-relevant first |

**Stop conditions:** planning docs are consistent with verified code state for
the scoped area and no further drift is detectable (or the remaining drift
requires user judgment); forced runtime termination is a stop only after
durable state is saved — handoff lists verified-unchanged vs. updated vs.
blocked items and the next planning surface to check.

## Choosing a session type

| You want... | Type |
|---|---|
| Code written, features built, roadmap items completed | `work` |
| External facts gathered to unblock a decision | `research` |
| Docs checked against reality, roadmap replanned, phase boundaries redrawn | `plan` |
| A scoped audit of code/docs/process | `/audit` skill directly |

When in doubt between `research` and `plan`: if the gap is *external knowledge*
(API behavior, prior art, ecosystem facts) it's `research`; if the gap is
*internal consistency* (docs vs. code, stale statuses, open findings) it's
`plan`.

## Relationship to other docs

- [`agent-kickoff-prompt.md`](agent-kickoff-prompt.md) — canonical procedure
  for `work` sessions
- [`agent-cadence.md`](agent-cadence.md) — artifact cadence and docs freshness
  rules applying to all types
- [`research-protocol.md`](research-protocol.md) — per-question procedure for
  `research` sessions
- [`implementation-planning.md`](implementation-planning.md) — planning
  template used by `plan` sessions and `work` increments
- [`../planning/research-backlog.md`](../planning/research-backlog.md) — the
  question queue `research` sessions draw from

## Last updated

2026-12-12
