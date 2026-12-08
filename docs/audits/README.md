# Audit Program

This directory contains the audit program for Strata. Audits produce scoped evidence and actionable findings, not generic checklists or unsupported declarations of quality.

## Overview

Audits are structured reviews of the repository at different scales and for different concerns. They help identify risks, gaps, and improvement opportunities.

## Audit scales

Different scales are appropriate for different situations:

1. **Change-level audit:** Focused review of files, contracts, tests, and docs affected by a small change
2. **Subsystem audit:** Structured review of one module or integration and its immediate dependencies
3. **Cross-cutting audit:** Review across multiple subsystems for a shared concern (e.g., identity, provenance, configuration)
4. **Repository baseline audit:** Time-bounded assessment of broad repository maturity, structure, documentation, and risks
5. **Release or milestone readiness audit:** Targeted check against declared acceptance criteria and known risks
6. **Longitudinal audit:** Comparison against prior audit findings to determine whether risks improved, worsened, or remain unresolved

See [`audit-scales.md`](audit-scales.md) for detailed guidance on when to use each scale.

## Audit types

Different audit types focus on different concerns:

- Repository and agent-readiness audit
- Architecture and dependency-boundary audit
- Subsystem and interface audit
- Language/frontend support and semantic-fidelity audit
- Build, configuration, and variant-model audit
- Data model, identity, provenance, and uncertainty audit
- Incremental computation and invalidation audit
- Testing, coverage, and reproducibility audit
- Reliability, resource-limit, and failure-isolation audit
- Security and untrusted-input audit
- Documentation accuracy and staleness audit
- Performance and scalability audit
- Release or milestone readiness audit

See [`audit-types.md`](audit-types.md) for detailed descriptions of each type.

## Audit process

### 1. Plan the audit

- Choose the appropriate scale and type
- Define the scope and boundaries
- Identify what evidence to inspect
- Set a timebox if appropriate

### 2. Conduct the audit

- Use the template in [`audit-template.md`](audit-template.md)
- Inspect the identified evidence
- Record findings using the format in [`finding-format.md`](finding-format.md)
- Note coverage limits (what you didn't inspect)

### 3. Report findings

- Update the findings index in [`findings-index.md`](findings-index.md)
- Prioritize findings by impact and likelihood
- Distinguish confirmed defects from risks, design questions, and improvement opportunities

### 4. Follow up

- Assign recommended next actions
- Track resolution of findings
- Update the findings index as findings are resolved

## Audit templates

- [`audit-template.md`](audit-template.md) — Template for conducting an audit
- [`finding-format.md`](finding-format.md) — Format for recording findings
- [`findings-index.md`](findings-index.md) — Tracked findings index

## Audit principles

1. **Scope is explicit:** Clearly state what was and wasn't inspected
2. **Evidence-based:** Base findings on inspected evidence, not assumptions
3. **Actionable:** Each finding should have a clear recommended action
4. **Prioritized:** Not all findings are equal; prioritize by impact and likelihood
5. **Tracked:** Maintain a findings index to track resolution over time
6. **Honest about uncertainty:** Distinguish observed from inferred from hypothetical

## When to audit

### Change-level audits
- After significant changes to critical subsystems
- Before merging PRs that affect core architecture
- When adding new language frontends or analysis engines

### Subsystem audits
- When a subsystem reaches a milestone
- Before exposing a subsystem as stable API
- When a subsystem has had many incremental changes

### Cross-cutting audits
- When a concern spans multiple subsystems (e.g., security review)
- Before major architectural changes
- When issues keep recurring across different areas

### Repository baseline audits
- At project milestones
- Before major releases
- Periodically (e.g., quarterly) to track overall health

### Release readiness audits
- Before each release
- Against declared acceptance criteria
- Reviewing known risks and blockers

### Longitudinal audits
- Periodically (e.g., annually)
- After major architectural changes
- To track improvement or regression in known risks

## Audit findings

Findings should be:
- **Specific:** Clear description of what was found
- **Located:** Point to specific files, lines, or areas
- **Evidence-based:** Reference the evidence inspected
- **Impact-assessed:** Describe the impact and likelihood
- **Actionable:** Recommend specific next steps
- **Categorized:** Distinguish defects, risks, questions, and opportunities

See [`finding-format.md`](finding-format.md) for the detailed format.

## Open questions

- **Audit automation:** How much can be automated vs. manual?
- **Audit frequency:** What is the right cadence for different audit types?
- **Audit ownership:** Who should conduct different types of audits?
- **Finding prioritization:** How to prioritize findings when resources are limited?

## Related documentation

- [`../development/lifecycle.md`](../development/lifecycle.md) — Development lifecycle
- [`../risks-and-unknowns.md`](../risks-and-unknowns.md) — Material risks and open questions

## Evidence basis

This audit program is based on software quality best practices and the technical blueprint's recommendations. One targeted architecture review has been recorded in `2026-12-06-scaling-architecture-review.md`; broader audits remain future work.

## Last updated

2026-12-08
