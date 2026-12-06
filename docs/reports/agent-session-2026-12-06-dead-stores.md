# Agent Session Report — 2026-12-06 (dead-store detection)

Third autonomous session via [`../development/agent-kickoff-prompt.md`](../development/agent-kickoff-prompt.md), continuing from the [Python call-graph report](agent-session-2026-12-06-python-callgraph.md). One increment landed: dead-store detection, the first item of roadmap 2.2 (more analysis engines).

## What was done

### Dead-store detection (`core::dataflow::dead_stores`)

- New `DeadStore` result type and `dead_stores(&FunctionGraph)` analysis. A definition is reported when its variable is not live immediately after the defining statement — i.e., the value is never read on any path before being overwritten or going out of scope.
- Implemented as a backward per-statement walk seeded from block-level `live_out` sets produced by the existing `liveness` fixpoint, so intra-block liveness is now available to consumers even though `liveness` itself reports block granularity only.
- Conservative by construction: built on may-liveness, so a store is reported only when dead on *every* path (no false "dead" verdicts for values that may be used). `x = x + 1`-style statements correctly flag only the new definition when its value is never read.
- Rust-only like the other data-flow analyses; inherits the documented `CFG_ASSUMPTIONS` subset and name-only variable identity.

### Persistence and CLI

- `Fact::DeadStore` (`dead_store` fact type) with JSON serialization/deserialization and a round-trip test.
- `strata dataflow <file.rs> --analysis dead-stores [--db <path>]` — prints dead stores per function and persists facts; usage string and `--analysis` choices updated.

### Tests

- 6 new `dead_stores` unit tests: unused definition, redefinition kill, cross-block liveness, use+def same statement, loop-carried values, may-liveness conservatism on branch joins.
- 1 new `dead_store` fact-store round-trip test.
- `cargo test --workspace`, `cargo clippy --all-targets -D warnings`, `cargo fmt --check`: clean. Manual run on the vertical-slice fixture produces `0 dead stores` (fixture has none).

### Docs

- `project-status.md` (summary, implemented list, known-gap 5), `implementation-roadmap.md` (2.2 status), `architecture/analysis-engines.md` (data-flow status), `repository-map.md` (dataflow symbols, CLI flags).

## What remains / suggested next increments

- **2.2:** use-def chains and available expressions over the same CFG; abstract interpretation; context sensitivity; Python CFG/data-flow lowering
- **2.1:** Tier 4+ (type information, build variants); additional language frontends; versioned concept definition files
- **2.3:** graph indexes, content-addressed caching, incremental invalidation
- **2.4:** CMake or deeper Cargo semantics (patches, profiles, workspace inheritance, `required-features`)
- **2.5/2.6:** plugin system, CLI export/import, configuration management
- Dead-store consumers: e.g., a `dead-store` supporting/counterevidence predicate for concept classification

## Known limitations introduced

- Dead stores are reported per definition site, not per statement; a statement defining several dead variables yields several entries.
- Name-only variable identity means a store is dead only if no same-named variable is used later — shadowed/aliased cases can mask dead stores (safe direction: fewer reports, never wrong ones).
- `dead_stores` re-runs `liveness` internally; no shared fixpoint caching across analyses yet.
