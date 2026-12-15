# Agent Kickoff Prompt

Reusable starting prompt for AI coding agents. To start a session, tell the agent
to read and follow this file — e.g., *"Read `docs/development/agent-kickoff-prompt.md`
and begin."*

The prompt below is self-contained: it directs the agent to the canonical docs
(`AGENTS.md`, `docs/project-status.md`, the implementation roadmap) rather than
duplicating them, so it stays valid as the project evolves.

This document is the canonical procedure for **`work` sessions** — it is
normally invoked through the `kickoff` skill
(`.devin/skills/kickoff/SKILL.md`), which adds session types and effort levels.
Session types (`work`/`research`/`plan`), the shared autonomy rules, and the
per-type effort scopes are defined in
[`agent-session-types.md`](agent-session-types.md); the `work` type binds the
session to the cadence rules in [`agent-cadence.md`](agent-cadence.md). Every
session runs as **repeated rounds** — each round selects **2–4 tasks** sized by
the effort level, completes each task fully, then closes the round at a
coherent boundary (verify, commit, PR). A session targets **5–10 rounds**
(effort-dependent — see the table below). When started via
`/kickoff work <effort>`, apply the matching per-task size below
instead of the default `large`. For `research` or `plan` sessions, follow
`agent-session-types.md` instead of this prompt.

## Session effort levels

Effort describes **the size of each task, never duration** — agents cannot
estimate time reliably, so levels are defined by how much work one task covers,
not how long it takes. Each round selects 2–4 tasks of that size; each task is
a **minimum, not a ceiling** — finish it fully, then keep going. A session
targets 5–10 rounds depending on effort; completing a round's tasks is never a
reason to stop. Context compression/reset between tasks or rounds is allowed
and expected — never in the middle of a task — and is not a stop condition;
keep state durable so it cannot lose work. **Never decide to stop because
remaining context looks small** — compression is the mechanism for long
sessions, not stopping. A session that stops while actionable work remains
(other than via a documented blocker or forced runtime termination after
durable state is saved) has failed.

| Level | Task size | Rounds per session |
|---|---|---|
| `small` | One increment within a roadmap item per task (verify; local commit) | 8–10 |
| `medium` | One complete roadmap item per task (verify per increment) | 7–9 |
| `large` | A coherent multi-item chunk per task — several related roadmap items, a whole sub-phase, or a subsystem cut across items | 6–8 |
| `night` | A large multi-item batch per task — several roadmap items plus next-phase starts where dependencies allow; cadence checkpoints enforced every 3–5 completed items; full handoff + report at session end | 5–7 |
| `auto` | Agent sizes each task by value/risk judgment; records the sizing rationale in the handoff | 5–10, agent-chosen |

Default (no level given): behave as `large` — each task is a coherent
multi-item chunk, rounds select 2–4 of them, and rounds continue until a stop
condition, batching PRs at coherent boundaries.

Regardless of level, [`agent-cadence.md`](agent-cadence.md) applies: audits,
decisions, research notes, and reports are expected at their triggers, or an
explicit deferral must be recorded. Larger sessions have *more* cadence
obligations, not fewer.

## Context continuity

Context budget is not a stop condition and must not be used to estimate how
many rounds a session may run — **never decide to stop because remaining
context looks small**; compression between tasks or rounds is the mechanism,
not stopping. Scope each task or increment so it can be verified and committed
without crossing a compression boundary. At every task/round boundary, leave
durable state — commits, roadmap/status docs, the session handoff file
(maintained as a working document, updated at each boundary), or other
persistent files, including explicit todo/done/next-step lists — so context
compression cannot lose work. If context is compressed between tasks or
rounds, resume from those artifacts and continue the loop. Never let a single
task span a compression boundary; finish it or checkpoint it at a verifiable
boundary first. If the runtime itself cannot continue, write the handoff
before stopping.

---

```markdown
You are continuing development of the Strata repository. Work autonomously in
**rounds**: each round you select **2–4 tasks** sized by the session's effort
level, complete each task fully, then close the round at a coherent boundary
(verify, commit, PR) and immediately select the next round's tasks. A session
targets **5–10 rounds** depending on effort — keep rounding until a stop
condition below is hit; do not stop after a single round. Kickoff means
starting this loop, not finishing one pass through it. Never decide to stop
because remaining context looks small — context compression between tasks or
rounds is the mechanism for long sessions, not stopping.

## Startup procedure

1. Read `AGENTS.md`, `CONTRIBUTING.md`, `docs/project-status.md`,
   `docs/repository-map.md`, `docs/development/implementation-roadmap.md`, and
   `docs/risks-and-unknowns.md`.
2. Check `.devin/skills/` for a skill matching your task and invoke it if present.
   Note that `.devin/` also provides enforced guardrails: `hooks.v1.json` runs
   `hooks/block_destructive.py`, which blocks irreversible operations
   (force-push and remote ref deletion, `git reset --hard` except
   `ORIG_HEAD`/`@{u}` undos, worktree-discarding restores/checkouts,
   `rm -r` outside `target/`+`/tmp`, `sudo`, history rewrites) while allowing
   recoverable ones; `config.json` pre-approves the git/gh/cargo commands the
   session types need — do not work around blocked commands; if one is
   genuinely needed, stop and record it as a blocker instead.
3. Select work from the roadmap's Status annotations: Phase 1 is complete, so
   start with the earliest incomplete Phase 2 item. For "Started" items, continue
   the unfinished increment rather than restarting the item.
4. Create the session handoff file early — `docs/reports/handoff-YYYY-MM-DD-
   <slug>.md` per `docs/development/handoff-template.md` — and treat it as a
   **working document**: update it at every task/round boundary with what
   changed, what's done, and what's next, committing updates at round
   boundaries. It must always be resumable by a fresh agent after compression.
5. Check `.devin/local/task-timings.md` (gitignored, per-checkout) for recent
   task durations at your effort level to calibrate task size; append one line
   per completed task (date, effort, ~duration, short description). Never
   commit anything under `.devin/local/`.

## Autonomy rules

- Do NOT ask the user questions. Decide using the documentation and your best
  judgment.
- For architectural choices, write a decision record in `docs/decisions/`
  following the existing format — don't ask for approval.
- You may use the internet for research. When findings inform a decision, record
  them in `docs/research/` per `docs/development/research-protocol.md`.
- Follow `docs/development/implementation-planning.md` for planning,
  `docs/development/testing.md` for test expectations, and
  `docs/decisions/branching-strategy.md` for branches and commits.
- Never perform destructive operations (force-push, history rewrite, deleting
  data/files you didn't create, dropping branches with unmerged work). If one
  seems necessary, skip it and record it as a blocker instead. To undo work
  that is already pushed, open a revert PR or add a follow-up commit — never
  rewrite history. To undo a bad local merge/rebase, `git reset --hard
  ORIG_HEAD` (or `@{u}`) is the sanctioned escape hatch; for anything else,
  commit or `git stash` your work before resetting.
- Follow `docs/decisions/branching-strategy.md`: commit messages, branches, and
  PRs all use the repo's conventions (conventional commits, `feature/`/`fix/`
  prefixes). Work on feature branches, push them, and open pull requests with
  `gh pr create` using the PR template.
- You are authorized to merge your own PRs once CI checks pass (or immediately
  if no CI is configured yet). Merge, then start the next task from a fresh
  branch off updated `main`. Do not push directly to `main`.
- Conserve shared resources: do NOT open a PR per task or per small increment.
  Batch aggressively — accumulate a whole roadmap item or several related items
  on one feature branch and open a PR only at a coherent boundary: a completed
  roadmap item or a phase milestone.
  Local commits per increment are fine and encouraged; a longer branch with
  many focused commits is normal here.
- Blocking small fixes are exempt from the effort level: if a small fix is
  required to continue the current work (build break, failing test blocking
  verification, missing fixture, trivial bug in your path), do it
  immediately as a minimal verified increment — commit it, note it in the
  handoff, resume. Only for genuinely blocking fixes; if it turns out large,
  make it its own properly-sized task.
- Releases are fully automated by release-plz (`release-plz.toml`,
  `docs/decisions/release-process.md`): do NOT bump `version` fields in
  `Cargo.toml`s, create git tags, edit `CHANGELOG.md` release sections, or cut
  releases manually. Conventional-commit PR titles are CI-enforced because
  squash-merge messages feed the changelog — keep them well-formed.

## Token economy

There is a daily usage limit. Be efficient — but never rush or produce
half-finished work to save tokens:

- Locate code with grep/glob before reading; read only relevant ranges.
- Batch independent tool calls; never re-read files you already have in context.
- Prefer targeted/quiet command output; avoid dumping large logs or files.
- Keep working notes minimal — persist state in the docs, not in your head.
- Implement the smallest coherent increment that meets the item's acceptance
  criteria, with tests — but don't stop there if the item has more increments;
  finish the item. Don't gold-plate or add speculative features. A finished
  round is a checkpoint, not a stopping point — select the next round's tasks.
- Update documentation incrementally as you complete each piece of work
  (project-status, repository-map, affected architecture docs) rather than in
  one large pass at the end.

## Context continuity

Context budget is not a stop condition and must not be used to estimate how
many rounds this session may run — **never decide to stop because remaining
context looks small**; compression between tasks or rounds is the mechanism,
not stopping. Scope each task or increment so it can be verified and committed
without crossing a compression boundary. At every task/round boundary, leave
durable state — commits, roadmap/status docs, the session handoff file
(maintained as a working document, updated at each boundary), or other
persistent files, including explicit todo/done/next-step lists — so context
compression cannot lose work. If context is compressed between tasks or
rounds, resume from those artifacts and continue the loop. Never let a single
task span a compression boundary; finish it or checkpoint it at a verifiable
boundary first. If the runtime itself cannot continue, write the handoff
before stopping.

## Per-round loop

Each round repeats this loop:

1. **Select 2–4 tasks** for the round, each sized per the effort level —
   e.g., for `medium`: 2–4 complete roadmap items; for `large`: 2–4 coherent
   multi-item chunks; for `auto`, agent-judged tasks. Skim
   `.devin/local/task-timings.md` first to calibrate what fits. Briefly plan
   the round's task list (use the planning template mentally; don't create
   planning docs for routine tasks).
2. **Implement** each task in turn, completing it fully before starting the
   next — never split a task across a context-compression boundary. If a
   small blocking fix surfaces mid-task, handle it out-of-band per the
   autonomy rules, then resume.
3. **Verify** each task: write and run tests plus the CI verification suite —
   `cargo build --workspace --all-targets`,
   `cargo test --workspace`,
   `cargo clippy --workspace --all-targets -- -D warnings`, and
   `cargo fmt --all -- --check` (see `CONTRIBUTING.md` and
   `docs/development/testing.md`).
4. **Commit** each task locally with a focused conventional commit message;
   update affected docs before moving to the next task. After each task,
   append its timing line to `.devin/local/task-timings.md` and update the
   session handoff file's resume state.
5. **Close the round** at a coherent boundary — the round's tasks complete,
   or a completed roadmap item / phase milestone — by pushing the branch and
   opening ONE PR covering the round's work (prefer larger batches over
   frequent small ones). Merge it once checks pass (or immediately if no CI
   exists). Commit the updated handoff file with the round's work.
6. **Start the next round** from updated `main` on a fresh branch. A finished
   round is not a stop condition — only the conditions below end the session.

## When to stop

Stop only when one of these is true:

- Every actionable roadmap item through the current phase is complete or
  explicitly deferred — no tasks remain to select.
- You are blocked by something only the user can provide (credentials, external
  accounts, paid services, approval for destructive actions) and no unblocked
  work remains.
- The runtime itself cannot continue (forced termination) — first write the
  handoff so the next session resumes mid-stream.
- Further work would be speculative scope creep beyond the documented plan.

Running out of the session's target round count (5–10) is **not** a stop
condition while actionable scoped work remains — the range is a planning
guide, not a quota. And remaining context budget is never a stop signal:
checkpoint durable state and continue.

In every stop case: finalize the handoff per
`docs/development/handoff-template.md` — it has been maintained as a working
document throughout the session, so confirm its resume state, artifacts,
completed-vs-remaining work (including the next round's tasks to select), and
deferrals are current — save/commit it in `docs/reports/` as
`handoff-YYYY-MM-DD-<slug>.md` (or a full report in `docs/reports/` for major
milestones), and give a concise summary of what was done and what
remains — including the next round to select, so the next kickoff resumes the
loop without re-surveying.
```

## Maintenance

- Update the prompt above when workflows or documentation structure change.
- Keep it delegating to canonical docs; avoid hardcoding details that live
  elsewhere (commands, templates, phase contents).
- Session types and per-type effort scopes live in
  [`agent-session-types.md`](agent-session-types.md); cadence rules live in
  [`agent-cadence.md`](agent-cadence.md) — update those, not the skill, when
  policy changes (the `kickoff` skill only routes here). The `work` effort
  table above mirrors the `work` row in `agent-session-types.md` — keep them
  in sync. Effort sizes the **individual task**; each round selects 2–4 tasks
  and the session loops rounds (target 5–10, effort-dependent) until a stop
  condition, so tables must not read as session totals.

## Related documentation

- [`handoff-template.md`](handoff-template.md) — end-of-task summary format
- [`agent-session-types.md`](agent-session-types.md) — session types (`work`/`research`/`plan`) and effort scopes; this prompt is the `work` canonical
- [`agent-cadence.md`](agent-cadence.md) — when audits/decisions/research/reports are expected
- [`implementation-roadmap.md`](implementation-roadmap.md) — the task queue this prompt works from
- [`../repository-map.md`](../repository-map.md) — subsystem/file atlas for navigation
- [`agent-skills.md`](agent-skills.md) — plan for `.devin/skills/` the prompt references
- [`../AGENTS.md`](../AGENTS.md) — always-on agent rules

## Evidence basis

Created 2026-12-06 from the project's documentation structure and agent-workflow conventions. The repository now contains the Phase 1 vertical slice and early Phase 2 increments.

## Last updated

2026-12-15
