# Architecture Overview

This document describes the intended architecture of Strata. The technical blueprint proposes this direction; parts of it are implemented, and unmarked sections remain proposed.

## High-level vision

Strata is a **compiler platform plus a knowledge graph plus a family of analysis engines**—not one enormous parser or one giant intermediate representation.

The goal is to build a programmable, incremental, cross-language semantic infrastructure for software that can:

- Build models of projects at multiple abstraction levels
- Query those models with evidence and provenance
- Compare models across revisions and configurations
- Explain conclusions with derivation chains
- Scale to large repositories through incremental computation

## Core architectural principles

### 1. Evidence, provenance, and uncertainty are first-class

Every conclusion should be inspectable:
- Where it came from
- What assumptions it relies on
- What could contradict it
- Which parts remain unknown

Fact records include provenance: source location, frontend or analysis pass, input revision, configuration, assumptions, certainty category, and derivation links.

See [`decisions/evidence-first.md`](../../docs/decisions/evidence-first.md) for the decision record.

### 2. Multiple representations, not a universal IR

A single universal IR tends to either be too low-level to capture project concepts or so general that it loses language-specific semantics.

Instead, Strata uses a **semantic fabric** of multiple connected representations:

| Representation | What it captures |
|---|---|
| Source model | Files, tokens, syntax, comments, source ranges |
| Language semantic model | Symbols, types, visibility, overloads, macros, generics |
| Control-flow model | Blocks, branches, loops, returns, exceptions |
| Data-flow model | Definitions, uses, transformations, taint-like provenance |
| Resource and effect model | State changes, resource lifetimes, I/O, effects |
| Build model | Targets, options, generators, dependencies, configurations |
| Workflow model | Cross-file, cross-language, cross-tool sequences |
| Concept model | Roles, responsibilities, protocols, architecture |
| Historical model | Changes to structure, facts, concepts over time |

These are connected by typed relationships. For example, a workflow node might point to a build target, which produces an artifact, which contains a symbol, which participates in a control-flow path, which contributes evidence to a concept classification.

See [`decisions/no-universal-ir.md`](../../docs/decisions/no-universal-ir.md) for the decision record and [`representations.md`](representations.md) for details.

### 3. Shared concepts, not lowest-common-denominator semantics

A C++ template instantiation, a Rust trait resolution, a Python dynamic attribute lookup, and a shell variable expansion should not be forced into identical semantics.

Instead:
- Preserve each language's native facts
- Define shared concepts (e.g., "possible call target," "produced artifact," "value derived from this input")
- Annotate shared facts with origin and analysis method
- Represent missing semantic detail as unknown or approximate

### 4. Explicit mappings between levels

Every translation between representations should be recorded:
- Source construct to compiler-generated construct
- Macro or template expansion chains
- Workflow inference rules that group functions into concepts

This makes the model auditable and explains why an analysis reached its conclusion.

### 5. Configuration as first-class variants

A project may compile differently under different operating systems, feature flags, compiler options, debug/release modes, optional dependencies, environment variables, or target architectures.

Do not store one "project truth" when the project has several materially different configurations. Represent variants explicitly and compare them.

## Programming language strategy

Different parts of the system use different languages based on their responsibilities:

| Language | Role | Strengths | Caution |
|---|---|---|---|
| Rust | Core platform, orchestration, storage clients, query services | Systems programming, reliability, performance | Direct integration with some compiler internals may be awkward |
| C++ | Selected compiler integrations | Natural fit for C++ compiler infrastructure | Keep isolated; don't make it the default |
| Python | Research prototypes, experiments, evaluation harnesses | Fast iteration for trying ideas | Don't make Python the canonical data model |
| TypeScript | Optional UI, editor extension, graph explorer | Productive for interactive visualization | Keep analysis semantics outside the UI |
| SQL | Durable storage queries | Strong for structured facts, constraints, aggregations | Not sufficient alone for semantic graph traversal |
| Datalog-like | Declarative rules and multi-hop analyses | Expresses recursive relationships elegantly | Requires careful design around complexity |

See [`decisions/core-platform-language.md`](../../docs/decisions/core-platform-language.md) for the decision record.

## Logical services

A very large implementation could be organized as these logical services:

1. **Workspace service** — Repository discovery, revisions, configurations, file inventory
2. **Build-model service** — Build-system parsing, target graphs, generators, variants
3. **Frontend workers** — Language-specific parsing and semantic extraction
4. **Canonical fact service** — Typed facts, provenance, identity, versioning, schemas
5. **IR services** — Control-flow, data-flow, effect, resource, workflow representations
6. **Analysis scheduler** — Dependency-aware pass execution and incremental invalidation
7. **Concept engine** — Reusable, testable higher-level definitions
8. **Query service** — Graph, relational, recursive, structured API queries
9. **Diagnostic and explanation service** — Evidence graphs, summaries, uncertainty, reporting
10. **History service** — Semantic diffs and longitudinal analysis
11. **Plugin runtime** — Isolated frontends, rules, domain-specific models
12. **User interfaces** — CLI, editor, API, graph explorer, dashboards
13. **Change-planning interface** — Integration with code-change tools

These do not need to be separate networked processes initially. Start as modular libraries in one executable and separate components only when isolation, scaling, or independent release cadence justifies it.

## System boundaries

### Trusted vs. untrusted

- **Trusted:** Core platform, analysis engines, storage, canonical fact service
- **Untrusted:** Source projects, build scripts, plugins, optional execution

The analyzer must treat source projects as untrusted input and handle malformed files, deeply nested structures, huge generated files, cyclic dependencies, unusual encodings, and hostile inputs robustly.

### Determinism

For the same source snapshot, configuration, frontend versions, and analysis definitions, results should be reproducible. Record any nondeterministic inputs.

### Incrementality

Analysis results should declare what they depend on. When an input changes, invalidate only results that depend on it—unless the change affects a broader dependency such as a public interface or build configuration.

## Key architectural questions (open)

The following questions remain open and should be resolved during implementation:

- **Storage technology:** Specific choices for relational store, graph indexes, content-addressed storage
- **Compiler integration priorities:** Which languages and compilers to integrate first
- **Analysis language design:** Exact syntax and semantics for the declarative rule system
- **Incrementality granularity:** How fine-grained dependency tracking should be
- **Plugin security model:** Specific permissions and isolation mechanisms
- **Concept representation:** How to balance flexibility with testability

## Related documentation

- [`representations.md`](representations.md) — Detailed description of each representation
- [`frontend-model.md`](frontend-model.md) — Language frontend architecture
- [`storage-and-query.md`](storage-and-query.md) — Storage and query architecture
- [`analysis-engines.md`](analysis-engines.md) — Analysis engine portfolio
- [`detection-capabilities.md`](detection-capabilities.md) — Catalog of detectable defect/error classes
- [`concepts.md`](concepts.md) — Higher-level concept system
- [`cross-language.md`](cross-language.md) — Cross-language workflow modeling
- [`../planning/project-dreaming-synthesis.md`](../planning/project-dreaming-synthesis.md) — Exploratory far-future directions synthesized from dreaming reports

## Evidence basis

This architecture document is based on the accompanying technical blueprint. Partial implementation exists (Rust workspace, scanner, build-model parsing, fact store with search/reachability, graph library, eight language frontends with CFG lowering, fifteen data-flow analyses, plugin runtime v1); most of this document remains proposed.

## Last updated

2026-12-12
