# Agent Session Types

This document defines the **session types** the `kickoff` skill
(`.devin/skills/kickoff/SKILL.md`) supports. A session type determines *what kind
of work* an autonomous session does; an effort level determines *how big each
task is*.

Every session runs as **repeated rounds**. A **round** is a batch of **2–4
tasks** chosen at the round's start; the size of each individual task is set by
the effort level. Each task is completed fully (verified, committed; PR at the
round boundary where the type calls for one), then the next task starts. A
session targets **5–10 rounds**, with the exact count depending on the effort
level — smaller tasks need more rounds to fill a session, larger tasks fewer.
Completing a round is never a stop condition — kickoff means the loop continues
until a real stop condition (below) is hit. Context compression/reset is
allowed **between rounds or between tasks** — never in the middle of a task —
and must leave all important state durable (commits, docs, the session handoff
file) so nothing is lost.

```
/kickoff [type] [effort] [focus]
```

- **type** — `work` (default), `research`, or `plan`
- **effort** — `small`, `medium` (default), `large`, `night`, or `auto`;
  task size is defined per type below — never as a duration
- **focus** — optional hint (question, phase, subsystem, doc) narrowing the
  selection within the type

Effort levels describe the **size of each task, never duration** — agents
cannot estimate time reliably, so levels are defined by how much work one task
covers, not how long it takes. Each task and each round's batch is a
**minimum, not a ceiling**: finish the task fully before moving on, and keep
going to the next round rather than stopping. A session that stops while
actionable scoped work remains (other than via a documented blocker or forced
runtime termination after durable state is saved) has failed — silently ending
after one round is not a kickoff.

**Never stop because context looks small.** Do not inspect, estimate, or
reason about remaining token/context budget as a reason to wrap up, shorten
scope, or end the session. Context compression between tasks or rounds is the
mechanism for long sessions; the correct response to a filling context is to
checkpoint durable state and continue — not to stop.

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
5. **Context continuity:** context compression/reset between tasks or rounds
   is allowed and expected on long sessions — never in the middle of a task.
   Before each task/round boundary, leave durable state in commits,
   roadmap/status docs, the session handoff file, or other persistent files —
   including explicit todo/done/next-step lists — so compression cannot lose
   work. If compression occurs, resume from those artifacts and continue.
   **Never stop merely because context is nearly exhausted** — do not use
   remaining context budget as a stop signal or a reason to shrink scope.
6. **Session handoff as working document:** kickoff sessions maintain their
   handoff file (`docs/reports/handoff-YYYY-MM-DD-<slug>.md` per
   [`handoff-template.md`](handoff-template.md)) as a **living document** —
   create it in the first round and update it at every task/round boundary
   with what changed, what's done, and what's next, committing updates at
   round boundaries. It must always be current enough that a fresh agent could
   resume from it alone after compression. On stop it becomes the final
   handoff — see the template's kickoff-session section.
7. **Task timing log (local, gitignored):** after completing each task, append
   one line to `.devin/local/task-timings.md` (gitignored — never commit it):
   date, session type, effort, approximate wall-clock duration, and a short
   task description. Before sizing a round's tasks, skim recent entries for
   the same effort level to calibrate what "one task" means in practice. This
   file is per-checkout reference data, not a shared artifact.
8. **Stop conditions:** stop only when the type's scope is exhausted (no
   actionable items remain in scope), work is blocked on something only the
   user can provide, or the runtime cannot continue (forced termination) —
   never merely because a round's batch is done, because context looks
   nearly exhausted, or because the session has run its target number of
   rounds while scoped work remains. Always end with the handoff (already
   maintained as the working document) listing produced artifacts,
   completed-vs-remaining work so the next session resumes without
   re-surveying, and any deferrals.
9. **Blocking small fixes:** the effort level sizes planned tasks, not
   emergencies. If work in progress reveals a **small fix that is required to
   continue** — a build break, a failing test blocking verification, a missing
   fixture, a trivial bug in the path you're on — do it immediately as a
   small out-of-band increment regardless of effort level: scope it minimally,
   verify it, commit it, record it in the handoff, then resume the interrupted
   task. This exception exists only for fixes that block the current work —
   it is not license to do unrelated small tasks early or to let small work
   displace planned tasks. If the "small fix" turns out to be large, treat it
   as its own properly-sized task instead.
10. **Git:** follow [`../decisions/branching-strategy.md`](../decisions/branching-strategy.md)
   and the kickoff prompt's batching rules — local conventional commits per
   increment, PRs at coherent boundaries, never push to `main`.

## `work` — implementation sessions (default)

Roadmap execution. Canonical procedure:
[`agent-kickoff-prompt.md`](agent-kickoff-prompt.md) — follow it exactly,
including its startup procedure, autonomy rules, token-economy and
context-continuity rules, per-round loop, and stop conditions.

Each round selects **2–4 tasks** of the effort's size; each task is completed
fully before the next starts, and the round closes at a coherent boundary
(verify per task/increment; PR at the round boundary for `medium`+).

| Effort | Task size | Rounds per session |
|---|---|---|
| `small` | One increment within a roadmap item (verify; commit) | 8–10 |
| `medium` | One complete roadmap item (verify per increment; PRs at round boundary) | 7–9 |
| `large` | A coherent multi-item chunk — several related roadmap items, a whole sub-phase, or a subsystem cut across items; batched PRs per round; milestone report at end | 6–8 |
| `night` | A large multi-item batch per task — several roadmap items plus next-phase starts where dependencies allow; cadence checkpoints enforced every 3–5 completed items; full handoff + report at session end | 5–7 |
| `auto` | Agent sizes each task by value/risk judgment; records sizing rationale in the handoff | 5–10, agent-chosen |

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

Each round selects **2–4 tasks**, where a task is one question-cluster of the
size below; rounds close when the batch's notes/statuses are committed.

| Effort | Task size | Rounds per session |
|---|---|---|
| `small` | One question per task | 8–10 |
| `medium` | A coherent cluster of 3–8 related questions per task (e.g., one full backlog section) | 7–9 |
| `large` | All open near-term backlog questions in scope per task, plus mid-term questions that gate them | 6–8 |
| `night` | Near-term, mid-term, and externally-answerable long-term backlog per task — may also resolve `Unknown`s in `risks-and-unknowns.md` | 5–7 |
| `auto` | Agent picks each task's question batch by decision-impact; records prioritization rationale in the handoff | 5–10, agent-chosen |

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

Each round selects **2–4 tasks**, where a task is one reconciliation surface
of the size below; rounds close when the batch's doc updates are committed.

| Effort | Task size | Rounds per session |
|---|---|---|
| `small` | One planning doc or one roadmap section reconciled per task | 8–10 |
| `medium` | One phase or subsystem end-to-end per task, including adjacent stale docs it touches (status + planning docs) | 7–9 |
| `large` | Full planning refresh per task: roadmap, project-status, repository-map, all horizon docs, findings index | 6–8 |
| `night` | `large` plus restructuring proposals for **every** phase whose assumptions failed evidence per task — as `Proposed` decision records, not silent rewrites | 5–7 |
| `auto` | Agent decides which planning surface to reconcile each task — most stale or most decision-relevant first | 5–10, agent-chosen |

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

2026-12-15
