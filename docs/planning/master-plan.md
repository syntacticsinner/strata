# Master Planning Document

This document organizes Strata's future work across three horizons. It is a planning layer, not a replacement for the implementation roadmap: the roadmap says what is next, while this document says how the next, middle, and long-term work should fit together without creating integration debt.

## Planning horizons

### Near term: complete Phase 2

**Goal:** turn the current vertical slice into a credible general analysis substrate.

Primary areas:

- deepen language and build-model coverage
- make variants, versions, and generated artifacts first-class across producers
- expand data-flow and build a real analysis scheduler
- make fact storage queryable and incrementally invalidated
- harden the plugin runtime and define stable payload contracts
- improve CLI ergonomics and documentation

Near-term success means a second real project can be analyzed with explicit coverage, provenance, and known limitations.

### Mid term: Phases 3–4

**Goal:** make Strata usable interactively and trustworthy at real-project scale.

Primary areas:

- language-server/editor integration
- graph explorer and web UI
- real-world corpus and benchmarks
- performance profiling and optimization
- reliability, failure recovery, and resource limits
- security hardening and plugin sandboxing
- release automation and supported interfaces

Mid-term success means Strata can answer useful questions quickly on medium-sized projects and explain what it could not analyze.

### Long term: semantic platform

**Goal:** evolve from a useful analyzer into a programmable software-understanding platform.

Primary areas:

- compiler-backed semantic extraction where needed
- richer representations: resource/effect, workflow, historical, ecosystem models
- declarative rules and multi-hop analysis
- cross-language workflow and boundary modeling
- diagnostics and change-planning interfaces
- longitudinal project intelligence
- interoperability with external code-intelligence formats
- secure extensibility for plugins, build execution, and remote workloads
- storage/query scale driven by measured corpus bottlenecks
- optional formal verification and high-assurance analyses

Long-term success means Strata can model not only what code says, but how systems behave, evolve, and fail.

## Exploratory synthesis input: project dreaming

The eight 2026-12-09 `project-dreaming` reports expanded the possibility space beyond the current roadmap. Their canonical integration is [`project-dreaming-synthesis.md`](project-dreaming-synthesis.md); the reports themselves remain exploratory artifacts.

The synthesis does not change this plan. It identifies strategic questions that should be answered before any dreaming-derived direction is promoted:

- Whether Strata's wedge is understanding/explanation, agent-facing decision support, or change planning/verification.
- Whether the product boundary remains read-only evidence or eventually includes planning and write-capable change.
- Whether temporal identity (LT6) should shape storage/schema decisions now rather than later.

It also reinforces existing gates: coverage/diagnostics contracts, provenance/certainty labels, corpus baselines, plugin trust tiers, and privacy models must mature before ambitious directions can be evaluated.

## Cross-horizon principles

1. **Evidence before cleverness.** Every new representation or inference must preserve provenance, assumptions, certainty, and known unknowns.
2. **Contracts before breadth.** New languages, engines, plugins, and UIs should consume stable schemas rather than ad-hoc CLI shapes.
3. **Variants are dimensions, not copies.** Do not enumerate every platform, version, and feature combination; tag facts and evaluate configurations on demand.
4. **Unknown is a result.** Unsupported constructs should produce structured gaps, not silent omissions or confident guesses.
5. **Incremental by design.** Every producer should declare inputs, outputs, assumptions, and invalidation scope before it becomes expensive.
6. **Depth before surface area.** Prefer one excellent vertical capability over many shallow integrations.
7. **Measure with real projects.** Fixtures prove correctness; corpus projects prove usefulness and scale.
8. **Keep the escape hatch.** Prefer modular adapters, stable interfaces, and reversible choices where the future is uncertain.

## Cross-cutting contracts

See [`integration-contracts.md`](integration-contracts.md) for the detailed contract list. The short version:

- **Identity:** snapshot-local entity keys plus confidence-scored durable links where rename/move/refactor evidence supports them.
- **Facts:** versioned fact families with producer, source, variant, assumptions, and provenance.
- **Semantic model:** canonical per-file vocabulary plus language-specific extension points.
- **Analysis:** typed passes declaring inputs, outputs, dependencies, precision, cost, and limitations.
- **Variants:** configuration constraints shared by source, build, analysis, and concept facts.
- **Evidence:** explanations should be machine-readable first and human-readable second.
- **Plugins:** stable versioned payloads independent of any one language or UI, with explicit trust levels.
- **Interchange:** external code-intelligence formats remain adapters with provenance and coverage limits.
- **Storage:** one logical fact model over rebuildable physical projections chosen by measurements.
- **APIs:** CLI, LSP, web, plugin, and interchange surfaces should all consume the same underlying model.

## Horizon dependency map

```text
Near term (Phase 2)
  canonical semantic model + variants + versions
  build-model coverage + generated artifacts
  richer analyses + scheduler/invalidation
  plugin protocol v1 + entity payloads
        |
        v
Mid term (Phases 3–4)
  LSP/UI over stable facts and queries
  corpus benchmarks and performance work
  reliability/security/release hardening
        |
        v
Long term
  compiler-backed frontends
  declarative rules + workflow/effect models
  change planning + longitudinal intelligence
  interoperability + secure extensibility
  storage/query scale + formal/high-assurance analysis
```

The critical path is not “more languages first.” It is making the existing substrate trustworthy enough that each new language or analysis can plug into shared identity, variants, evidence, invalidation, and query contracts.

## Decision gates

Before implementation enters each horizon, these decisions should be resolved or explicitly deferred:

### Before more Phase 2 breadth

- ~~Whether the canonical semantic model needs a schema-version field now~~ — resolved: `SEMANTIC_SCHEMA_VERSION` (now 2) plus `extensions`/`diagnostics` on `SemanticFile` (decision `canonical-semantic-model.md`)
- ~~Whether entity IDs need a durable identity layer beyond `file::symbol`~~ — resolved: snapshot-local `EntityKey`s now; durable UIDs deferred (decision `entity-identity.md`)
- ~~Whether analysis facts should move to normalized tables instead of JSON-only payloads~~ — partially resolved: normalized lookup columns + indexes landed (caller/callee, function, name, concept, module, ecosystem, diag_kind); full table normalization remains open
- Which build systems deserve the next parser after Cargo/CMake/Meson/package.json — Maven/Gradle landed (`strata maven`/`strata gradle`); next candidates still open
- Whether plugins need persistent sessions before richer integrations — still open (protocol v1 is one-request/one-response)

### Before Phase 3 UI work

- Whether LSP is the first interface or whether a CLI/query API should stabilize first
- Which query languages/APIs the UI will consume
- Whether graph data is projected from facts on demand or materialized
- How diagnostics and uncertainty are represented to users
- What performance budget editor queries must meet

### Before long-term formal/runtime analysis

- Which languages justify compiler-integrated backends
- Whether Strata will ingest or export external index formats such as SCIP
- How much runtime evidence, if any, should enter the model
- Whether user-supplied contracts become a first-class fact family
- Which high-assurance claims can be proven versus only inferred
- Which trust tiers and sandbox mechanisms are required before non-local plugins or build execution
- Which storage/query benchmarks justify physical projections beyond SQLite/FTS5

## Recommended sequencing principles

- Complete one coherent Phase 2 increment before starting another large subsystem.
- Add schema/version fields before adding many fact producers.
- Add a second real-project corpus target before adding a third language frontend.
- Add query APIs before building UIs.
- Add declarative rules before adding more hardcoded analyses.
- Add measured performance baselines before optimizing blindly.
- Add sandboxing before accepting untrusted plugins.

## Open questions

- ~~Should Strata become primarily a CLI, a service, an editor platform, or all three?~~ Resolved by [`decisions/product-direction.md`](../decisions/product-direction.md): all surfaces, CLI first, LSP most long-term useful, library later, service on demand.
- Should the canonical fact store remain SQLite until a measured bottleneck appears? *(still open — corpus benchmarks will answer)*
- Should external index formats be an import/export boundary rather than a core dependency? *(leaning yes per interchange research; adapter selection still open)*
- Should long-term ambition prioritize breadth of languages or depth of reasoning? *(leaning depth per master-plan principle; [`decisions/next-frontend-depth.md`](../decisions/next-frontend-depth.md) applies it near-term)*
- ~~What is the minimum useful product?~~ Direction set by [`decisions/product-direction.md`](../decisions/product-direction.md): understanding/explanation first, then agent-facing, memory, change.
- ~~Should the product wedge remain read-only understanding/evidence, or shift toward agent-facing decision support and change planning?~~ Resolved: wedge sequence understanding → agent-facing → memory → change; read-only now, write-capable later.
- ~~Should Strata ever move beyond read-only analysis into evidence-typed change planning or write-capable modification?~~ Resolved: yes, later, gated behind trust tiers/sandboxing/human approval.

## Related documents

- [`near-term-phase-2.md`](near-term-phase-2.md)
- [`mid-term-phase-3-4.md`](mid-term-phase-3-4.md)
- [`long-term-vision.md`](long-term-vision.md)
- [`project-dreaming-synthesis.md`](project-dreaming-synthesis.md)
- [`research-backlog.md`](research-backlog.md)
- [`integration-contracts.md`](integration-contracts.md)

## Evidence basis

Based on repository documentation and source inspection on 2026-12-08. Planned and speculative items are explicitly labeled; they are not claims about implemented behavior.

## Last updated

2026-12-11
