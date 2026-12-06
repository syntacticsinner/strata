# Findings Index

This document tracks audit findings and their resolution status. Finding status reflects the current implementation state.

## Overview

This index provides a centralized view of all audit findings, their status, and their resolution. Update this index whenever:
- A new audit is conducted
- A finding is added
- A finding's status changes
- A finding is resolved

## Findings

| ID | Finding | Affected Area | Type | Impact | Likelihood | Status | Follow-up |
|----|---------|---------------|------|--------|------------|--------|-----------|
| F1 | Variant model exists, but conditional compilation is still parsed unconditionally outside Rust CFG-derived data-flow facts; build-configuration variants remain underived | core, frontends | Risk | High | Certain (as analyses deepen) | In progress | Extend variant derivation to remaining producers and build configuration |
| F2 | Canonical semantic-model schema implemented; language-specific resolution remains in project layers by design | frontends, cli, core::concepts | Risk | High | Certain at language #4 | Resolved | Keep new consumers on `SemanticFile`; revisit if frontend-specific shapes leak back |
| F3 | Language/tool version detection exists; capability facts and version-gated semantic checks remain unimplemented | core, frontends | Gap | Medium | Certain | In progress | Record versions as facts (done); add capability facts under the variant model |

*Source: [2026-12-06-scaling-architecture-review.md](2026-12-06-scaling-architecture-review.md)*

## Summary statistics

**Total findings:** 3
**Open:** 0
**In progress:** 2
**Resolved:** 1
**Wontfix:** 0
**Deferred:** 0

**By type:**
- Observed defects: 0
- Risks: 2
- Gaps: 1
- Design questions: 0
- Missing evidence: 0
- Improvement opportunities: 0

**By impact:**
- Critical: 0
- High: 2
- Medium: 1
- Low: 0

## Adding findings

When adding a finding:

1. Assign a unique ID
2. Add the finding to the table above
3. Create a detailed finding record (can be inline in the audit report or a separate file)
4. Update the summary statistics

## Updating findings

When a finding's status changes:

1. Update the status in the table
2. Update the summary statistics
3. If resolved, note the resolution date and how it was resolved

## Finding lifecycle

1. **Open:** Finding is created, not yet addressed
2. **In progress:** Work is being done to address the finding
3. **Resolved:** Finding is fixed or mitigated
4. **Wontfix:** Finding is accepted as-is (document rationale)
5. **Deferred:** Finding is deferred to future work (document when to revisit)

## Prioritization

Findings should be prioritized by:
1. **Impact:** Critical > High > Medium > Low
2. **Likelihood:** Very high > High > Medium > Low > Very low
3. **Type:** Observed defects > Risks > Design questions > Missing evidence > Improvement opportunities

## Audit history

| Audit | Type | Scale | Date | Findings | Auditor |
|-------|------|-------|------|----------|---------|
| 2026-12-06-scaling-architecture-review.md | Architecture review | Lightweight | 2026-12-06 | 3 | Devin |

## Example entry

Once audits are conducted, entries will look like:

| ID | Finding | Affected Area | Type | Impact | Likelihood | Status | Follow-up |
|----|---------|---------------|------|--------|------------|--------|-----------|
| AUDIT-SEC-001 | Parser doesn't handle deeply nested structures safely | `frontends/python/src/parser.rs` | Observed defect | High | Medium | In progress | Issue #42 |
| AUDIT-PERF-001 | Cache invalidation may be too coarse-grained | Storage subsystem | Risk | Medium | High | Open | Issue #57 |
| AUDIT-ARCH-001 | Unclear whether fact schema should be versioned | Fact schema design | Design question | High | Certain | Open | TBD |

## Related documentation

- [`README.md`](README.md) — Audit program overview
- [`finding-format.md`](finding-format.md) — Finding format

## Evidence basis

Three findings were recorded by the 2026-12-06 scaling/architecture review. F2 is resolved by the canonical semantic-model implementation; F1 and F3 remain in progress because variant derivation and version/capability semantics are only partially implemented.

## Last updated

2026-12-06
