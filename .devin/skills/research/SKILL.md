---
name: research
description: Run the Strata research protocol and write a research note in docs/research. Use when investigating an external question (APIs, protocols, prior art, ecosystem facts) that informs a decision — not for codebase questions.
argument-hint: "<question>"
allowed-tools:
  - read
  - grep
  - glob
  - edit
  - webfetch
permissions:
  allow:
    - Write(docs/research/**)
---

Conduct research following the Strata research protocol.

Canonical docs:

- `docs/development/research-protocol.md` — process and note format (follow it exactly)
- `docs/research/README.md` — index of existing notes; check for duplicates first

Steps:

1. Confirm there is a specific question with a decision or implementation
   depending on the answer. If the question is vague, narrow it before
   starting; if it can be answered by inspecting the codebase, say so and
   stop — that's documentation work, not research.
2. Search `docs/research/` for existing notes; reuse or update rather than
   duplicate.
3. Investigate using primary sources (official docs, specs, source code)
   before secondary sources. Record URL, access date, and version for each.
4. Write the note to `docs/research/<kebab-case-slug>.md` using the protocol's
   format: question, context, sources, conclusion, caveats, assumptions,
   project consequence, date, related decisions.
5. Add a row to the index table in `docs/research/README.md` and update its
   "Last updated" date.

Rules:

- Distinguish external facts (research note) from project observations
  (project-status/repository-map). Do not mix them.
- State uncertainty explicitly; note what would invalidate the conclusion.
- Link to decision records the research informs, or note that a decision
  record may be needed.
