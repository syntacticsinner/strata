---
name: decision
description: Draft a Strata architectural decision record in docs/decisions following the repo format. Use when an architectural or process choice needs a recorded decision with alternatives and trade-offs.
argument-hint: "<decision topic>"
allowed-tools:
  - read
  - grep
  - glob
  - edit
permissions:
  allow:
    - Write(docs/decisions/**)
---

Draft an architectural decision record for Strata.

Canonical docs:

- `docs/decisions/README.md` — required record format and the decision index
- `AGENTS.md` — "Follow the architecture" rule and when records are required
- `docs/research/` — check for existing research notes that inform the decision

Steps:

1. Read `docs/decisions/README.md` for the exact format (title/status, date,
   context and forces, decision, alternatives, consequences, evidence,
   assumptions and revisit conditions).
2. Check `docs/decisions/` for related records and `docs/research/` for
   supporting evidence; link them rather than duplicating.
3. Write `docs/decisions/<kebab-case-slug>.md` with status `Proposed` unless
   the user explicitly says the decision is already accepted.
4. Add a row to the decision index table in `docs/decisions/README.md`.
5. Update the file's "Last updated" date if the index has one.

Rules:

- Record trade-offs honestly — include real alternatives with pros/cons, not
  a strawman.
- State revisit conditions: what evidence would justify changing the decision.
- Do not mark a decision `Accepted` on your own authority; that is a human call
  unless the user directs otherwise.
