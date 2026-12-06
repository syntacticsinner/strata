# Cross-Language Workflow and Boundary Modeling

This document describes how Strata models workflows that span multiple languages and tools. The boundary/workflow model is **proposed**; adjacent implemented pieces (build models, generated-artifact mappings, and cross-language concept evidence) do not yet implement this document's full boundary vocabulary.

## Overview

A major differentiator is understanding whole-project workflows across languages and tools. This requires modeling the boundaries where systems interact.

## Common boundary vocabulary

Useful cross-language entities that often survive language changes better than syntax-level abstractions:

- **Artifact:** Compiled binary, package, container image, generated file
- **Interface:** API surface, protocol, contract
- **Schema:** Data definition (database schema, API schema, configuration schema)
- **Process:** Running service, worker, daemon
- **Command:** Executable operation, script, tool invocation
- **Environment variable:** Configuration passed through environment
- **Configuration key:** Setting name in configuration files
- **File format:** Structured data format (JSON, YAML, protobuf, etc.)
- **Message or event:** Communication between components
- **Generated source:** Code produced by generators or compilers
- **External dependency:** Library, framework, service
- **Deployment unit:** Unit of deployment (container, package, VM)

These concepts provide a common vocabulary for modeling cross-language interactions.

## Boundary transformation modeling

For each handoff between systems, describe:

- **Input representation:** What is being transformed (e.g., JSON schema)
- **Output representation:** What is produced (e.g., generated Go structs)
- **Conversion or serialization:** How the transformation happens
- **Validation performed:** What checks are applied
- **Configuration affecting transformation:** Options, flags, templates
- **Error or failure behavior:** How errors are handled
- **Known unknowns:** What cannot be determined statically

### Example: Schema-to-generated-code pipeline

Model the chain:
- Schema file (e.g., OpenAPI spec)
- Generator tool (e.g., swagger-codegen)
- Generator configuration (options, templates)
- Generated artifacts (language-specific code)
- Language-level consumers (code that uses generated artifacts)

The system should connect all of these so that:
- Changes to the schema can be traced to affected generated code
- Generated code can be mapped back to its source schema
- Configuration that affects generation is visible

## External dependency modeling

For library and framework calls, maintain external models that summarize:

- **API behavior:** What functions do, their semantics
- **Effects:** Side effects, state changes
- **Ownership and lifetime conventions:** Resource management
- **Errors and exceptions:** Error handling behavior
- **Framework lifecycle hooks:** Initialization, shutdown, callbacks
- **Configuration semantics:** How configuration affects behavior

### Versioning

External models should be versioned and scoped. A library's behavior under one version may differ from another.

### Sourcing

External models may come from:
- Official documentation
- Library author specifications
- Community-curated knowledge
- Automatic inference from source (when available)
- Manual authoring

## Uncertainty at boundaries

Static analysis often becomes least certain where it crosses process, language, network, or runtime boundaries. Mark these explicitly.

### Sources of uncertainty

- **Dynamic configuration:** Values determined at runtime
- **Environment-dependent behavior:** Behavior varies by OS, environment variables
- **Network interactions:** External service responses
- **User input:** Unpredictable input data
- **Reflection or dynamic dispatch:** Runtime decisions
- **Plugin systems:** Unknown code may be loaded

### Handling uncertainty

- Represent unknown values as "unknown" rather than guessing
- Allow user-supplied contracts to fill gaps
- Mark boundary crossings explicitly in the model
- Provide confidence levels for cross-boundary inferences

## User-supplied contracts

Where static analysis cannot determine behavior at boundaries, allow users to supply:

- **Interface contracts:** Preconditions, postconditions, invariants
- **Protocol specifications:** Expected message sequences
- **Configuration schemas:** Expected structure and values
- **Environment assumptions:** Required environment variables, OS versions

These contracts become part of the fact model and can be verified where possible.

## Workflow examples

### HTTP request handling

Model the complete workflow:
1. HTTP request received (language: web server, e.g., Go/Node/Python)
2. Routing to handler (language: routing logic)
3. Authentication check (language: auth service, may be different language)
4. Business logic (language: application code)
5. Database query (language: SQL, through database driver)
6. Response serialization (language: application code)
7. Response sent (language: web server)

Each step is modeled with its language, artifacts, and boundary transformations.

### Data pipeline

Model a data processing pipeline:
1. Data ingestion (language: Python, from Kafka)
2. Validation (language: Python, using schemas)
3. Transformation (language: Scala/Spark)
4. Storage (language: SQL, to database)
5. Indexing (language: Elasticsearch)
6. Serving (language: Go, API server)

Each handoff is a boundary with artifacts and transformations.

## Cross-language dependency analysis

Model dependencies that cross language boundaries:

- Language A depends on library B (different language)
- Language A calls service B (different process, possibly different language)
- Language A reads configuration file B (configuration language)
- Language A generates code in language B (code generation)

These dependencies should be visible in the dependency graph and traceable to their source.

## Build and deployment workflows

Model workflows that include build and deployment:

- Build process (multiple languages, multiple tools)
- Packaging (containers, binaries, packages)
- Deployment (infrastructure as code, deployment scripts)
- Runtime (orchestration, services)

These workflows help understand how source code becomes running systems.

## Open questions

- **Boundary discovery:** How to automatically discover boundaries?
- **Contract language:** How to express user-supplied contracts?
- **External model curation:** How to maintain external dependency models?
- **Uncertainty propagation:** How to propagate uncertainty across boundaries?
- **Workflow inference:** How to infer workflows from code and configuration?

## Related documentation

- [`overview.md`](overview.md) — High-level architecture
- [`representations.md`](representations.md) — Workflow model as one representation
- [`frontend-model.md`](frontend-model.md) — Build system frontends

## Evidence basis

This document is based on the accompanying technical blueprint. Adjacent implemented pieces include Makefile/Cargo/CMake build models, generated-artifact mappings, cross-language call graphs, and concept evidence; the full boundary/workflow model remains proposed.

## Last updated

2026-12-06
