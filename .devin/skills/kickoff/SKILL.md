---
name: kickoff
description: Start an autonomous Strata session from the agent kickoff docs at a chosen session type and effort level — work (implementation), research, or plan. Use when asked to kick off, start, or continue autonomous work, research, or planning on the roadmap.
argument-hint: "[type] [effort] [focus]"
---

Run an autonomous Strata session.

1. **Read the canonical session doc:**
   `docs/development/agent-session-types.md` — it defines the session types,
   shared rules, per-type procedures, and effort-level scopes. Follow it
   exactly; it routes to the canonical per-type docs.
2. **Parse the arguments:**
   - **type** — `work` (default), `research`, or `plan`. `audit` is not a
     session type; use the `/audit` skill directly for scoped audits.
   - **effort** — `small`, `medium` (default), `large`, `night`, or `auto`.
     Effort sizes each individual task, never duration — apply the per-task
     size table for the chosen type in the session-types doc. Each round
     selects 2–4 tasks; a session targets 5–10 rounds (effort-dependent).
   - **focus** — remaining text; a hint narrowing selection (question, phase,
     subsystem, doc) within the type.
3. **Follow the type's canonical procedure:**
   - `work` → `docs/development/agent-kickoff-prompt.md` (startup procedure,
     autonomy rules, per-round loop, stop conditions)
   - `research` → `docs/development/research-protocol.md` applied to the
     question queue in `docs/planning/research-backlog.md` and
     `docs/risks-and-unknowns.md`
   - `plan` → fact-check planning docs against code reality per
     `docs/development/agent-session-types.md` and
     `docs/development/implementation-planning.md`
4. **Apply the cadence:** `docs/development/agent-cadence.md` — every trigger
   requires the artifact or an explicit recorded deferral.
5. **Run rounds until a stop condition:** kickoff is a loop, not a single
   pass. Each round selects 2–4 tasks sized by the effort level, completes
   each fully (verify, commit, PR at the round boundary), then selects the
   next round's tasks. Maintain the session handoff file as a working document
   (created early, updated at each task/round boundary) and append per-task
   timing lines to the gitignored `.devin/local/task-timings.md` — check it
   first to calibrate task size. Leave durable resume state at task/round
   boundaries so context compression cannot lose work. A finished round is
   never a stop condition, running out of the target round count is not a
   stop condition while scoped work remains, context compression between
   tasks or rounds is not a stop condition, and remaining context budget is
   never a stop signal — stop only when the type's scope is exhausted, work
   is blocked on the user, or the runtime cannot continue after durable
   state is saved.
6. **On stop**, finalize the handoff per the type's stop conditions — it has
   been maintained as a working document, so confirm produced artifacts,
   completed-vs-remaining work (the next round's tasks to select), and any
   deferrals are current.

Done means: a real stop condition (not context compression, not a low
remaining-context estimate, not the target round count) was hit after one or
more completed rounds — not merely one round finished — required artifacts
(notes, decision records, doc updates, reports) are committed, and the handoff
is saved to `docs/reports/` so the next kickoff resumes the loop without
re-surveying.
