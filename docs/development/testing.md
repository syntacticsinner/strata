# Testing

This document describes testing expectations and strategies for Strata. Mostly **proposed**; a first suite exists (see "Current state").

## Current state (2026-12-06, roadmap 1.11)

- **Unit tests:** co-located `#[cfg(test)]` modules in every crate — scanner, Makefile/Cargo/CMake parsers, generated artifacts, fact store, graph, dataflow, concept engine, semantic diff, versions/variants/config, and the language frontends (Rust/Python/Go/C/C++/JavaScript/TypeScript)
- **Integration tests:** `cli/tests/integration.rs` runs the Phase 1 pipeline and early Phase 2 call-graph coverage end-to-end against `tests/fixtures/vertical-slice/` and `tests/fixtures/go-sample/` (scan → build → symbols → dataflow → calls → concepts → query → diff → fact store) with positive, negative, and ambiguous cases
- **Fixture revisions:** `vertical-slice/` and pinned `vertical-slice-r2/` for diff tests; `cargo-sample/`, `go-sample/`, `c-sample/`, `cpp-sample/`, and `ts-sample/` cover manifest/module parsing and call graphs; `cpp-sample/` also exercises the C++ CFG lowering end-to-end
- **CI:** `cargo test` runs in `.github/workflows/ci.yml` on PRs and pushes to `main`, alongside clippy/fmt, a conventional-PR-title check, `cargo deny` (see `deny.toml`), and `cargo machete` scoped to workspace members. Run locally with `cargo deny check` and `cargo machete` inside each of `core/`, `cli/`, `frontends/`
- **Coverage:** no coverage tooling wired yet. `cargo llvm-cov` or `cargo tarpaulin` are the intended reporters; deferred to conserve CI minutes. Run locally with e.g. `cargo llvm-cov --workspace`
- **Not yet:** differential tests vs. compilers, metamorphic tests, real-project corpus, per-concept versioned test suites

## Overview

Strata is a complex system that analyzes other systems. Testing Strata requires multiple strategies: unit tests, integration tests, differential tests, metamorphic tests, and real-project corpus evaluation.

## Testing pyramid

```
        /\
       /  \      Real-project corpus
      /____\     (end-to-end validation)
     /      \
    /        \   Integration tests
   /__________\  (component interaction)
  /            \
 /              \ Unit tests
/________________\ (individual functions)
```

Each layer has a role:
- **Unit tests:** Fast, isolated tests of individual components
- **Integration tests:** Tests of component interactions
- **Real-project corpus:** Validation against real projects at scale

## Unit tests

### Purpose

Test individual functions, types, and modules in isolation.

### When to write

- For any non-trivial function
- For error handling paths
- For edge cases and boundary conditions
- For data transformations

### Best practices

- Mock external dependencies (filesystem, network, storage)
- Test both success and failure paths
- Test edge cases (empty inputs, null values, maximum sizes)
- Keep tests fast (aim for < 100ms per test)

### Example

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_symbol_resolution_in_scope() {
        let mut scope = Scope::new();
        scope.add_symbol("foo", Symbol::function("foo"));
        let result = scope.resolve("foo");
        assert!(result.is_some());
    }

    #[test]
    fn test_symbol_resolution_not_found() {
        let scope = Scope::new();
        let result = scope.resolve("nonexistent");
        assert!(result.is_none());
    }
}
```

## Integration tests

### Purpose

Test interactions between components (e.g., frontend + storage + query).

### When to write

- When components interact through APIs
- When testing end-to-end workflows
- When testing data flow through the system

### Best practices

- Use real components, not mocks
- Test realistic scenarios
- Include both happy paths and error paths
- Use fixture data for reproducibility

### Example scenarios

- Parse a file → Extract symbols → Store in fact store → Query symbols
- Build model → Frontend analysis → Data-flow analysis → Result storage
- Concept definition → Evidence collection → Classification → Explanation

## Frontend test suites

Each language frontend should have a comprehensive test suite:

### Grammar and parser tests
- Valid syntax parses correctly
- Invalid syntax produces appropriate errors
- Error recovery works for incomplete files
- All language constructs are covered

### Name-resolution tests
- Local symbols resolve correctly
- Scope boundaries are respected
- Shadowing is handled correctly
- Unresolved symbols are marked as unknown

### Type and configuration cases
- Type annotations are parsed
- Type information is extracted where available
- Compiler options affect semantics
- Different configurations produce different results

### Macro, template, and generated-code cases
- Macros expand correctly
- Template instantiations are tracked
- Generated code maps to source
- Complex metaprogramming scenarios

### Malformed-input recovery tests
- Deeply nested structures don't crash
- Huge files are handled gracefully
- Unusual encodings are supported
- Hostile inputs are rejected safely

### Source-mapping tests
- Source ranges are accurate
- Mappings through macros are preserved
- Generated-to-source mappings work
- Locations survive transformations

### Version-specific fixtures
- Language version differences are handled
- Compiler version differences are tracked
- Deprecated constructs are identified

## Analysis tests

For each analysis:

### Positive examples
- Cases where the analysis should find something
- Correct findings are produced
- Evidence chains are correct

### Negative examples
- Cases where the analysis should not find anything
- No false positives
- Correct absence of findings

### Counterexamples
- Edge cases that test precision
- Boundary conditions
- Cases that might confuse the analysis

### Boundary cases
- Empty inputs
- Single elements
- Maximum sizes
- Unusual configurations

### Configuration variants
- Different analysis precision levels
- Different language configurations
- Different build configurations

### Uncertainty cases
- Cases where the analysis cannot determine the answer
- Results are marked as unknown or approximate
- Confidence levels are appropriate

### Performance stress cases
- Large inputs
- Deeply nested structures
- Many inter-related entities

## Differential testing

Where an authoritative compiler is available, compare extracted facts against compiler behavior or compiler-produced representations.

### Purpose

Catch mismatches between a frontend and the language implementation.

### How to implement

- Run the compiler on test files
- Extract compiler-produced data (e.g., via compiler APIs or dumps)
- Compare against Strata's extracted facts
- Investigate and resolve discrepancies

### Use cases

- Type information comparison
- Symbol resolution comparison
- Control-flow comparison
- Optimization comparison

## Metamorphic tests

A transformation that should preserve semantics should not unexpectedly change unrelated conclusions.

### Purpose

Expose brittle analyses without requiring a complete oracle.

### Examples

- Renaming a local variable should not change control-flow analysis
- Reformatting a file should not change symbol resolution
- Adding a comment should not change data-flow analysis
- Reordering independent functions should not change dependency graph

## Real-project corpus

Maintain a diverse, versioned corpus of real projects and configurations.

### Corpus composition

- Different programming languages
- Different project sizes (small, medium, large)
- Different domains (web, systems, data science, etc.)
- Different build systems
- Different configurations (debug, release, feature flags)

### What to measure

- Parse coverage (percentage of files parsed successfully)
- Semantic coverage (percentage of symbols resolved)
- False positive rates for curated findings
- Known missed cases
- Runtime and memory
- Cache effectiveness
- Incremental update cost
- Explanation quality

### Reporting

Report by:
- Language
- Analysis type
- Configuration
- Confidence category

A headline score is insufficient. Report detailed metrics.

## Concept definition tests

Each higher-level concept definition should have a dedicated test suite:

### Clear positive examples
- Cases that should match the concept
- Evidence is strong and unambiguous

### Clear negatives
- Cases that should not match the concept
- Evidence is absent or contradictory

### Ambiguous examples
- Cases where classification is uncertain
- Confidence levels are appropriate

### Examples from different languages
- Concept applies across languages
- Language-specific patterns are handled

### Known counterexamples
- Edge cases that test boundaries
- Cases that might confuse the inference

### Version migration tests
- How classification changes when definition evolves
- Old results are recomputed correctly

## Test organization

### Directory structure

```
tests/
├── unit/                 # Unit tests (co-located with source)
├── integration/          # Integration tests
├── fixtures/             # Test fixtures and data
│   ├── python/           # Python test fixtures
│   ├── rust/             # Rust test fixtures
│   └── schemas/          # Schema fixtures
├── corpus/               # Real-project corpus
│   ├── project1/
│   ├── project2/
│   └── ...
└── differential/         # Differential test setups
```

### Test naming

Use descriptive test names that explain what is being tested:

```rust
#[test]
fn test_data_flow_tracks_value_through_conditional_branch() {
    // ...
}
```

### Test documentation

For complex tests, add comments explaining:
- What scenario is being tested
- Why this test matters
- What the expected behavior is

## Continuous integration

All tests should run in CI on every commit:
- Unit tests (fast feedback)
- Integration tests (slower, but essential)
- A subset of corpus tests (due to time constraints)
- Differential tests where applicable

## Coverage

Aim for high coverage, but recognize that 100% coverage is not always practical:
- Prioritize coverage of critical paths
- Cover error handling
- Cover edge cases
- Use coverage reports to identify gaps

## Flaky tests

Flaky tests (tests that sometimes pass, sometimes fail) should be:
- Identified and fixed quickly
- Isolated from the main test suite if necessary
- Documented with the known issue

## Performance tests

For performance-critical components:
- Write benchmarks
- Track performance over time
- Set performance targets
- Investigate regressions

## Open questions

- **Corpus selection:** Which projects to include in the initial corpus? Candidate list surveyed in [`../research/real-world-corpus-projects.md`](../research/real-world-corpus-projects.md) — tiered by size (small CI fixtures → flagship per-language projects → cross-language monorepos)
- **Corpus size:** How large should the corpus be?
- **Differential test availability:** Which compilers provide usable export APIs?
- **Performance targets:** What are acceptable performance characteristics?

## Related documentation

- [`lifecycle.md`](lifecycle.md) — Development lifecycle
- [`implementation-planning.md`](implementation-planning.md) — Implementation planning

## Evidence basis

This document is based on software testing best practices and the technical blueprint's testing recommendations. A first unit/integration suite exists; differential, metamorphic, and corpus strategies remain proposed.

## Last updated

2026-12-09
