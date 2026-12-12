# Representations

This document describes the multiple representations that Strata will use. Unless a section notes partial implementation, the design is **proposed**, not implemented.

## Overview

Strata uses multiple connected representations rather than a single universal intermediate representation. Each representation captures a different aspect of software and is linked to others through typed relationships.

## The representations

### Source model

**Purpose:** Capture the raw source code structure for navigation, precise edits, and syntax pattern analysis.

**Contains:**
- Files and their encodings
- Tokens and tokenization
- Syntax trees (concrete or abstract)
- Comments and documentation
- Source ranges (line/column offsets, byte offsets)
- Whitespace and formatting information

**Best suited to:**
- Navigation and search
- Precise source edits
- Syntax pattern matching
- Refactoring that requires exact locations

**Relationships to other models:**
- Maps to language semantic model through symbol declarations and references
- Maps to control-flow model through syntax constructs
- Provides source ranges for all other models

**Implementation notes:**
- Should support incremental parsing for editor workflows
- Should handle malformed or incomplete input gracefully
- Tree-sitter is a candidate for the syntax layer but not the sole authority

### Language semantic model

**Purpose:** Capture language-specific semantics: symbols, types, visibility, overloads, macros, generics.

**Contains:**
- Declarations (functions, classes, variables, types, etc.)
- Symbol resolution and name binding
- Types and type relations
- Visibility and access control
- Overload resolution
- Macros, templates, generics
- Imports and module dependencies
- Language-specific constructs (e.g., Rust traits, C++ concepts)

**Best suited to:**
- Language-aware diagnostics
- Type-based queries
- Symbol navigation and rename refactoring
- Understanding language-specific constructs

**Relationships to other models:**
- Built from source model through parsing and name resolution
- Feeds control-flow and data-flow models
- Used by concept model for evidence
- May be extracted from compiler data where available

**Implementation notes:**
- Should preserve language-specific semantics rather than forcing a common lowest denominator
- Compiler integrations should emit normalized facts into this model
- Different languages may have different semantic depth

**Current implementation (partial):** `strata_core::semantic_model` defines the canonical schema — `SemanticFile` aggregates symbols, normalized `Import`s, call sites, comments, derived documentation, structured `diagnostics`, namespaced `extensions` payloads, and a `schema_version`.
All eight frontends (Rust, Python, Go, C, C++, JavaScript, TypeScript, Java) lower into it via `semantic_model()`; see [`decisions/canonical-semantic-model.md`](../decisions/canonical-semantic-model.md).
Types, visibility, overloads, macros, and generics remain unmodeled.

### Control-flow model

**Purpose:** Capture execution paths: blocks, branches, loops, returns, exceptions.

**Contains:**
- Basic blocks
- Control-flow edges (branches, jumps, falls through)
- Loop structures
- Return statements and exit points
- Exception handling and control transfer
- Call and return edges
- Interprocedural control flow (optionally)

**Best suited to:**
- Path-sensitive reasoning
- Reachability analysis
- Understanding execution paths
- Dead code detection

**Relationships to other models:**
- Built from language semantic model
- Feeds data-flow analysis
- Used by concept model for workflow understanding
- Annotated with source locations from source model

**Current implementation (partial):** `core::dataflow::FunctionGraph` is a language-agnostic per-function CFG; `frontends::rust::cfg`, `frontends::python::cfg`, `frontends::go::cfg`, `frontends::c::cfg` (shared with `frontends::cpp::cfg`), `frontends::js::cfg` (shared with `frontends::ts::cfg`), and `frontends::java::cfg` lower documented function-body subsets into it. Interprocedural flow, exceptions as first-class edges, and richer control-flow queries remain proposed.

**Implementation notes:**
- May use SSA (Static Single Assignment) internally for analysis
- Should preserve source-level construct identity
- Can be constructed at different granularities (intraprocedural, interprocedural)

### Data-flow model

**Purpose:** Capture how values flow through the program: definitions, uses, transformations, provenance.

**Contains:**
- Definitions and uses
- Use-def and def-use chains
- Value transformations
- Taint-like provenance tracking
- Alias information (where feasible)
- Interprocedural summaries

**Best suited to:**
- Value tracing
- Invariant discovery
- Security analysis (taint tracking)
- Understanding data dependencies

**Relationships to other models:**
- Built from control-flow model and language semantic model
- Used by concept model for data-centric concepts
- Supports analysis engines like abstract interpretation

**Current implementation (partial):** `core::dataflow` implements sixteen analyses over the shared CFG — reaching definitions, may-liveness, dead-store detection, use-def chains, available variables, available definitions, available expressions, constant propagation, unused variables, unreachable blocks, branch pruning, interval analysis, taint analysis (documented subset), null analysis (definitely-null, documented subset), interprocedural constant summaries, and effect summaries (vocabulary-based I/O/allocation/lock classification, documented subset) — for documented Rust, Python, Go, C/C++, JavaScript/TypeScript, and Java subsets. Alias tracking and richer value/taint/null tracking remain proposed.

**Implementation notes:**
- Precision varies by analysis (flow-insensitive vs. flow-sensitive)
- Should track uncertainty where precision is limited
- Can be compositional (module-level summaries)

### Resource and effect model

**Purpose:** Capture state changes, resource lifetimes, I/O, and side effects.

**Contains:**
- Resource allocation and deallocation
- Resource lifetime states
- I/O operations and their effects
- Function side effects
- State machine transitions
- Lock acquisition and release
- External system interactions

**Best suited to:**
- Lifecycle analysis
- Resource leak detection
- Understanding side effects
- Protocol verification

**Relationships to other models:**
- Built from language semantic model and data-flow model
- Used by concept model for protocol concepts
- Informs workflow model for system interactions

**Implementation notes:**
- May require language-specific knowledge (e.g., Rust ownership, C++ RAII)
- Should distinguish explicit from implicit effects
- May model approximations where exact tracking is infeasible

### Build model

**Purpose:** Capture build configuration: targets, options, generators, dependencies, configurations.

**Contains:**
- Build targets and their dependencies
- Compiler and linker settings
- Generators and code generation
- Source inclusion conditions
- Tool invocations
- Environment dependencies
- Configuration branches (OS, feature flags, debug/release)
- Test and deployment tasks

**Best suited to:**
- Understanding what is actually compiled
- Configuration-aware analysis
- Build-system debugging
- Dependency analysis

**Relationships to other models:**
- Affects which source files and configurations are analyzed
- Connects to workflow model for build steps
- Informs language semantic model (compiler options affect semantics)

**Current implementation (partial):** `core::build` parses a Makefile subset (targets, prerequisites, recipes, variables, generated artifacts); `core::build::cargo` and `core::build::cmake` parse documented Cargo.toml and CMakeLists.txt subsets, and `core::build::meson` parses a documented `meson.build` subset (project metadata, build targets, `custom_target`/`configure_file` outputs, `subdir()` recursion, and `meson_options.txt` options), and `core::build::package_json` parses a documented `package.json` subset (metadata, entry points, `bin`, `scripts`, dependency sections, `workspaces` resolution, `engines`), and `core::build::compile_commands` parses a compile_commands.json database (per-translation-unit argv, resolved file/output paths, `-D`/`-I`/`-isystem`/`-iquote`/`-std` flag extraction).
Other build systems and configure-time evaluation remain proposed.

**Implementation notes:**
- Build systems (CMake, Make, shell scripts) are treated as languages with their own frontends
- May not be able to evaluate all build scripts statically
- Represent unresolved conditions as unresolved rather than guessing

### Workflow model

**Purpose:** Capture cross-file, cross-language, cross-tool sequences: how the system actually behaves at runtime.

**Contains:**
- End-to-end workflows (e.g., HTTP request handling)
- Cross-language handoffs
- Configuration file loading
- Database interactions
- Message passing
- Scheduled tasks
- External service calls

**Best suited to:**
- Understanding project behavior beyond individual files
- Architectural analysis
- Impact analysis
- End-to-end testing guidance

**Relationships to other models:**
- Connects build model artifacts to runtime behavior
- Uses concept model to identify meaningful workflow segments
- Relies on language semantic models for individual components

**Implementation notes:**
- May require static inference plus optional runtime observation
- Should distinguish inferred from observed workflows
- Can be partial or incomplete

### Concept model

**Purpose:** Capture higher-level roles, responsibilities, protocols, and architecture: human-facing concepts.

**Contains:**
- Component roles (e.g., "adapter," "service," "repository")
- Architectural patterns (e.g., "layered architecture," "event-driven")
- Business concepts (e.g., "user session," "order processing")
- Protocols and contracts
- Responsibilities and invariants

**Best suited to:**
- Human understanding and explanation
- Architectural analysis
- Change planning
- Documentation generation

**Relationships to other models:**
- Built from evidence in all other models
- Provides human-meaningful labels over technical structures
- Can be manually curated or automatically inferred

**Current implementation (partial):** `core::concepts` provides executable definitions, explainable classifications, one built-in `data-transformer` concept, concept relations v1 (downgrade-only), TOML concept files and per-concept test suites, human `concept_override` facts applied by `strata concepts --db`/`strata query --db`, and concept-to-code query; `strata concepts`/`strata query` persist and navigate `concept_classification` facts. Concept discovery, builtin override/disable, and richer relationship semantics remain proposed.

**Implementation notes:**
- Concept definitions should be executable and testable
- Inference should be explainable with supporting and counterevidence
- Allow multiple roles per entity in different contexts
- Concept definitions evolve over time

### Historical model

**Purpose:** Capture changes to structure, facts, and concepts over time.

**Contains:**
- Semantic diffs between revisions
- Symbol and entity tracking across changes
- Architectural drift
- Fact history and provenance
- Concept evolution

**Best suited to:**
- Change impact analysis
- Understanding project evolution
- Regression detection
- Historical queries

**Relationships to other models:**
- Applies semantic diff to all other models
- Tracks identity across revisions where possible
- Informs concept model about stability

**Current implementation (partial):** `core::diff` compares `SemanticSnapshot`s (symbols, build targets, generated artifacts, concept classifications), and `strata diff` builds those snapshots from the canonical semantic model. Broader historical tracking and identity matching remain proposed.

**Implementation notes:**
- Identity matching across revisions is inherently approximate
- Should represent confidence in identity matches
- Can be used for longitudinal audits

## Mappings between representations

Every translation between levels should be recorded:

- **Source to semantic:** Symbol declarations and references
- **Semantic to control-flow:** How syntax constructs map to CFG nodes
- **Semantic to generated:** Macro/template expansion chains
- **Build to workflow:** Build targets that produce runtime artifacts
- **All to concept:** Evidence that supports or contradicts concept classifications

Mappings should include:
- Input representation
- Output representation
- Transformation or serialization
- Configuration affecting the transformation
- Error or failure behavior
- Known unknowns

## Representations as a semantic fabric

Think of these representations as a fabric where each thread is a representation and the weave is the mappings between them. Queries can traverse this fabric at different levels:

- Low-level: "Find all uses of this symbol"
- Mid-level: "Find all functions that modify this state"
- High-level: "Find all components that participate in request handling"

The fabric allows climbing up from code to concepts and drilling down from concepts to supporting evidence.

## Open questions

- **Granularity:** How fine-grained should mappings be? (token-level, statement-level, function-level?)
- **Versioning:** How to version each representation independently while maintaining consistency?
- **Incrementality:** How to invalidate mappings efficiently when source changes?
- **Storage:** How to store interconnected representations efficiently?

## Related documentation

- [`overview.md`](overview.md) — High-level architecture
- [`frontend-model.md`](frontend-model.md) — How frontends produce semantic models
- [`storage-and-query.md`](storage-and-query.md) — How representations are stored and queried

## Evidence basis

This document is based on the accompanying technical blueprint plus the current implementation: canonical language semantic model, CFG/data-flow subset, Makefile/Cargo/CMake/Meson/package.json build models, concept classifications/query, and semantic diff. Most other representations remain proposed.

## Last updated

2026-12-12
