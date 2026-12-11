---
name: report
description: Produce a milestone or mission report in docs/reports. Use for major multi-step missions, audits, or milestones — not for routine end-of-task handoffs (use /handoff).
argument-hint: "<report topic>"
allowed-tools:
  - read
  - grep
  - glob
  - edit
permissions:
  allow:
    - Write(docs/reports/**)
---

Produce a report for a major Strata mission or milestone.

Canonical docs:

- `docs/reports/README.md` — report types, naming convention, required sections
- `docs/reports/kickoff-report.md` — example report format
- `docs/development/handoff-template.md` — use this instead for routine
  end-of-task summaries (do not create a full report for those)

Steps:

1. Confirm this warrants a full report (major mission, milestone, audit
   results, retrospective) — not a routine handoff.
2. Gather evidence: `git log` for the period/scope, `docs/project-status.md`
   before/after state, relevant decision records and research notes.
3. Write `docs/reports/<kebab-case-slug>.md` following the reports README
   format: context, scope, findings, recommendations, evidence links.
4. If the report covers agent session work, prefer the handoff template and
   name the file `handoff-YYYY-MM-DD-<slug>.md` (see the `handoff` skill).

Rules:

- Reports are historical records — describe what happened, not what should
  happen; put forward-looking items in recommendations.
- Link to evidence (commits, docs, audits) rather than duplicating content.
- Update `docs/reports/README.md` only if its guidance itself changed.
