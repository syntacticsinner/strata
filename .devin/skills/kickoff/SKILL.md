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
     Effort describes scope, never duration — apply the scope table for the
     chosen type in the session-types doc.
   - **focus** — remaining text; a hint narrowing selection (question, phase,
     subsystem, doc) within the type.
3. **Follow the type's canonical procedure:**
   - `work` → `docs/development/agent-kickoff-prompt.md` (startup procedure,
     autonomy rules, per-task loop, stop conditions)
   - `research` → `docs/development/research-protocol.md` applied to the
     question queue in `docs/planning/research-backlog.md` and
     `docs/risks-and-unknowns.md`
   - `plan` → fact-check planning docs against code reality per
     `docs/development/agent-session-types.md` and
     `docs/development/implementation-planning.md`
4. **Apply the cadence:** `docs/development/agent-cadence.md` — every trigger
   requires the artifact or an explicit recorded deferral.
5. **On stop**, produce the handoff per the type's stop conditions, including
   produced artifacts and any deferrals.

Done means: the session type's scoped work is complete or a documented stop
condition is hit, required artifacts (notes, decision records, doc updates,
reports) are committed, and the handoff is saved to `docs/reports/`.
