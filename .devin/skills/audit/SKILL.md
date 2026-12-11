---
name: audit
description: Run a scoped audit of the Strata repo or a subsystem using the docs/audits program (scale, template, findings, index). Use when asked to audit code, docs, architecture, security, or process.
argument-hint: "[scale] [focus]"
allowed-tools:
  - read
  - grep
  - glob
  - exec
  - edit
permissions:
  allow:
    - Write(docs/audits/**)
    - Exec(git status)
    - Exec(git log)
    - Exec(git diff)
---

Conduct an audit of the Strata repository following the audit program docs.

Canonical docs (read these first, do not copy them):

- `docs/audits/README.md` — audit program overview
- `docs/audits/audit-scales.md` — choose the right scale for the requested scope
- `docs/audits/audit-types.md` — audit type taxonomy
- `docs/audits/audit-template.md` — report structure
- `docs/audits/finding-format.md` — format for each finding
- `docs/audits/findings-index.md` — existing findings to avoid duplicates

Steps:

1. Determine scale and type from the user's argument (or ask via your best
   judgment if omitted — prefer the smallest scale that answers the question).
2. Inspect real evidence: files, docs, code, config, tests. Record exactly
   what you inspected and what you did not (coverage limits).
3. Write the audit report to `docs/audits/YYYY-MM-DD-<slug>.md` using the
   template. Adapt sections — don't fill irrelevant ones.
4. Record each finding in the finding format; assign IDs that don't collide
   with `findings-index.md`.
5. Update `docs/audits/findings-index.md` with new findings and status.
6. Summarize: overall assessment, key themes, top recommendations.

Rules:

- Findings must be evidence-based — cite inspected files/lines, never guess.
- Distinguish observed defects, observed gaps, and unknown risks.
- If the audit is large (repository-baseline scale), consider delegating
  evidence gathering to a subagent to keep context clean.
