# Decision: Use Multiple Representations Instead of a Universal IR

**Status:** Accepted
**Date:** 2026-12-06
**Accepted:** 2026-12-06 (promoted following `docs/audits/2026-12-06-scaling-architecture-review.md` finding F2)

## Context and forces

A traditional approach to multi-language analysis is to build a single universal intermediate representation (IR) that all languages translate into. However, this approach has challenges:

- A universal IR that is low-level enough to capture all languages loses high-level semantic information
- A universal IR that is high-level enough to capture project concepts struggles with language-specific semantics
- Different languages have fundamentally different semantics (e.g., C++ templates vs. Python dynamic attributes)
- Forcing all languages into one representation either loses information or creates an overly complex IR

Strata needs to:
- Preserve language-specific semantics where they matter
- Enable cross-language queries and analysis
- Support multiple abstraction levels (syntax, semantics, workflows, concepts)
- Maintain provenance and explainability

## Decision

Use multiple connected representations (a "semantic fabric") instead of a single universal IR:

- **Source model:** Files, tokens, syntax, comments, source ranges
- **Language semantic model:** Symbols, types, visibility, overloads, macros, generics
- **Control-flow model:** Blocks, branches, loops, returns, exceptions
- **Data-flow model:** Definitions, uses, transformations, provenance
- **Resource and effect model:** State changes, resource lifetimes, I/O, effects
- **Build model:** Targets, options, generators, dependencies, configurations
- **Workflow model:** Cross-file, cross-language, cross-tool sequences
- **Concept model:** Roles, responsibilities, protocols, architecture
- **Historical model:** Changes to structure, facts, concepts over time

These representations are connected by typed relationships and explicit mappings.

Use shared concepts (e.g., "possible call target," "produced artifact") rather than forcing all languages into identical semantics.

## Alternatives considered

### Alternative 1: Single universal IR

**Pros:**
- Simpler conceptual model (one representation to rule them all)
- Easier to implement cross-language analyses (everything is in the same format)
- Single query language and optimization

**Cons:**
- Either too low-level (loses project concepts) or too high-level (loses language semantics)
- Complex to design to accommodate all language features
- Hard to evolve (changes affect all languages)
- Provenance and explainability are harder (many layers of translation)

### Alternative 2: One IR per language family

**Pros:**
- Fewer IRs than full per-language approach
- Can group similar languages (e.g., all C-like languages)

**Cons:**
- Still loses some language-specific semantics
- Language families are not always clear-cut
- Doesn't solve the fundamental problem of universal vs. specific

### Alternative 3: No explicit representations, direct analysis

**Pros:**
- No intermediate layer to design and maintain
- Can analyze each language in its native form

**Cons:**
- Hard to do cross-language analysis
- No shared query interface
- Each analysis must handle all language specifics
- No unified fact model

## Consequences and trade-offs

### Positive consequences

- **Preserves semantics:** Each language's native semantics are preserved
- **Flexibility:** Can add new representations without breaking existing ones
- **Explainability:** Explicit mappings make it clear how conclusions were reached
- **Evolution:** Each representation can evolve independently
- **Query flexibility:** Can query at the right abstraction level for the question

### Negative consequences

- **Complexity:** More representations to design, implement, and maintain
- **Mapping complexity:** Need to implement and maintain mappings between representations
- **Storage complexity:** Need to store multiple interconnected representations
- **Learning curve:** More concepts for developers to understand

### Trade-offs

- Accepting increased complexity in exchange for semantic fidelity and explainability
- Accepting more implementation work in exchange for flexibility and evolvability
- Accepting a steeper learning curve in exchange for a more powerful system

## Evidence or research links

- Technical blueprint section 2: "The most important architectural decision: no single 'universal IR'"
- MLIR reference as an example of multi-level IR design (inspiration, not direct adoption)
- General knowledge of challenges with universal IRs in compiler design

## Assumptions and conditions

### Assumptions

- The benefits of semantic fidelity outweigh the complexity of multiple representations
- Explicit mappings can be implemented efficiently
- Queries can be optimized across multiple representations
- The system can manage the complexity through good abstractions

### Conditions for revisiting

- If the complexity proves unmanageable in practice
- If performance of cross-representation queries is inadequate
- If maintaining mappings proves too burdensome
- If a universal IR design emerges that solves the trade-offs

## Related decisions

- [`core-platform-language.md`](core-platform-language.md) — Core platform language choice
- [`evidence-first.md`](evidence-first.md) — Evidence-first data model

## Implementation notes

When implementing:
- Start with a minimal set of representations (source, semantic, one analysis IR)
- Add representations incrementally as needed
- Design mappings carefully and make them explicit
- Provide query APIs that can navigate across representations
- Consider materialized views for common cross-representation queries

## Representation priorities

For the initial vertical slice:
1. Source model (essential for all analysis)
2. Language semantic model (essential for one language)
3. Control-flow model (needed for one analysis)
4. Build model (needed for project understanding)
5. Concept model (needed for high-level queries)

Add other representations as needed for specific use cases.

## Evidence basis

This decision is based on the technical blueprint's recommendation and is partially validated by the canonical `core::semantic_model`, shared CFG/data-flow model, and multiple connected fact representations.

## Last updated

2026-12-06
