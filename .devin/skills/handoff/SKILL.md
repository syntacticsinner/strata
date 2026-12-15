---
name: handoff
description: Write the end-of-task handoff summary per docs/development/handoff-template.md and save it to docs/reports. Use when finishing a task or session that the next agent or contributor must continue.
argument-hint: "[slug]"
allowed-tools:
  - read
  - grep
  - glob
  - edit
  - exec
permissions:
  allow:
    - Write(docs/reports/**)
    - Exec(git status)
    - Exec(git diff)
    - Exec(git log)
    - Exec(git add)
    - Exec(git commit)
---

Produce an end-of-task handoff for the work just completed.

Canonical docs:

- `docs/development/handoff-template.md` — exact template and formatting
  conventions (follow it; do not invent sections), including the
  kickoff-session "working document" mode
- `docs/reports/README.md` — naming: `handoff-YYYY-MM-DD-<slug>.md`

Note: inside a `kickoff` session the handoff file is created early and
maintained as a working document (updated at each task/round boundary), so
this skill's job there is to **finalize** it — fill remaining sections and
confirm resume state — rather than create it from scratch.

Steps:

1. Reconstruct what was done: `git status`, `git diff`, `git log` for the
   session's commits, plus your own session context.
2. Fill every template section honestly — especially "What Remains",
   "Uncertainty", and "Where to Look". The next agent relies on these.
3. Save to `docs/reports/handoff-$(date +%F)-<slug>.md` (use the argument as
   slug if given, otherwise derive a short one from the task).
4. Commit the handoff file with a `docs(reports):` conventional commit,
   staging only that file — never sweep unrelated working-tree changes into
   the commit.
5. Give the user a concise summary: what was done, what remains, where to look.

Rules:

- Second-person perspective, title-case headers, en-dash ranges — per template.
- List files actually changed (from git), not files you intended to change.
- If work is incomplete, mark status Partially complete or Blocked and say why.
