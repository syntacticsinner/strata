# Audit Types

This document describes the different types of audits and their purposes. It is audit-process guidance.

## Overview

Different audit types focus on different concerns. Choose the type based on what you're trying to assess.

## Audit types

### Repository and agent-readiness audit

**Purpose:** Assess whether the repository is well-structured and whether agents can work effectively in it.

**Scope:**
- Repository structure and organization
- Documentation completeness and accuracy
- Build and test infrastructure
- Agent instructions (AGENTS.md)
- Entry points and navigation

**Evidence to inspect:**
- Repository layout
- All documentation files
- Build configuration
- Test infrastructure
- AGENTS.md and agent workflows

**Expected findings:**
- Structural issues (confusing organization, missing directories)
- Documentation gaps (missing or outdated docs)
- Infrastructure gaps (no build, no tests)
- Agent workflow issues (unclear instructions, missing guidance)

**When to use:**
- At project start
- Periodically to assess agent effectiveness
- After major structural changes

---

### Architecture and dependency-boundary audit

**Purpose:** Assess whether the architecture is coherent and whether dependency boundaries are appropriate.

**Scope:**
- Architectural decisions and their implementation
- Dependency relationships between subsystems
- Interface contracts
- Layering and separation of concerns
- Coupling and cohesion

**Evidence to inspect:**
- Architecture documentation
- Decision records
- Code structure and dependencies
- Interface definitions
- Dependency graphs

**Expected findings:**
- Architectural violations (circular dependencies, inappropriate coupling)
- Missing architectural decisions
- Inconsistencies between documented and actual architecture
- Unclear or missing interfaces

**When to use:**
- Before exposing APIs as stable
- After major architectural changes
- When architectural issues keep recurring

---

### Subsystem and interface audit

**Purpose:** Assess a specific subsystem's implementation and its interfaces.

**Scope:**
- Subsystem implementation
- Exposed interfaces
- Interface contracts
- Error handling
- Test coverage

**Evidence to inspect:**
- Subsystem source code
- Interface definitions
- Tests for the subsystem
- Documentation
- Usage examples

**Expected findings:**
- Implementation bugs
- Interface design issues
- Missing error handling
- Test coverage gaps
- Documentation gaps

**When to use:**
- Before exposing a subsystem as stable
- When a subsystem has significant changes
- When a subsystem is causing issues

---

### Language/frontend support and semantic-fidelity audit

**Purpose:** Assess how well a language frontend captures the language's semantics.

**Scope:**
- Frontend implementation
- Semantic accuracy
- Supported language features
- Error handling
- Test coverage

**Evidence to inspect:**
- Frontend source code
- Test suite
- Language specification
- Compiler behavior (for comparison)
- Sample code

**Expected findings:**
- Semantic inaccuracies
- Unsupported language features
- Poor error handling
- Test coverage gaps
- Performance issues

**When to use:**
- When a frontend reaches a new tier
- Before exposing a frontend as stable
- When semantic issues are reported

---

### Build, configuration, and variant-model audit

**Purpose:** Assess how well build systems and configurations are modeled.

**Scope:**
- Build system frontends
- Configuration parsing
- Variant support
- Generated code tracking
- Dependency modeling

**Evidence to inspect:**
- Build system frontend code
- Build configuration files
- Test builds
- Variant test cases
- Generated code mappings

**Expected findings:**
- Incorrect build modeling
- Missing configuration support
- Incomplete variant support
- Poor generated code tracking
- Dependency resolution issues

**When to use:**
- When adding support for a new build system
- When build modeling issues are reported
- Before exposing build modeling as stable

---

### Data model, identity, provenance, and uncertainty audit

**Purpose:** Assess the fact model, identity handling, provenance tracking, and uncertainty representation.

**Scope:**
- Fact schema
- Identity assignment
- Provenance tracking
- Uncertainty representation
- Derivation chains

**Evidence to inspect:**
- Fact model code
- Schema definitions
- Sample fact records
- Provenance tracking implementation
- Uncertainty handling

**Expected findings:**
- Identity collisions or ambiguities
- Missing provenance
- Incorrect uncertainty representation
- Derivation chain issues
- Schema inconsistencies

**When to use:**
- After major data model changes
- When identity or provenance issues are reported
- Periodically to assess data model health

---

### Incremental computation and invalidation audit

**Purpose:** Assess whether incremental computation and cache invalidation work correctly.

**Scope:**
- Dependency tracking
- Cache key computation
- Invalidation logic
- Cache hit rates
- Performance of incremental updates

**Evidence to inspect:**
- Dependency tracking code
- Cache implementation
- Invalidation logic
- Performance metrics
- Test cases for incrementality

**Expected findings:**
- Incorrect dependency tracking
- Cache key collisions
- Over-invalidation or under-invalidation
- Poor cache hit rates
- Performance regressions

**When to use:**
- After incremental computation changes
- When caching issues are reported
- When performance degrades

---

### Testing, coverage, and reproducibility audit

**Purpose:** Assess test coverage, test quality, and reproducibility of tests.

**Scope:**
- Test suite
- Test coverage
- Test quality (flaky tests, slow tests)
- Reproducibility
- Test infrastructure

**Evidence to inspect:**
- All test files
- Coverage reports
- CI test results
- Test documentation
- Fixture data

**Expected findings:**
- Coverage gaps
- Flaky tests
- Slow tests
- Poor test quality
- Infrastructure issues

**When to use:**
- Periodically (e.g., quarterly)
- Before releases
- When test quality issues are reported

---

### Reliability, resource-limit, and failure-isolation audit

**Purpose:** Assess whether the system handles failures gracefully and respects resource limits.

**Scope:**
- Error handling
- Resource limits (memory, CPU, time)
- Failure isolation
- Recovery mechanisms
- Timeout handling

**Evidence to inspect:**
- Error handling code
- Resource limit configuration
- Failure scenarios
- Recovery logic
- Monitoring and logging

**Expected findings:**
- Poor error handling
- Missing resource limits
- Failures that cascade
- Lack of recovery mechanisms
- Missing timeouts

**When to use:**
- Before exposing to untrusted input
- When reliability issues are reported
- Periodically for safety-critical components

---

### Security and untrusted-input audit

**Purpose:** Assess how the system handles untrusted input and potential security issues.

**Scope:**
- Input parsing and validation
- Filesystem access
- Network access
- Plugin sandboxing
- Secret handling
- Dependency vulnerabilities

**Evidence to inspect:**
- Parser implementations
- Filesystem access code
- Network access code
- Plugin runtime
- Dependency manifests
- Security policies

**Expected findings:**
- Input validation issues
- Unsafe filesystem access
- Unsafe network access
- Insufficient sandboxing
- Exposed secrets
- Vulnerable dependencies

**When to use:**
- Before handling untrusted repositories
- Before plugin system release
- Periodically for security review
- After security incidents

---

### Documentation accuracy and staleness audit

**Purpose:** Assess whether documentation is accurate, complete, and up-to-date.

**Scope:**
- All documentation files
- Code comments
- API documentation
- Architecture documentation
- User guides

**Evidence to inspect:**
- Documentation files
- Source code
- API definitions
- User feedback (if available)
- Change history

**Expected findings:**
- Outdated documentation
- Inaccurate documentation
- Missing documentation
- Inconsistent documentation
- Unclear documentation

**When to use:**
- Periodically (e.g., quarterly)
- Before releases
- When documentation issues are reported

---

### Performance and scalability audit

**Purpose:** Assess performance characteristics and scalability.

**Scope:**
- Performance benchmarks
- Resource usage
- Scalability tests
- Hot paths
- Bottlenecks

**Evidence to inspect:**
- Benchmark results
- Profiling data
- Resource metrics
- Load test results
- Performance regression tests

**Expected findings:**
- Performance regressions
- Resource leaks
- Scalability bottlenecks
- Inefficient algorithms
- Missing optimizations

**When to use:**
- Before releases
- When performance issues are reported
- Periodically for performance monitoring
- After major changes

---

### Release or milestone readiness audit

**Purpose:** Assess readiness for a release or milestone against acceptance criteria.

**Scope:**
- Acceptance criteria
- Feature completeness
- Known issues
- Stability
- Documentation
- Performance

**Evidence to inspect:**
- Feature implementations
- Test results
- Known issues
- Performance benchmarks
- Documentation
- Release notes

**Expected findings:**
- Missing features
- Failed acceptance criteria
- Blocker bugs
- Incomplete documentation
- Performance regressions

**When to use:**
- Before each release
- Before major milestones
- Before exposing stable APIs

## Choosing the right type

Consider:
- **What concern are you investigating?** Choose the type that matches
- **What is the scope?** Combine types if needed
- **What is the risk?** Prioritize types that address high-risk areas

## Related documentation

- [`README.md`](README.md) — Audit program overview
- [`audit-scales.md`](audit-scales.md) — Audit scales
- [`audit-template.md`](audit-template.md) — Audit template

## Evidence basis

This document is based on software quality best practices. One architecture review has been recorded; other audit types remain available for future work.

## Last updated

2026-12-06
