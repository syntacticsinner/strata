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

### False assurance from evidence-typed claims

**Description:** Dreaming-derived directions such as semantic referees, change plans, compliance evidence, estimation inputs, and coverage reports could be misread as proofs or complete answers if certainty/coverage labels are weak.

**Likelihood:** Medium
**Impact:** High
**Mitigation:**
- Require coverage, precision/recall, assumptions, and known-unknown fields on any promoted direction.
- Prefer bounded probes that report uncertainty before schema or product work.
- Keep equivalence, compliance, and estimation claims explicitly inferential.

**Status:** Open
**Related:** [`planning/project-dreaming-synthesis.md`](planning/project-dreaming-synthesis.md), [`decisions/evidence-first.md`](decisions/evidence-first.md)

---

### Privacy and surveillance creep

**Description:** Behavioral surface, cognitive-state inference, runtime telemetry, hosted agent memory, contributor metrics, business-rule extraction, and latent-need research could become surveillance or over-inference if boundaries are weak.

**Likelihood:** Medium
**Impact:** High
**Mitigation:**
- Treat behavioral/cognitive/production data as a separate trust class requiring consent, minimization, and redaction.
- Keep latent-need directions behind user research and explicit non-surveillance policy.
- Do not add hosted memory or telemetry without a decision record.

**Status:** Open
**Related:** [`planning/long-term-vision.md`](planning/long-term-vision.md), [`research/plugin-and-build-sandboxing.md`](research/plugin-and-build-sandboxing.md)

---

### Scope creep into write-capable, translation, or compliance domains

**Description:** The dreaming reports expand Strata from read-only understanding toward change generation, translation, preservation, and regulated evidence. Each is strategically plausible but can dilute the semantic substrate if promoted too early.

**Likelihood:** High
**Impact:** High
**Mitigation:**
- Keep all dreaming directions Proposed/Speculative until a bounded probe and decision record exist.
- Gate write-capable change behind trust tiers, sandboxing, and human approval.
- Gate compliance/translation work behind provenance, loss-accounting, and legal review.

**Status:** Open
**Related:** [`planning/project-dreaming-synthesis.md`](planning/project-dreaming-synthesis.md), [`planning/master-plan.md`](planning/master-plan.md)

---

### Metaphor-driven design

**Description:** Organism, sediment, fire, Rosetta, ark, and sandpile framings are useful search heuristics but can become requirements without measurable mechanism.

**Likelihood:** Medium
**Impact:** Medium
**Mitigation:**
- Require each promoted direction to name the developer pain, mechanism, and falsifying evidence.
- Prefer probes over narratives; archive directions that cannot produce measurable outputs.
- Keep metaphors in reports/synthesis, not in contracts or schemas.

**Status:** Open
**Related:** [`planning/project-dreaming-synthesis.md`](planning/project-dreaming-synthesis.md)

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

**Status:** Resolved — SQLite fact store (`core::fact_store`, JSON payloads canonical + normalized columns per demonstrated query pattern per [`decisions/storage-normalization.md`](decisions/storage-normalization.md)) plus `core::cache::ContentCache` content-addressed analysis artifacts; no dedicated graph database (graph indexes over SQLite `idx_*` columns; performance plan P6 requires a documented bottleneck first). Verified 2026-12-19.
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

**Status:** Resolved — priority order executed: eight language frontends (Rust, Python, Go, Java, C, C++, JS, TS) with `semantic_model` lowering, CFGs, and project call graphs, plus build parsers for Make/Cargo/CMake(+presets/compile_commands)/Meson/npm(package.json+tsconfig)/Gradle/Maven feeding the canonical `BuildProject` layer. Verified 2026-12-19.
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

**Status:** Resolved (direction) — [`research/declarative-rule-language-options.md`](research/declarative-rule-language-options.md) (2026-12-19) records the convergent substrate: Datalog-over-facts, non-recursive first (Angle production precedent), rules-as-data (TOML/`Predicate` pattern), no OO-class surface (QL trap). Concrete syntax/semantics still need a decision record when a consumer exists.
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

**Status:** Resolved — `core::concept_file` parses versioned TOML concept definitions (`op`-tagged predicate tables over the `Predicate` vocabulary) composed with builtins under unique-name enforcement; `[concepts] paths`/`disable` config; decision [`decisions/concept-definition-files.md`](decisions/concept-definition-files.md). Verified 2026-12-19.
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

**Status:** Resolved — graph indexes over the SQLite fact store: normalized `caller`/`callee`/`function`/`name`/`concept`/`module`/`ecosystem`/`diag_kind` columns with `idx_*` indexes plus `core::graph` traversal queries; no graph database introduced (consistent with `storage-normalization` posture and performance plan P6). Verified 2026-12-19.
**Related:** Storage and query architecture

---

### Product wedge and audience

**Question:** Should Strata's first wedge be developer understanding, agent-facing evidence, decision support, change planning, or organizational memory?

**Impact:** High
**How to resolve:**
- Use the dreaming synthesis and user research to compare wedges.
- Require a decision record before promoting agent-facing or change-planning surfaces.
- Keep CLI/query contracts product-neutral until the wedge is chosen.

**Status:** Resolved — [`decisions/product-direction.md`](decisions/product-direction.md): all wedges pursued in priority order understanding → agent-facing → memory → change.
**Related:** [`planning/project-dreaming-synthesis.md`](planning/project-dreaming-synthesis.md), [`planning/long-term-vision.md`](planning/long-term-vision.md)

---

### Read-only vs. change-capable boundary

**Question:** Should Strata remain a read-only evidence platform, or should it eventually plan, verify, or perform code changes?

**Impact:** High
**How to resolve:**
- Define trust tiers, sandbox requirements, and human-approval boundaries before any write-capable probe.
- Start with evidence-typed change plans, not direct modification.
- Create a decision record if change execution enters scope.

**Status:** Resolved — [`decisions/product-direction.md`](decisions/product-direction.md): read-only now; write-capable later via evidence-typed change plans behind trust tiers and human approval.
**Related:** [`decisions/`](decisions/), [`research/automated-refactoring-and-change-planning.md`](research/automated-refactoring-and-change-planning.md)

---

### Temporal identity foundation posture

**Question:** Should LT6 entity matching/history be treated as a later feature, or as a foundation that shapes storage and schema now?

**Impact:** High
**How to resolve:**
- Keep entity keys snapshot-local until the identity contract is stable.
- Design fact envelopes so durable links can be added without migration debt.
- Run the LT6 spike before longitudinal/ecological directions depend on it.

**Status:** Resolved — [`decisions/product-direction.md`](decisions/product-direction.md): foundation now (additive-schema discipline, stable ids, snapshot/revision fields), matcher as a later feature after the entity-key contract stabilizes.
**Related:** [`research/historical-entity-identity.md`](research/historical-entity-identity.md), [`research/temporal-knowledge-graphs-and-longitudinal-software-intelligence.md`](research/temporal-knowledge-graphs-and-longitudinal-software-intelligence.md)

---

### Analysis boundary beyond the repository

**Question:** How far should Strata look beyond source: dependencies, runtime behavior, issue trackers, production telemetry, or non-code domains?

**Impact:** High
**How to resolve:**
- Require privacy, provenance, and trust models before runtime/behavioral/hosted evidence.
- Pilot non-code domains only after the code substrate proves generalizable.
- Treat boundary expansion as a decision record, not an incremental assumption.

**Status:** Unknown
**Related:** [`planning/long-term-vision.md`](planning/long-term-vision.md), [`architecture/cross-language.md`](architecture/cross-language.md)

---

### Latent needs validation method

**Question:** How can Strata test unarticulated developer needs without surveilling users or building speculative features?

**Impact:** Medium
**How to resolve:**
- Use interviews, diary studies, and opt-in telemetry research before product commitments.
- Prefer probes that measure misunderstanding/workaround signals from existing artifacts over cognitive inference.
- Keep behavioral/cognitive directions behind explicit consent and non-surveillance policy.

**Status:** Unknown
**Related:** [`planning/project-dreaming-synthesis.md`](planning/project-dreaming-synthesis.md), [`planning/research-backlog.md`](planning/research-backlog.md)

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

2026-12-19
