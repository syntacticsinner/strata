# Decision: Use Rust for the Core Platform

**Status:** Proposed
**Date:** 2026-12-06

## Context and forces

Strata is a long-running, memory-intensive application that will:
- Parse large repositories
- Manage graphs and caches
- Run concurrent analyses
- Handle malformed inputs robustly

The system needs a core platform that provides:
- Reliable systems programming
- High performance
- Memory safety
- Concurrency support
- Good tooling and ecosystem

At the same time, the system must integrate with:
- Multiple language compilers (some in C++)
- Various build systems
- Potential Python-based research prototypes
- Possible TypeScript-based UI

## Decision

Use Rust as the default language for the core platform, including:
- Orchestration and coordination
- File and project models
- Durable identifiers
- Graph and query services
- Diagnostics
- Incremental analysis
- Most shared infrastructure

Allow other languages for specific purposes:
- C++ for selected compiler integrations
- Python for research prototypes
- TypeScript for optional UI
- SQL for storage queries

## Alternatives considered

### Alternative 1: Use C++ for the core platform

**Pros:**
- Direct integration with C++ compiler infrastructure
- Large ecosystem of systems programming libraries
- Familiar to many compiler developers

**Cons:**
- Memory safety concerns (manual memory management, undefined behavior)
- Slower compilation times for large codebases
- More prone to certain classes of bugs
- Tooling is generally less modern than Rust's

### Alternative 2: Use Go for the core platform

**Pros:**
- Good concurrency support
- Fast compilation
- Simple language
- Good standard library

**Cons:**
- Garbage collection may be undesirable for predictable performance
- Less control over memory layout
- Less suitable for low-level systems programming
- Smaller ecosystem for compiler-related work

### Alternative 3: Use Python for the core platform

**Pros:**
- Fast iteration for prototyping
- Large ecosystem
- Good for data exploration

**Cons:**
- Performance concerns for large-scale analysis
- Global interpreter limits concurrency
- Not suitable for low-level systems programming
- Would make Python the canonical data model (undesirable)

### Alternative 4: Use multiple languages for the core

**Pros:**
- Can use the best language for each component

**Cons:**
- Increased complexity from language boundaries
- Fragmented tooling and build process
- Harder to maintain consistency
- Performance overhead from cross-language calls

## Consequences and trade-offs

### Positive consequences

- **Memory safety:** Rust's ownership model prevents many classes of bugs
- **Performance:** No garbage collection, predictable performance
- **Concurrency:** Good support for safe concurrent programming
- **Tooling:** Modern tooling (cargo, rustfmt, clippy)
- **Ecosystem:** Growing ecosystem, particularly for systems programming

### Negative consequences

- **Compiler integration:** Some compiler integrations may be awkward through FFI
- **Learning curve:** Rust has a steeper learning curve than some alternatives
- **Compilation time:** Rust compilation can be slow for large projects
- **Ecosystem maturity:** Some domains have fewer libraries than C++ or Python

### Trade-offs

- Accepting FFI complexity for some compiler integrations in exchange for memory safety
- Accepting Rust's learning curve in exchange for long-term maintainability
- Accepting compilation time in exchange for compile-time guarantees

## Evidence or research links

- Technical blueprint section 3: "Programming language strategy"
- Rust compiler as an example of a compiler with multiple representation stages
- General knowledge of Rust's strengths for systems programming

## Assumptions and conditions

### Assumptions

- Rust's FFI capabilities are sufficient for necessary compiler integrations
- The performance benefits of Rust outweigh the learning curve
- Rust's ecosystem will continue to grow

### Conditions for revisiting

- If Rust FFI proves insufficient for critical compiler integrations
- If Rust's ecosystem proves inadequate for a major component
- If performance characteristics don't meet requirements
- If team expertise makes Rust impractical

## Related decisions

- [`no-universal-ir.md`](no-universal-ir.md) — Multiple representations architecture
- [`evidence-first.md`](evidence-first.md) — Evidence-first data model

## Implementation notes

When implementing:
- Start with Rust for the core platform
- Keep C++ integrations behind narrow interfaces
- Ensure Python prototypes can be ported to Rust for production
- Design stable internal contracts for cross-language boundaries

## Evidence basis

This decision is based on the technical blueprint's recommendation and general knowledge of Rust's strengths for systems programming. No implementation exists to validate this choice.

## Last updated

2026-12-06
