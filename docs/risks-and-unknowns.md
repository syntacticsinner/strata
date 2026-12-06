# Risks and Unknowns

This document tracks material risks and unresolved questions for Strata. Risks and unknowns remain open until evidence or implementation resolves them.

## Overview

This document distinguishes risks (potential problems) from unknowns (things we don't yet know). Both are tracked so they can be investigated and resolved.

## Risks

### Architectural complexity

**Description:** The proposed architecture is very ambitious, with multiple representations, many analysis engines, and cross-language modeling. This complexity may be difficult to implement and maintain.

**Likelihood:** High
**Impact:** High
**Mitigation:**
- Start with a vertical slice to validate the architecture
- Simplify if complexity proves unmanageable
- Add incrementally rather than building everything at once
- Prioritize the most valuable components first

**Status:** Open
**Related:** Architecture docs, implementation roadmap

---

### Scope creep

**Description:** The breadth of proposed features (many languages, many analysis engines, many representations) could delay reaching a usable vertical slice.

**Likelihood:** High
**Impact:** High
**Mitigation:**
- Strictly prioritize the vertical slice
- Defer additional languages and analyses until after the slice works
- Use decision records to defend against scope expansion
- Regularly review progress against the roadmap

**Status:** Open
**Related:** Implementation roadmap

---

### Technology lock-in

**Description:** Early choices (e.g., specific storage backend, specific parser library) may be difficult to change later.

**Likelihood:** Medium
**Impact:** Medium
**Mitigation:**
- Design stable interfaces between components
- Use adapters for external dependencies
- Document decision rationale for future revisiting
- Prefer widely-used, well-maintained technologies

**Status:** Open
**Related:** Decision records

---

### Performance unknowns

**Description:** The performance characteristics of the proposed multi-representation approach are untested. May not scale to large repositories.

**Likelihood:** Medium
**Impact:** High
**Mitigation:**
- Include performance testing in the vertical slice
- Profile early and often
- Design for caching and incrementality from the start
- Be prepared to simplify representations if performance is inadequate

**Status:** Open
**Related:** Storage and query architecture, testing docs

---

### Maintainability

**Description:** The complexity of maintaining multiple language frontends and analysis engines at production quality may be unsustainable.

**Likelihood:** Medium
**Impact:** High
**Mitigation:**
- Focus on a small number of languages initially
- Design for community contributions to language frontends
- Invest in good testing infrastructure
- Document patterns and conventions clearly

**Status:** Open
**Related:** Frontend model, testing docs

---

### Compiler integration instability

**Description:** Compiler internals are often unstable and version-specific. Relying on them may require constant maintenance.

**Likelihood:** High
**Impact:** Medium
**Mitigation:**
- Isolate compiler integrations behind narrow interfaces
- Use stable public APIs where available
- Accept that some integrations may lag behind compiler releases
- Consider contributing to compiler projects for stable APIs

**Status:** Open
**Related:** Frontend model, decision on core platform language

---

### Plugin security

**Description:** If plugins are supported, ensuring they are properly sandboxed and don't compromise security is challenging.

**Likelihood:** Medium
**Impact:** High
**Mitigation:**
- Design sandboxing from the start
- Use established sandboxing technologies where possible
- Grant minimal permissions by default
- Audit plugin code before allowing in production

**Status:** Open
**Related:** Architecture overview (security section)

---

### Evidence and provenance overhead

**Description:** Tracking provenance for every fact may add significant storage and performance overhead.

**Likelihood:** Medium
**Impact:** Medium
**Mitigation:**
- Design efficient provenance storage
- Consider materialized views for queries that don't need full provenance
- Profile and optimize early
- Allow optional provenance where appropriate

**Status:** Open
**Related:** Evidence-first decision, storage architecture

---

## Unknowns

### Storage technology choices

**Question:** Which specific storage technologies should be used? (Relational database, graph database, content-addressed storage, etc.)

**Impact:** High
**How to resolve:**
- Prototype with simple technologies (e.g., SQLite) for the vertical slice
- Evaluate performance and scalability
- Research options for production-grade storage
- Create decision record when choosing

**Status:** Unknown
**Related:** Storage and query architecture

---

### Compiler integration priorities

**Question:** Which languages and compilers should we integrate with first? Which provide the most value vs. effort?

**Impact:** High
**How to resolve:**
- Choose sample project for vertical slice based on practical considerations
- Evaluate which compiler integrations are most feasible
- Consider community need and available expertise
- Create decision record

**Status:** Unknown
**Related:** Implementation roadmap, frontend model

---

### Analysis language design

**Question:** What should the declarative analysis language look like? Syntax, semantics, expressiveness?

**Impact:** High
**How to resolve:**
- Start with embedded rules in Rust for the vertical slice
- Gain experience with what analyses need
- Research Datalog and similar languages
- Design language based on actual needs
- Create decision record

**Status:** Unknown
**Related:** Analysis engines architecture

---

### Incrementality granularity

**Question:** How fine-grained should dependency tracking and cache invalidation be? Statement-level? Function-level? File-level?

**Impact:** Medium
**How to resolve:**
- Start with coarse-grained invalidation for the vertical slice
- Measure performance
- Refine based on actual usage patterns
- Create decision record

**Status:** Unknown
**Related:** Storage and query architecture, incremental computation

---

### Plugin security model

**Question:** What specific permissions and isolation mechanisms should plugins have? How to enforce them?

**Impact:** High
**How to resolve:**
- Research existing plugin security models
- Design permission system based on principle of least privilege
- Prototype sandboxing mechanisms
- Create decision record

**Status:** Unknown
**Related:** Architecture overview (security section)

---

### Concept representation

**Question:** How to represent concept definitions formally? How to balance flexibility with testability?

**Impact:** Medium
**How to resolve:**
- Start with simple concept definitions for the vertical slice
- Gain experience with what works
- Iterate on the representation
- Create decision record

**Status:** Unknown
**Related:** Concepts architecture

---

### Sample project choice

**Question:** Which project should be used for the initial vertical slice?

**Impact:** High
**How to resolve:**
- Evaluate candidates based on: multiple languages, build system, generated code, nontrivial workflow
- Consider project size (not too large, not too small)
- Consider familiarity and available expertise
- Create decision record

**Status:** Resolved — synthetic fixture at `tests/fixtures/vertical-slice/` per [`decisions/sample-project.md`](decisions/sample-project.md)
**Related:** Implementation roadmap

---

### Graph database vs. graph indexes

**Question:** Should we use a dedicated graph database or build graph indexes over a relational store?

**Impact:** Medium
**How to resolve:**
- Prototype with relational store + indexes for vertical slice
- Evaluate performance
- Research graph database options
- Create decision record based on evidence

**Status:** Unknown
**Related:** Storage and query architecture

---

## Risk management process

1. **Identify risks:** Add risks to this document as they are discovered
2. **Assess impact and likelihood:** Use the table above
3. **Plan mitigation:** Document mitigation strategies
4. **Track status:** Update status as risks are addressed
5. **Review periodically:** Reassess risks at project milestones

## Unknown resolution process

1. **Identify unknowns:** Add unknowns to this document as they are discovered
2. **Assess impact:** How important is it to resolve this?
3. **Plan resolution:** How will we investigate?
4. **Track status:** Update status when resolved
5. **Document decisions:** When resolved, create a decision record

## Related documentation

- [`../decisions/`](../decisions/) — Decision records
- [`../architecture/`](../architecture/) — Architecture documentation
- [`../audits/`](../audits/) — Audit findings may reveal new risks

## Evidence basis

This document is based on the technical blueprint and general risk assessment for complex software projects. Implementation progress is tracked in `project-status.md` and the roadmap.

## Last updated

2026-12-06
