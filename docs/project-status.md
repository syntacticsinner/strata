# Project Status

Current state of the Strata repository as of 2026-12-06.

## Summary

**Status:** Greenfield project with git and GitHub workflow foundation

This repository has no product code, tests, or build configuration yet. However, git and GitHub workflow infrastructure has been established. All technical direction is in the proposed state, based on the accompanying technical blueprint.

## What exists today

- Repository directory structure created
- Documentation foundation established (this file and related docs)
- Technical blueprint outlining the intended architecture and approach
- Git repository structure (.gitignore, GitHub templates)
- Branching strategy and git workflow documented
- GitHub CLI (gh) integration guidance documented
- Apache-2.0 LICENSE and CONTRIBUTING.md for human contributors
- Plan for gradual agent-skills adoption ([`development/agent-skills.md`](development/agent-skills.md)); no skills created yet
- Research on CI/CD and release automation completed

## What is implemented

**None.** No product code has been written.

## What is proposed

The technical blueprint proposes a comprehensive software-understanding platform with the following major components:

### Core platform (proposed)
- Rust-based orchestration, file and project models, durable identifiers
- Graph/query services, diagnostics, incremental analysis
- Shared infrastructure for language frontends and analysis engines

### Language frontends (proposed)
- Tiered frontend model (file recognition → syntax → local semantics → project semantics → deep analysis → ecosystem models)
- Native compiler integrations where semantic fidelity matters
- Tree-sitter or similar for broad syntax coverage
- C++ adapters where direct integration with C++ compiler infrastructure is practical

### Representations (proposed)
- Source model (files, tokens, syntax, comments, source ranges)
- Language semantic model (symbols, types, visibility, overloads, macros, generics)
- Control-flow model (blocks, branches, loops, returns, exceptions)
- Data-flow model (definitions, uses, transformations, provenance)
- Resource and effect model (state changes, resource lifetimes, I/O, effects)
- Build model (targets, options, generators, dependencies, configurations)
- Workflow model (cross-file, cross-language, cross-tool sequences)
- Concept model (roles, responsibilities, protocols, architecture)
- Historical model (changes to structure, facts, concepts over time)

### Storage and query (proposed)
- Immutable, content-addressed artifacts for parser outputs
- Relational store for normalized entities, configurations, diagnostics
- Graph indexes for reachability and dependency traversal
- Columnar or analytics storage for aggregate metrics
- Search index for identifiers and symbol lookup
- Object store for large raw artifacts

### Analysis engines (proposed)
- Control-flow and data-flow analysis
- Abstract interpretation
- Context and path sensitivity
- Symbolic execution and constraint solving
- Model checking and protocol analysis
- Theorem proving for selected domains
- Statistical ranking
- Analysis orchestration with typed passes

### Higher-level concepts (proposed)
- Executable concept definitions with evidence requirements
- Explainable inference with supporting and counterevidence
- Multiple roles and contexts for entities
- Evolvable concept definitions with test suites

### Cross-language workflow modeling (proposed)
- Common boundary vocabulary (artifacts, interfaces, schemas, processes, etc.)
- Boundary transformation modeling
- External dependency models
- Uncertainty representation at boundaries

### Diagnostics and explanations (proposed)
- Structured diagnostic objects (not formatted strings)
- Evidence graphs with derivation chains
- Quantitative summaries
- Multiple presentation modes (CLI, editor, graph explorer, APIs)

### Tool interfaces (proposed)
- CLI for indexing, analysis, baseline comparisons
- Language server and editor integration
- Graph and query explorer
- APIs and plugin SDK

### Reliability and security (proposed)
- Untrusted input handling
- Sandboxed plugins and optional execution
- Deterministic outputs
- Graceful failure handling

### Testing infrastructure (proposed)
- Frontend test suites per language
- Analysis tests with positive/negative/ambiguous cases
- Differential testing against compilers
- Metamorphic tests
- Real-project corpus evaluation
- Concept definition test suites

## What is experimental

**None.** No experimental code exists yet.

## What is unknown

The following areas require investigation during implementation:

- Exact storage technology choices (relational vs. graph vs. hybrid)
- Specific compiler integrations to prioritize
- Performance characteristics of proposed architecture at scale
- Practicality of proposed incremental invalidation strategies
- Effectiveness of proposed concept inference algorithms
- Integration challenges with specific build systems
- Resource requirements for large repository analysis

## Known gaps

1. **No implementation foundation:** Even the basic project structure (Cargo.toml, Python requirements, etc.) has not been created
2. **No test infrastructure:** No test framework, fixtures, or corpus exists
3. **No build system:** No mechanism to build, test, or package the project
4. **No CI/CD:** No continuous integration or deployment configuration (research completed, implementation pending)
5. **No development tooling:** No formatters, linters, or pre-commit hooks configured
6. **No release automation:** Research completed, implementation deferred until first release
7. **No audit history:** No audits have been performed (nothing to audit yet)

## Next priorities

The technical blueprint recommends starting with a vertical slice through one complex project:

1. Establish basic project structure (language-specific build files, directory layout)
2. Implement repository and build discovery for a sample project
3. Implement two language frontends at different semantic depths
4. Implement source and generated-artifact mappings
5. Implement a typed fact store with provenance
6. Implement a call/dependency graph and one data-flow analysis
7. Implement a workflow-level concept definition
8. Implement a query from high-level concept to supporting code
9. Implement version-to-version semantic comparison
10. Create a test suite with positive, negative, and ambiguous cases

See [`development/implementation-roadmap.md`](development/implementation-roadmap.md) for a detailed breakdown.

## Risks

- **Architectural complexity:** The proposed architecture is ambitious and may require simplification during implementation
- **Scope creep:** The breadth of proposed features (many languages, many analysis engines) could delay reaching a usable vertical slice
- **Technology lock-in:** Early choices (e.g., specific storage backend) may be difficult to change later
- **Performance unknowns:** The performance characteristics of the proposed multi-representation approach are untested
- **Maintainability:** The complexity of maintaining multiple language frontends and analysis engines at production quality

## Evidence basis

This status document is based on:
- Direct inspection of the repository (empty directory structure)
- Review of the accompanying technical blueprint
- No execution of project commands (none exist)

## Last updated

2026-12-06
