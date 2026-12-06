# Finding Format

This document describes the format for recording audit findings. All is **proposed**, not implemented.

## Finding format

Each finding should include the following fields:

### ID

**Stable identifier** for the finding. Use a consistent format:
- Prefix with audit type (e.g., `AUDIT-SEC-001` for security finding)
- Or use a simpler sequential ID if preferred

Example: `AUDIT-SEC-001`, `FINDING-042`

### Finding

**Concise description** of what was found. Be specific and clear.

Example: "Parser doesn't handle deeply nested structures safely"

### Affected area

**Where the finding applies.** Be as specific as possible.

Examples:
- File: `frontends/python/src/parser.rs`
- Directory: `frontends/python/`
- Subsystem: Build model service
- Cross-cutting: Error handling across all frontends

### Evidence and locations inspected

**What evidence supports this finding.** Reference specific files, lines, or areas.

Examples:
- "Inspected `parser.rs` lines 150-200; recursion has no depth limit"
- "Reviewed all frontend test suites; none include malformed input tests"
- "Checked dependency manifests; several dependencies have known vulnerabilities"

### Impact and likelihood

**Assess the impact and likelihood with rationale.**

**Impact:** How severe is this if it occurs?
- Critical: Could cause data loss, security breach, or system failure
- High: Significant user impact or major functionality broken
- Medium: Moderate user impact or minor functionality broken
- Low: Minimal user impact or cosmetic issue

**Likelihood:** How likely is this to occur?
- Very high: Almost certain to occur
- High: Likely to occur in normal operation
- Medium: Possible but not certain
- Low: Unlikely to occur
- Very low: Extremely unlikely

**Rationale:** Brief explanation for the impact and likelihood assessment.

Example:
- Impact: High — could cause denial of service on malicious input
- Likelihood: Medium — requires malicious input, but parser is exposed to untrusted repositories
- Rationale: Deep recursion without limits can cause stack overflow on deeply nested structures

### Confidence

**How confident are you in this finding?**

- High: Directly observed, clear evidence
- Medium: Inferred from evidence, some uncertainty
- Low: Hypothetical, limited evidence

**Known limitations:** What limits your confidence?

Example:
- Confidence: High — directly observed in code
- Limitations: None

or

- Confidence: Medium — inferred from code structure, not tested at runtime
- Limitations: Haven't tested with actual malicious input

### Type

**Categorize the finding:**

- **Observed defect:** Confirmed bug or issue
- **Risk:** Potential problem that hasn't occurred yet
- **Design question:** Architectural concern that needs discussion
- **Missing evidence:** Insufficient information to assess
- **Improvement opportunity:** Suggestion for enhancement (not a defect)

### Recommended next action

**What should be done about this finding?** Be specific.

Examples:
- "Add recursion depth limit to parser"
- "Add test cases for malformed input"
- "Review and approve this architectural decision"
- "Conduct research to answer this question"
- "Document this behavior more clearly"

### Status

**Current status of the finding:**

- Open: Not yet addressed
- In progress: Being addressed
- Resolved: Fixed or mitigated
- Wontfix: Accepted as-is
- Deferred: Deferred to future work

### Follow-up link

**Link to where this finding is being tracked** (issue tracker, project board, etc.).

Example: "Issue #123" or "TBD"

## Example findings

### Example 1: Observed defect

**ID:** AUDIT-SEC-001

**Finding:** Parser doesn't handle deeply nested structures safely

**Affected area:** `frontends/python/src/parser.rs:150-200`

**Evidence and locations inspected:**
- Inspected parser implementation; recursion has no depth limit
- Reviewed error handling; no stack overflow protection

**Impact and likelihood:**
- Impact: High — could cause denial of service on malicious input
- Likelihood: Medium — requires malicious input, but parser is exposed to untrusted repositories
- Rationale: Deep recursion without limits can cause stack overflow

**Confidence:** High — directly observed in code

**Type:** Observed defect

**Recommended next action:** Add recursion depth limit and stack overflow protection

**Status:** Open

**Follow-up link:** Issue #42

---

### Example 2: Risk

**ID:** AUDIT-PERF-001

**Finding:** Cache invalidation may be too coarse-grained

**Affected area:** Storage subsystem, cache invalidation logic

**Evidence and locations inspected:**
- Reviewed cache invalidation implementation
- Invalidates entire module when any file in module changes
- No performance testing on incremental updates

**Impact and likelihood:**
- Impact: Medium — may cause unnecessary recomputation
- Likelihood: High — will occur whenever files are edited
- Rationale: Coarse invalidation is inefficient for frequent edits

**Confidence:** Medium — inferred from code, not yet measured

**Type:** Risk

**Recommended next action:** Add performance benchmarks for incremental updates; consider finer-grained invalidation if needed

**Status:** Open

**Follow-up link:** Issue #57

---

### Example 3: Design question

**ID:** AUDIT-ARCH-001

**Finding:** Unclear whether fact schema should be versioned per analysis or globally

**Affected area:** Fact schema design, storage subsystem

**Evidence and locations inspected:**
- Reviewed fact schema documentation
- Reviewed decision records
- No explicit decision on schema versioning strategy

**Impact and likelihood:**
- Impact: High — affects ability to evolve schema over time
- Likelihood: Certain — will need to evolve schema
- Rationale: Schema will change; need strategy for versioning

**Confidence:** High — absence of decision is clear

**Type:** Design question

**Recommended next action:** Create decision record for schema versioning strategy

**Status:** Open

**Follow-up link:** TBD

---

### Example 4: Missing evidence

**ID:** AUDIT-TEST-001

**Finding:** Unknown whether cross-language workflow inference works correctly

**Affected area:** Workflow model, cross-language analysis

**Evidence and locations inspected:**
- Reviewed workflow model implementation
- Reviewed test suite
- No tests for cross-language workflows
- No real-world projects with multiple languages tested

**Impact and likelihood:**
- Impact: High — cross-language workflows are a key differentiator
- Likelihood: Unknown — not tested
- Rationale: Untested functionality may have bugs

**Confidence:** Medium — absence of tests is clear, but correctness is unknown

**Type:** Missing evidence

**Recommended next action:** Add cross-language workflow tests using a real multi-language project

**Status:** Open

**Follow-up link:** Issue #89

---

### Example 5: Improvement opportunity

**ID:** AUDIT-DOC-001

**Finding:** Architecture diagrams would improve documentation

**Affected area:** Architecture documentation

**Evidence and locations inspected:**
- Reviewed all architecture docs
- Text descriptions are thorough
- No visual diagrams

**Impact and likelihood:**
- Impact: Low — documentation is still useful without diagrams
- Likelihood: N/A — this is an enhancement, not a problem
- Rationale: Diagrams would make architecture easier to understand

**Confidence:** High — directly observed in documentation

**Type:** Improvement opportunity

**Recommended next action:** Consider adding architecture diagrams when time permits

**Status:** Deferred

**Follow-up link:** Issue #101

## Best practices

1. **Be specific:** Clearly describe what was found and where
2. **Evidence-based:** Reference the evidence that supports the finding
3. **Assess impact:** Don't treat all findings as equally severe
4. **Be honest about confidence:** Distinguish observed from inferred from hypothetical
5. **Recommend action:** Each finding should have a clear next step
6. **Track status:** Keep findings updated as they are addressed

## Related documentation

- [`README.md`](README.md) — Audit program overview
- [`audit-template.md`](audit-template.md) — Audit template
- [`findings-index.md`](findings-index.md) — Findings index

## Evidence basis

This format is based on software audit best practices. No findings have been recorded yet.

## Last updated

2026-12-06
