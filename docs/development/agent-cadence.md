# Agent Cadence

This document defines **when** process artifacts (audits, decisions, research
notes, reports) are expected during agent-driven development. It complements
[`agent-kickoff-prompt.md`](agent-kickoff-prompt.md) (the *how* of autonomous
work) and [`agent-skills.md`](agent-skills.md) (the *tooling*).

## Principle: soft rules with deferral

Cadence rules are **expectations, not gates**. When a cadence trigger fires, the
agent must do one of:

1. Produce the artifact (audit, decision record, research note, report), or
2. Record an explicit **deferral** — a one-line entry in the session handoff or
   commit message stating what was due, why it was deferred, and when it should
   happen instead.

Silent skipping is the failure mode this document exists to prevent. A deferral
is cheap; an unrecorded gap is invisible until the next audit finds it.

## Session types

Autonomous sessions have a **type** in addition to an effort level — `work`
(implementation, the default), `research` (answering open external questions),
or `plan` (reconciling planning docs against code reality). Types, per-type
procedures, and per-type effort scopes are defined in
[`agent-session-types.md`](agent-session-types.md); this cadence applies to
all of them. Type-specific cadence notes:

- `research` sessions must leave `docs/planning/research-backlog.md` statuses
  and `docs/research/README.md` accurate — an answered question still marked
  Open is a cadence failure.
- `plan` sessions must not mark anything Complete/Resolved without verified
  code evidence — unverifiable claims stay marked as such.
- `work` sessions follow the roadmap-item cadence below.

## Cadence triggers

| Trigger | Expected artifact | Skill |
|---|---|---|
| Architectural or process choice made | Decision record in `docs/decisions/` | `decision` |
| External unknown encountered (API, protocol, prior art, ecosystem fact) | Research note in `docs/research/` per research protocol — or deferral if answer isn't needed yet | `research` |
| Every 3–5 completed roadmap items within a phase | Scoped audit per `docs/audits/` | `audit` |
| Phase or milestone boundary | Report in `docs/reports/` (not just a handoff) | `report` |
| Session end / stop condition | Handoff per handoff template — for kickoff sessions this file is maintained as a working document throughout and finalized at stop | `handoff` |
| Every ~5 agent sessions | Retro on the agent environment itself | `retro` |

"Completed roadmap item" means an item whose **Status** annotation in
[`implementation-roadmap.md`](implementation-roadmap.md) was updated to
Complete or a clearly bounded increment thereof — not merely code that compiles.

## Docs freshness triggers

Docs exist to save agents time; stale docs cost more than they save. When work
touches a subsystem, update the docs that describe it **in the same commit or
PR**, not at session end:

| Work performed | Docs to update |
|---|---|
| New/changed crate, module, or CLI command | `docs/repository-map.md`, `docs/project-status.md` |
| Architecture-relevant change (new engine, storage, frontend tier, plugin surface) | Relevant `docs/architecture/` entry + decision record if the choice was non-obvious |
| Roadmap item progress | Status annotation in `implementation-roadmap.md` |
| New risk, blocker, or resolved unknown | `docs/risks-and-unknowns.md` |
| Agent-environment change (skills, hooks, permissions, this cadence) | `docs/development/agent-skills.md` inventory |
| Any documentation edit | "Last updated" date at the bottom of that file |

If a doc update is deferred, record it like any other deferral.

## Session effort levels

Autonomous sessions declare an effort level (see the `kickoff` skill). Effort
describes the **size of each task, never duration** — agents cannot estimate
time reliably. Sessions run as repeated rounds: each round selects **2–4
tasks** of the effort's size, completes each fully, then closes at a coherent
boundary — a completed round is never a stop condition, and the session
targets **5–10 rounds** depending on effort. Each task is a minimum, not a
ceiling; a session that stops while actionable scoped work remains (other
than via a documented blocker or forced runtime termination after durable
state is saved) has failed. **Remaining context budget is never a stop
signal** — compression/reset between tasks or rounds is allowed when resume
state is durable and in-progress tasks are checkpointed; it is not a stop
condition and must not be used to size or limit rounds.

Kickoff sessions also maintain their handoff file as a living working
document (updated at each task/round boundary) and append per-task timing
lines to the gitignored `.devin/local/task-timings.md` — see
[`agent-session-types.md`](agent-session-types.md) shared rules. Effort sizes
planned tasks only: a small fix that blocks the current work is done
immediately out-of-band regardless of effort level.

| Level | Task size | Rounds per session |
|---|---|---|
| `small` | One increment within a roadmap item per task; verify; local commit | 8–10 |
| `medium` | One complete roadmap item per task; verify per increment | 7–9 |
| `large` | A coherent multi-item chunk per task — several related roadmap items, a whole sub-phase, or a subsystem cut across items | 6–8 |
| `night` | A large multi-item batch per task — several roadmap items plus next-phase starts where dependencies allow; cadence checkpoints enforced every 3–5 completed items; full handoff + report at session end | 5–7 |
| `auto` | Agent sizes each task by value/risk judgment and records the sizing rationale in the handoff | 5–10, agent-chosen |

Larger effort levels make cadence triggers *more* binding, not less: a `night`
session that completes 10 roadmap items without a single audit or decision
record has failed the cadence even if the code is good.

## Relationship to other docs

- [`agent-session-types.md`](agent-session-types.md) — session types
  (`work`/`research`/`plan`) and per-type effort scopes
- [`agent-kickoff-prompt.md`](agent-kickoff-prompt.md) — startup procedure and
  autonomy rules for `work` sessions; references this cadence
- [`agent-skills.md`](agent-skills.md) — skill inventory and conventions
- [`../AGENTS.md`](../AGENTS.md) — always-on rules and task-type routing
- [`../audits/`](../audits/), [`../decisions/`](../decisions/),
  [`../research/`](../research/), [`../reports/`](../reports/) — the artifact
  destinations this cadence schedules

## Last updated

2026-12-15
