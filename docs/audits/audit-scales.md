# Audit Scales

This document describes when to use each audit scale. It is audit-process guidance.

## Overview

Different situations call for audits at different scales. Choosing the right scale ensures audits are efficient and effective without being overly burdensome.

## Audit scales

### 1. Change-level audit

**Purpose:** Focused review of the files, contracts, tests, and docs affected by a small change.

**When to use:**
- After implementing a feature or bug fix
- Before merging a PR that affects core functionality
- When adding a new function or module
- When refactoring within a subsystem

**Scope:**
- Files changed in the change
- Tests for the changed code
- Documentation affected by the change
- Interfaces or contracts modified
- Immediate dependencies of changed code

**Evidence to inspect:**
- Changed source files
- Added or modified tests
- Updated documentation
- Interface definitions
- Build configuration (if changed)

**Expected output:**
- List of findings specific to the change
- Verification that tests pass
- Verification that documentation is updated
- Assessment of whether the change meets acceptance criteria

**Time investment:** Minutes to a few hours

**Example:**
- After implementing a new analysis pass, audit:
  - The analysis implementation
  - Tests for the analysis
  - Documentation updates
  - Integration with the analysis scheduler

### 2. Subsystem audit

**Purpose:** Structured review of one module or integration and its immediate dependencies.

**When to use:**
- When a subsystem reaches a maturity milestone
- Before exposing a subsystem as a stable API
- When a subsystem has had many incremental changes without review
- When a subsystem is causing recurring issues

**Scope:**
- The subsystem's code
- Tests for the subsystem
- Documentation for the subsystem
- Interfaces the subsystem exposes
- Dependencies the subsystem relies on
- Integration points with other subsystems

**Evidence to inspect:**
- All source files in the subsystem
- Test suite and coverage
- Architecture documentation
- Interface contracts
- Dependency usage
- Error handling
- Performance characteristics (if relevant)

**Expected output:**
- Assessment of subsystem maturity
- List of design issues or technical debt
- Test coverage gaps
- Documentation gaps
- Integration concerns
- Recommendations for improvement

**Time investment:** Hours to a day

**Example:**
- Audit the Python frontend:
  - Parser implementation
  - Name resolver
  - Test coverage
  - Integration with fact store
  - Documentation
  - Performance on sample projects

### 3. Cross-cutting audit

**Purpose:** Review across multiple subsystems for a shared concern.

**When to use:**
- For security reviews across the system
- For performance analysis across components
- For consistency checks (e.g., error handling patterns)
- For compliance or policy reviews
- When an issue keeps appearing in different subsystems

**Scope:**
- Multiple subsystems related to the concern
- Cross-cutting interfaces
- Shared infrastructure
- Configuration and policies
- Documentation across subsystems

**Evidence to inspect:**
- Code in all relevant subsystems
- Shared libraries or utilities
- Configuration files
- Policies and conventions
- Error handling patterns
- Logging and monitoring

**Expected output:**
- Assessment of the concern across the system
- Inconsistencies identified
- Security or performance issues
- Policy violations
- Recommendations for standardization

**Time investment:** Days to a week

**Example:**
- Security audit for untrusted input handling:
  - All parser frontends
  - Build system frontends
  - Plugin runtime
  - Filesystem access patterns
  - Network access patterns

### 4. Repository baseline audit

**Purpose:** Time-bounded assessment of broad repository maturity, structure, documentation, and risks.

**When to use:**
- At project milestones
- Before major releases
- Periodically (e.g., quarterly) to track overall health
- When the project has grown significantly since the last audit

**Scope:**
- Entire repository structure
- Documentation completeness and accuracy
- Build and test infrastructure
- Dependency management
- Code organization
- Architecture decisions
- Known risks and blockers

**Evidence to inspect:**
- Repository layout and organization
- All documentation
- Build configuration
- Test infrastructure
- Dependency manifests
- Sample of code across subsystems
- Decision records
- Issue tracker (if available)

**Expected output:**
- Overall maturity assessment
- Structural issues
- Documentation gaps
- Infrastructure gaps
- Risk inventory
- Recommendations for repository health

**Time investment:** Several days to a week

**Example:**
- Quarterly repository baseline audit:
  - Review documentation for staleness
  - Check test coverage trends
  - Assess dependency health
  - Review architectural decision records
  - Identify technical debt

### 5. Release or milestone readiness audit

**Purpose:** Targeted check against declared acceptance criteria and known risks before a significant milestone.

**When to use:**
- Before each release
- Before major version changes
- Before exposing new APIs as stable
- When the project is preparing for external use

**Scope:**
- Acceptance criteria for the milestone
- Known risks and blockers
- Features planned for the milestone
- Stability and reliability
- Documentation for users
- Migration guides (if applicable)

**Evidence to inspect:**
- Feature implementations
- Test results
- Performance benchmarks
- Known issues
- User documentation
- API documentation
- Release notes

**Expected output:**
- Go/no-go recommendation
- List of blockers
- List of known issues with severity
- Assessment of acceptance criteria met
- Recommendations for release

**Time investment:** Days

**Example:**
- v0.1.0 release readiness audit:
  - Verify all planned features are implemented
  - Check test coverage and results
  - Review documentation completeness
  - Assess known bugs and their severity
  - Verify performance targets are met

### 6. Longitudinal audit

**Purpose:** Comparison against prior audit findings to determine whether risks improved, worsened, or remain unresolved.

**When to use:**
- Periodically (e.g., annually)
- After major architectural changes
- To track improvement or regression in known risks
- To assess the effectiveness of prior remediation efforts

**Scope:**
- Prior audit findings
- Current state of the repository
- Changes since the prior audit
- Remediation efforts undertaken

**Evidence to inspect:**
- Prior audit reports
- Current findings index
- Changes made since prior audit
- Metrics and trends
- New documentation or code

**Expected output:**
- Comparison of findings over time
- Assessment of improvement or regression
- Effectiveness of prior remediation
- New risks that have emerged
- Recommendations for continued improvement

**Time investment:** Days

**Example:**
- Annual longitudinal audit:
  - Compare against prior year's baseline audit
  - Check which findings were resolved
  - Identify which findings persist
  - Assess new risks that emerged
  - Evaluate overall trend in repository health

## Choosing the right scale

Consider:
- **Scope of change:** Small change → change-level; large change → subsystem or cross-cutting
- **Risk level:** High risk → broader audit; low risk → focused audit
- **Time available:** Limited time → focused audit; more time → broader audit
- **Milestone:** Pre-release → release readiness; periodic → baseline or longitudinal
- **Recurring issues:** Cross-cutting concern → cross-cutting audit

## Combining scales

Scales can be combined:
- A release readiness audit may include change-level audits for specific features
- A baseline audit may include subsystem audits for critical components
- A longitudinal audit compares against prior audits of various scales

## Related documentation

- [`README.md`](README.md) — Audit program overview
- [`audit-types.md`](audit-types.md) — Audit types
- [`audit-template.md`](audit-template.md) — Audit template

## Evidence basis

This document is based on software quality best practices. One lightweight architecture review has been recorded; other scales remain available for future work.

## Last updated

2026-12-06
