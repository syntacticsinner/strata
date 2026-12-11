# Frontend Model

This document describes the language frontend architecture. The tier model is implemented for Rust, Python, Go, C, JavaScript, TypeScript, C++, and Java; deeper tiers and compiler integrations remain **proposed**.

## Overview

Strata's frontends are responsible for extracting facts from source code and build systems. A key insight is that broad language coverage and deep language understanding are different goals. The architecture supports both through a tiered model.

**Current implementation:** `strata-frontends` implements tree-sitter frontends for Rust, Python, Go, C, JavaScript, TypeScript, C++, and Java (`frontends::java`).
Each exposes Tier 1 syntax/comment extraction, Tier 2 symbol/import/call-site extraction, and lowers into `core::semantic_model::SemanticFile`.
Rust, Python, Go, C, JavaScript, TypeScript, C++, and Java also have documented Tier 3-lite project/call-graph resolution (`RustProject`, `PythonProject`, `GoProject`, `CProject`, `CppProject`, `JsProject`/`TsProject`, `JavaProject`); all eight frontends have CFG lowering for the shared data-flow analyses (`cpp::cfg` shares the `c::cfg` builder).
Type information, build-variant-aware semantics, and Tier 4+ remain proposed.

## Tiered frontend model

Each language frontend declares its support tier:

### Tier 0 — File recognition

**Capability:** Identify language, encoding, and likely format.

**Outputs:**
- Language identification
- File encoding
- File type (source, config, data, etc.)
- Basic format detection

**Use cases:**
- Repository inventory
- Language statistics
- Routing to appropriate frontend

### Tier 1 — Syntax parsing

**Capability:** Build a concrete or abstract syntax tree, including recovery from incomplete files.

**Outputs:**
- Syntax tree (CST or AST)
- Token stream
- Comment extraction
- Basic error recovery

**Use cases:**
- Syntax highlighting
- Basic navigation
- Structural search
- Editor integration

**Implementation:**
- Tree-sitter is a strong candidate for this tier
- Should handle malformed input gracefully
- Support incremental parsing for editor workflows

### Tier 2 — Local semantics

**Capability:** Declarations, scopes, imports, basic symbol resolution, and language configuration.

**Outputs:**
- Symbol declarations
- Local scope information
- Import/include resolution
- Basic type information (where syntax-level)
- Language configuration detection

**Use cases:**
- Go-to-definition
- Find references
- Basic cross-file navigation
- Import dependency analysis

**Implementation:**
- May use language-specific parsers or compiler APIs
- Can approximate where full semantics are unavailable

### Tier 3 — Project semantics

**Capability:** Compiler options, dependencies, generated code, cross-file resolution, and build variants.

**Outputs:**
- Full symbol resolution
- Type information
- Compiler configuration
- Dependency graph
- Generated code mappings
- Build variant awareness

**Use cases:**
- Accurate type-based queries
- Cross-file refactoring
- Configuration-aware analysis
- Understanding generated code

**Implementation:**
- Often requires integration with build system
- May need compiler integration for accurate semantics
- Should represent unresolved conditions as unresolved

### Tier 4 — Deep analysis

**Capability:** Typed control flow, effects, data flow, interprocedural information, and selected language-specific semantics.

**Outputs:**
- Control-flow graphs
- Data-flow information
- Effect summaries
- Interprocedural information
- Language-specific analyses (e.g., Rust borrow checking, C++ template instantiation)

**Use cases:**
- Deep semantic analysis
- Path-sensitive reasoning
- Complex diagnostics
- Performance analysis

**Implementation:**
- Most computationally intensive tier
- May require compiler-internal data
- Should be demand-driven where possible

### Tier 5 — Ecosystem models

**Capability:** Frameworks, build plugins, major libraries, configuration conventions, and common protocols.

**Outputs:**
- Framework-specific models
- Library behavior summaries
- Convention recognition
- Protocol models
- Ecosystem patterns

**Use cases:**
- Framework-aware analysis
- Understanding idiomatic code
- Convention checking
- Ecosystem-wide queries

**Implementation:**
- Often requires external knowledge bases
- May be community-maintained
- Should be versioned per library/framework

## Result tier declarations

Every analysis result should declare which tier supports it. "Parsed successfully" should never be confused with "semantically understood."

For example:
- "Symbol found via syntax-based search" — Tier 1
- "Symbol resolved within module" — Tier 2
- "Symbol resolved across project with full type information" — Tier 3
- "Data-flow provenance traced across function boundaries" — Tier 4

## Multiple parsing strategies

For each language, consider a combination of:

1. **The language's official compiler or parser**
   - Most authoritative for semantics
   - May be version-specific
   - May require specific environment

2. **An editor-oriented incremental parser**
   - Fast for partial files
   - Good for syntax highlighting
   - May lack full semantics

3. **A lightweight fallback parser**
   - Handles partial or malformed input
   - Provides basic structure when full parsing fails
   - Should be clearly marked as approximate

4. **A generated-code or preprocessor-aware representation**
   - Captures macro/template expansions
   - Maps generated code back to source
   - Essential for languages with heavy metaprogramming

## Frontend adapter contract

Each frontend should produce facts through a stable adapter API:

- Source files and source ranges
- Declarations and symbols
- References and resolutions
- Types and type relations
- Control-flow structures
- Calls and possible targets
- Macro, template, or generated-code mappings
- Configuration and compiler options
- Diagnostics and unsupported constructs

The platform should not depend on any one frontend's internal AST representation. Frontends may change, but the adapter contract should evolve deliberately and be versioned.

## Compiler integrations

For some languages, reliable semantic understanding depends on asking the actual compiler or using its internal data.
Concrete per-language backends surveyed in [`../research/prior-art-open-source-projects.md`](../research/prior-art-open-source-projects.md): Go (`go/types`, `go/analysis`, gopls), C/C++ (libclang/libTooling, clangd), Python (`ast`/`symtable`, pyright, `ty`), Rust (rust-analyzer, rustdoc JSON, rustc internals), JS/TS (TypeScript compiler API — in flux during the 7.x rewrite), Java (javac plugins, JavaParser, JDT, Roslyn for C#).

### When to use compiler integration

- Type resolution is complex (C++ templates, Rust traits)
- Macros or templates require compiler-level expansion
- Generated code is difficult to reconstruct
- Language has no stable parser API
- Compiler provides semantic export APIs

### Integration approach

- Extract facts from compiler phases rather than reimplementing complex name resolution
- Isolate compiler-version-specific code
- Attach compiler version, flags, environment, target, and configuration to the result
- Persist a normalized snapshot that downstream analyses can consume

### Version handling

Compiler internals can be version-coupled. Design these integrations as replaceable adapters. A semantic snapshot can be stable even if the extractor changes from one compiler release to another.

## Generated code handling

Generated code is often where project-level understanding breaks down. Track:

- Generator identity and version
- Inputs to generation
- Output files
- Configuration affecting generation
- Mappings from generated ranges back to inputs
- Whether the generated output is available or must be inferred

If source code generates code that itself generates another artifact, retain the entire chain.

## Build system frontends

Build systems (CMake, shell, Make, package manifests, task runners, CI configurations) should each have their own frontend and semantic model.

### Build model outputs

- Targets and dependencies
- Source inclusion conditions
- Compiler and linker settings
- Generators and artifacts
- Tools invoked
- Environment dependencies
- Configuration branches
- Test and deployment tasks

### Static interpretation vs. execution

- **Static analysis:** Analyze script structure without execution
- **Optional execution:** Controlled evaluation in isolated environment
- Explicit recording of environment and outputs
- Reproducible capture of commands, exit status, and generated artifacts

The analyzer should never silently execute arbitrary project commands. If execution is supported, make it opt-in, constrained, and auditable.

## Frontend testing

Each language frontend should have a test suite including:

- Grammar and parser tests
- Name-resolution tests
- Type and configuration cases
- Macro, template, and generated-code cases
- Malformed-input recovery tests
- Source-mapping tests
- Version-specific fixtures

## Open questions

- **Frontend prioritization:** Which languages to support first? Informal signal from [`../research/programming-language-landscape.md`](../research/programming-language-landscape.md): by usage, JavaScript/TypeScript, Java, and C/C++ are the largest coverage gaps; C/C++ has a head start via the CMake parser
- **Compiler API availability:** Which compilers provide usable semantic export APIs?
- **Generated code coverage:** How to handle the many code generators in practice?
- **Tier granularity:** Are the five tiers sufficient, or should they be refined?
- **Fallback semantics:** What to do when a language lacks Tier 3+ support?

## Related documentation

- [`overview.md`](overview.md) — High-level architecture
- [`representations.md`](representations.md) — What representations frontends produce
- [`storage-and-query.md`](storage-and-query.md) — How frontend outputs are stored

## Evidence basis

This document is based on the accompanying technical blueprint. Partial implementation exists (Rust, Python, Go, C, JavaScript, TypeScript, C++, and Java frontends); most of this document remains proposed.

## Last updated

2026-12-11
