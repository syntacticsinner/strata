# Planning

This directory contains forward-looking implementation and research plans for Strata. It complements the living roadmap in [`../development/implementation-roadmap.md`](../development/implementation-roadmap.md): the roadmap tracks current status, while these documents organize what should be decided, researched, and sequenced before larger features land.

## Purpose

The goal is to make future work easier to integrate safely. Before adding languages, engines, editors, plugins, corpora, or ambitious analysis capabilities, Strata needs stable contracts for:

- entity identity and provenance
- fact schemas and migrations
- configuration variants
- semantic-model extensions
- analysis orchestration and invalidation
- plugin payloads and protocol versions
- query and UI APIs
- corpus and evaluation baselines
- historical identity and entity matching
- plugin/build trust and sandboxing
- external code-intelligence interchange
- storage/query projections

## Documents

| Document | Scope |
|---|---|
| [`master-plan.md`](master-plan.md) | Cross-horizon sequencing, principles, and integration contracts |
| [`project-dreaming-synthesis.md`](project-dreaming-synthesis.md) | Synthesis of the eight exploratory dreaming reports; maps speculative directions to existing workstreams without committing them |
| [`capability-extensions.md`](capability-extensions.md) | Distilled catalog of candidate analytical extensions (deeper reasoning, new targets, finding lifecycle, evaluation, agent surfaces) from the 2026-12-12 brainstorm; ideation labels, not commitments |
| [`near-term-phase-2.md`](near-term-phase-2.md) | Detailed planning for the current Phase 2 expansion |
| [`mid-term-phase-3-4.md`](mid-term-phase-3-4.md) | Planning for editor integration, UI, scale, corpus, and production hardening |
| [`long-term-vision.md`](long-term-vision.md) | Ambitious long-term directions and the conditions required to pursue them |
| [`research-backlog.md`](research-backlog.md) | External research questions that should be answered before decisions |
| [`integration-contracts.md`](integration-contracts.md) | Proposed contracts every new subsystem should satisfy |
| [`performance-and-efficiency.md`](performance-and-efficiency.md) | Lossless performance plan: measured baseline, parse/product reuse, caching, store paths, parallelism, incremental reruns |

## Status labels

Planning documents use the same evidence discipline as the rest of the repository:

- **Implemented:** exists in the workspace today
- **Planned:** intended work with a concrete next step
- **Proposed:** direction worth considering, not yet committed
- **Research needed:** requires external evidence before a decision
- **Speculative:** exploratory idea; valuable only if it survives validation

## Update triggers

Update this directory when:

- A roadmap item is completed or re-scoped
- A new architectural decision affects future work
- Research resolves an open planning question
- A planned subsystem reaches implementation and its contract changes
- The project gains a new major capability area

## Related documentation

- [`../project-status.md`](../project-status.md) — current implementation state
- [`../development/implementation-roadmap.md`](../development/implementation-roadmap.md) — canonical task queue
- [`../architecture/overview.md`](../architecture/overview.md) — intended architecture
- [`../risks-and-unknowns.md`](../risks-and-unknowns.md) — unresolved risks
- [`../research/README.md`](../research/README.md) — external research notes

## Evidence basis

Created 2026-12-08 from `docs/project-status.md`, the implementation roadmap, architecture docs, decisions, prior research, audits, and inspection of the Rust workspace.

## Last updated

2026-12-12
