# Reports

This directory contains reports from agents and significant project milestones.

## Purpose

Reports capture the outcomes of significant work, audits, or milestone reviews. They provide a historical record of what was done, what was learned, and what remains.

## Report types

- **Agent mission reports:** Reports from major agent missions (e.g., documentation kickoff, major feature implementation)
- **Audit reports:** Results from audits conducted using the audit program
- **Milestone reports:** Reports at project milestones (releases, major architectural changes)
- **Retrospectives:** Post-mortem or retrospective analyses
- **Session handoffs:** End-of-task summaries written per [`../development/handoff-template.md`](../development/handoff-template.md), named `handoff-YYYY-MM-DD-<slug>.md`

## Naming convention

Use lowercase with hyphens:
- `kickoff-report.md`
- `audit-python-frontend-2026-12-06.md`
- `milestone-v0.1.0-release.md`
- `retrospective-q1-2026.md`
- `handoff-2026-12-07-storage-indexes.md`

## When to create a report

Create a report when:
- Completing a major multi-step mission
- Conducting a repository baseline or release readiness audit
- Reaching a significant milestone
- Conducting a retrospective

For routine tasks, use the handoff template in [`../development/handoff-template.md`](../development/handoff-template.md) and save the result here as `handoff-YYYY-MM-DD-<slug>.md` rather than creating a full report.

## Report format

Reports should include:
- **Context:** What the report is about and why it matters
- **Scope:** What was and wasn't included
- **Findings:** Key observations, decisions, or outcomes
- **Recommendations:** What should happen next
- **Evidence:** References to supporting documentation or data

See [`kickoff-report.md`](kickoff-report.md) for an example.

### Session reports and handoffs

For agent session reports and handoffs, use the handoff template in [`../development/handoff-template.md`](../development/handoff-template.md). The template specifies:

- **Section headers:** Title case (e.g., "Task Summary", "What You Inspected")
- **Person perspective:** Second-person ("What you inspected", "What you changed") for handoffs written for the next agent
- **File naming:** `handoff-YYYY-MM-DD-<slug>.md` for routine tasks; `agent-session-YYYY-MM-DD-<slug>.md` for multi-PR sessions

Adopt the handoff template format for all agent session reports to ensure consistency.

## Maintenance

- Reports are historical records; they should not be modified after creation
- If a report needs correction, create a new report with the correction
- Link related reports to each other

## Related documentation

- [`../development/handoff-template.md`](../development/handoff-template.md) — Handoff template for routine tasks
- [`../audits/`](../audits/) — Audit program and templates

## Last updated

2026-12-08
