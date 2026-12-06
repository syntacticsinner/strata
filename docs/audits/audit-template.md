# Audit Template

This document provides a template for conducting audits. It is audit-process guidance.

## Audit template

Use this template when conducting an audit. Adapt it to the specific audit—don't fill out every section if it's not relevant.

### Audit metadata

**Audit title:**
[Concise title describing the audit]

**Audit type:**
[Select from audit-types.md]

**Audit scale:**
[Select from audit-scales.md]

**Auditor:**
[Who conducted the audit]

**Date:**
[When the audit was conducted]

**Scope:**
[What is and isn't included in this audit]

**Timebox:**
[If applicable, time limit for the audit]

### Context and objectives

**Why this audit?**
[Motivation for conducting this audit]

**What are we trying to learn?**
[Specific questions or concerns the audit addresses]

**What triggered this audit?**
[Event, issue, milestone, or schedule that prompted the audit]

### Evidence inspected

**Files and directories:**
- [ ] Path — [what you looked for, what you found]
- [ ] Path — [what you looked for, what you found]

**Documentation:**
- [ ] Doc link — [relevant takeaways]
- [ ] Doc link — [relevant takeaways]

**Code:**
- [ ] Area/subsystem — [what you inspected, key findings]
- [ ] Area/subsystem — [what you inspected, key findings]

**Configuration:**
- [ ] Config file — [what you checked]
- [ ] Config file — [what you checked]

**Tests:**
- [ ] Test area — [what you checked]
- [ ] Test area — [what you checked]

**Other evidence:**
- [ ] Evidence type — [what you inspected]

**Coverage limits:**
[What you did not inspect and why]

### Findings

Use the finding format from [`finding-format.md`](finding-format.md) for each finding.

**Finding 1:**
[Use finding format]

**Finding 2:**
[Use finding format]

[Continue as needed]

### Summary

**Overall assessment:**
[High-level summary of the audit results]

**Key themes:**
[Common patterns or recurring issues]

**Positive observations:**
[What's working well]

**Areas of concern:**
[What needs attention]

### Recommendations

**Immediate actions (high priority):**
- [ ] Action — [owner, deadline]
- [ ] Action — [owner, deadline]

**Short-term actions (medium priority):**
- [ ] Action — [owner, deadline]
- [ ] Action — [owner, deadline]

**Long-term actions (low priority):**
- [ ] Action — [owner, deadline]
- [ ] Action — [owner, deadline]

**Process improvements:**
- [ ] Improvement — [why needed, how to implement]
- [ ] Improvement — [why needed, how to implement]

### Follow-up

**Who is responsible for follow-up?**
[Person or role responsible for tracking resolution]

**When should this audit be repeated?**
[If applicable, schedule for next audit]

**How will findings be tracked?**
[Reference to findings index or issue tracker]

## Example audit

### Audit metadata

**Audit title:** Python frontend Tier 2 readiness audit

**Audit type:** Subsystem and interface audit

**Audit scale:** Subsystem audit

**Auditor:** Agent

**Date:** 2026-12-06

**Scope:** Python frontend implementation, focusing on Tier 2 (local semantics) capabilities

**Timebox:** 4 hours

### Context and objectives

**Why this audit?**
The Python frontend is nearing Tier 2 maturity. This audit assesses whether it's ready to be marked as Tier 2 in the project status.

**What are we trying to learn?**
- Is the name resolver correct and complete?
- Is test coverage adequate?
- Are there known issues that should block Tier 2 designation?
- Is documentation accurate?

**What triggered this audit?**
Implementation of local name resolution is complete; ready to assess maturity.

### Evidence inspected

**Files and directories:**
- [x] `frontends/python/src/` — Reviewed all source files
- [x] `frontends/python/tests/` — Reviewed test suite
- [ ] `frontends/python/benchmarks/` — Does not exist yet

**Documentation:**
- [x] `docs/architecture/frontend-model.md` — Reviewed Tier 2 requirements
- [x] `docs/project-status.md` — Reviewed current status

**Code:**
- [x] Parser implementation — Looks solid, uses Tree-sitter correctly
- [x] Name resolver — Handles basic cases, missing some edge cases
- [x] Error handling — Adequate for most cases

**Configuration:**
- [x] `frontends/python/Cargo.toml` — Dependencies look appropriate

**Tests:**
- [x] Unit tests — Good coverage for happy paths
- [x] Integration tests — Limited coverage for edge cases

**Coverage limits:**
- Did not test on large real-world Python projects
- Did not test performance on large files
- Did not audit interaction with fact store (separate subsystem)

### Findings

**Finding 1:**
- **ID:** AUDIT-PY-001
- **Finding:** Name resolver doesn't handle comprehension scopes correctly
- **Affected area:** `frontends/python/src/resolver.rs`
- **Evidence:** Inspected resolver implementation; comprehension scope handling is missing
- **Impact:** Medium — may misresolve symbols in comprehensions
- **Likelihood:** High — comprehensions are common in Python
- **Confidence:** High — directly observed in code
- **Type:** Observed defect
- **Recommended action:** Add comprehension scope handling before Tier 2 designation

**Finding 2:**
- **ID:** AUDIT-PY-002
- **Finding:** Test coverage for error cases is insufficient
- **Affected area:** `frontends/python/tests/`
- **Evidence:** Reviewed test suite; few tests for malformed input or error paths
- **Impact:** Medium — errors may not be handled correctly
- **Likelihood:** Medium — depends on input quality
- **Confidence:** High — directly observed in tests
- **Type:** Observed gap
- **Recommended action:** Add error case tests before Tier 2 designation

**Finding 3:**
- **ID:** AUDIT-PY-003
- **Finding:** Performance on large files is unknown
- **Affected area:** `frontends/python/src/parser.rs`
- **Evidence:** No performance tests or benchmarks exist
- **Impact:** Unknown — could be a problem
- **Likelihood:** Unknown — not tested
- **Confidence:** Medium — absence of evidence
- **Type:** Unknown risk
- **Recommended action:** Add performance benchmarks for large files

### Summary

**Overall assessment:**
Python frontend is close to Tier 2 readiness but has a few gaps that should be addressed before designation.

**Key themes:**
- Name resolver needs edge case handling
- Test coverage needs improvement for error cases
- Performance characteristics are unknown

**Positive observations:**
- Parser implementation is solid
- Happy path test coverage is good
- Integration with Tree-sitter is clean

**Areas of concern:**
- Comprehension scope handling is missing
- Error case testing is insufficient
- No performance characterization

### Recommendations

**Immediate actions (high priority):**
- [ ] Fix comprehension scope handling in resolver
- [ ] Add error case tests

**Short-term actions (medium priority):**
- [ ] Add performance benchmarks
- [ ] Test on real-world Python projects

**Long-term actions (low priority):**
- [ ] Consider more sophisticated name resolution algorithms

**Process improvements:**
- [ ] Add performance testing to frontend test requirements

### Follow-up

**Who is responsible for follow-up?**
Frontend team

**When should this audit be repeated?**
After comprehension scope handling is implemented

**How will findings be tracked?**
Updated in findings-index.md; issues created in tracker

## Best practices

1. **Be specific about scope:** Clearly state what you did and didn't inspect
2. **Evidence-based:** Base findings on inspected evidence, not assumptions
3. **Prioritize findings:** Not all findings are equal; prioritize by impact and likelihood
4. **Actionable recommendations:** Each recommendation should have a clear owner and action
5. **Track coverage limits:** Be honest about what you didn't inspect

## Related documentation

- [`README.md`](README.md) — Audit program overview
- [`audit-scales.md`](audit-scales.md) — Audit scales
- [`audit-types.md`](audit-types.md) — Audit types
- [`finding-format.md`](finding-format.md) — Finding format

## Evidence basis

This template is based on software audit best practices. One audit has been recorded; use `findings-index.md` for current finding status.

## Last updated

2026-12-06
