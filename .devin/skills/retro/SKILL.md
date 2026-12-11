---
name: retro
description: Review the just-finished session and propose improvements to Strata's agent environment (skills, hooks, permissions, docs, verification). Use at session end or when asked to improve agent workflows.
argument-hint: "[focus]"
allowed-tools:
  - read
  - grep
  - glob
  - edit
  - exec
permissions:
  allow:
    - Write(.devin/**)
    - Write(AGENTS.md)
    - Write(docs/development/**)
    - Write(docs/research/**)
    - Exec(git status)
    - Exec(git diff)
    - Exec(git log)
---

Review how the session went and propose concrete improvements to the agent
environment — most severe first. This skill improves the *environment*
(navigation, automated checks, steering files, tooling), not the code.

Inspect evidence before proposing:

1. **Friction points** — where did you or the user repeat yourself, reread
   docs, hit permission prompts, work around a hook, or fail to find
   something? Check this session's actions and `git log`/`git diff` for
   patterns (e.g., docs updated late, verification skipped, conventions
   violated then fixed).
2. **Current environment** — `AGENTS.md`, `.devin/` (skills, hooks,
   config.json, agents/), `docs/development/` procedures. Read what exists
   before proposing additions — improve, don't duplicate.
3. **Recurring workflows** — did any multi-step procedure run more than once
   or produce inconsistent results? That's a skill candidate per
   `docs/development/agent-skills.md` principle 3.
4. **Enforcement gaps** — was any "always/never" rule violated or only
   advisory? Candidates for hooks or `config.json` deny rules (deterministic
   control beats instructions).

Output a prioritized list: each item = problem observed → proposed change →
file(s) affected → effort. Then ask which to apply (or apply doc-only edits
directly if the user asked for that). Never weaken existing guardrails
(hooks, deny rules) without explicit approval.

Rules:

- Every proposal must cite evidence from this session or the repo — no
  speculative tooling.
- Prefer editing canonical docs over adding parallel instructions; skills
  reference docs, they don't replace them.
- If nothing needs improvement, say so — an empty retro is a valid result.
