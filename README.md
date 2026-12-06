# Strata

A software-understanding platform designed to build, query, compare, and explain models of projects at every level—from source syntax to higher-level concepts and workflows.

**Status:** Phase 1 vertical slice complete; Phase 2 expansion is underway.

## What this project aims to be

Strata is envisioned as a compiler platform plus a knowledge graph plus a family of analysis engines—not as one enormous parser or one giant intermediate representation. The goal is to build a programmable, incremental, cross-language semantic infrastructure for software.

Key characteristics:

- **Evidence-first:** Every conclusion should be inspectable—where it came from, what assumptions it relies on, what could contradict it, and which parts remain unknown.
- **Multiple representations:** Source model, language semantic model, control-flow model, data-flow model, resource/effect model, build model, workflow model, concept model, and historical model—connected by explicit mappings.
- **No universal IR:** Preserve each language's native semantics while adding shared layers for cross-language concepts.
- **Typed, versioned facts:** A canonical store of evidence with provenance, uncertainty, and configuration scope.
- **Incremental and compositional:** Analysis results declare dependencies and can be invalidated, recomposed, and cached.

## Quick start for contributors

**If you are an AI agent:**
1. Read [`AGENTS.md`](AGENTS.md) for concise agent instructions
2. Read [`docs/project-status.md`](docs/project-status.md) for current implementation state
3. Read [`docs/architecture/`](docs/architecture/) for the intended architecture
4. Read [`docs/development/`](docs/development/) for implementation guidance

**If you are a human contributor:**
1. Read this README
2. Read [`docs/project-status.md`](docs/project-status.md) to understand what exists today
3. Read [`docs/architecture/overview.md`](docs/architecture/overview.md) for the technical vision
4. See [`docs/development/`](docs/development/) for how to plan and implement changes

## Documentation index

- [`AGENTS.md`](AGENTS.md) — Instructions for AI agents working in this repository
- [`docs/`](docs/) — Detailed documentation
  - [`project-status.md`](docs/project-status.md) — Current state, maturity, and known gaps
  - [`repository-map.md`](docs/repository-map.md) — Directory and subsystem atlas (when populated)
  - [`architecture/`](docs/architecture/) — Architecture and technical direction
  - [`development/`](docs/development/) — Development lifecycle and processes
  - [`decisions/`](docs/decisions/) — Architectural decision records
  - [`audits/`](docs/audits/) — Audit program and findings
  - [`research/`](docs/research/) — Durable research notes
  - [`glossary.md`](docs/glossary.md) — Project terminology
  - [`risks-and-unknowns.md`](docs/risks-and-unknowns.md) — Material risks and open questions

## Current state

The repository contains a Cargo workspace with `strata-core`, `strata-frontends`, and `strata-cli`, plus CI, fixtures, and the documentation foundation. Implemented today: repository scanning, Makefile/Cargo/CMake build-model parsing, generated-artifact detection, a SQLite fact store with provenance and JSON export/import, graph and data-flow analyses, Rust/Python/Go/C frontends, call graphs, concept classification and query, semantic diff, language/toolchain version detection, configuration variants, and `strata.toml` project configuration.

All broader technical direction remains in the proposed state, based on the accompanying technical blueprint.

Try the CLI with:

```bash
cargo run -p strata-cli -- version
cargo run -p strata-cli -- scan .
cargo run -p strata-cli -- symbols path/to/file.rs
```

## Technical direction (proposed)

The technical blueprint recommends:

- **Core platform:** Rust
- **Language integration:** Native compiler adapters where semantics require them; C++ adapters when that is the least-friction route; Tree-sitter or similar for broad syntax coverage
- **Canonical model:** Typed facts with immutable provenance and explicit configuration scope
- **Representations:** Multiple connected representations (source, semantic, control-flow, data-flow, effects/resources, build, workflow, concepts, history)
- **Persistence:** Relational storage for canonical records, graph indexes for traversal, content-addressed artifacts for snapshots
- **Analysis language:** Internal declarative rule system, potentially Datalog-inspired
- **Incrementality:** Content-addressed caching plus explicit dependency tracking
- **Execution model:** Deterministic by default; optional build or runtime observation in isolated modes

See [`docs/architecture/`](docs/architecture/) for detailed architectural guidance.

## Next steps

The Phase 1 vertical slice is complete. Current work follows the Phase 2 roadmap in [`docs/development/implementation-roadmap.md`](docs/development/implementation-roadmap.md): deepen language frontends and analyses, improve storage and build-system coverage, and build out tooling.

## License

Licensed under the Apache License, Version 2.0 ([LICENSE](LICENSE) or http://www.apache.org/licenses/LICENSE-2.0)
