# Agent Session Report — 2026-12-06 (use-def chains)

Fifth autonomous session via [`../development/agent-kickoff-prompt.md`](../development/agent-kickoff-prompt.md), continuing from the [Python CFG report](agent-session-2026-12-06-python-cfg.md). One increment landed: use-def chains, a fourth data-flow analysis (roadmap 2.2).

## What was done

### `core::dataflow::use_def_chains`

- New `UseDefChain` result type and `use_def_chains(&FunctionGraph)` analysis — the def→uses direction complementary to `reaching_definitions` (use→defs). Implemented by indexing all function definitions by `DefId` and inverting the reaching-definitions results.
- Chains are sorted by definition position; uses within a chain are sorted by position. Definitions reaching no use are omitted (dead-store analysis covers them).
- Works on both Rust and Python CFGs since it operates on the language-agnostic `FunctionGraph`.

### Persistence and CLI

- `Fact::UseDefChain` (`use_def_chain` fact type) reusing `DefSite` for use positions, with JSON serialization/deserialization and a round-trip test.
- `strata dataflow <file.rs|file.py> --analysis use-def-chains [--db <path>]` — prints each chain as `def 'x' at L:C -> N use(s)` with per-use positions; usage string updated.

### Tests

- 3 new `use_def_chains` unit tests: straight-line kill semantics, cross-branch fan-out, use ordering.
- 1 new `use_def_chain` fact-store round-trip test.
- `cargo test --workspace`, `cargo clippy --all-targets -D warnings`, `cargo fmt --check`: clean. Verified on fixture Rust (`main`) and Python (`report.py`) files — e.g., Python `total`/`count` defs each reach their two augmented-assignment uses.

### Docs

- `project-status.md`, `implementation-roadmap.md` (2.2 status), `analysis-engines.md`, `repository-map.md`.

## What remains / suggested next increments

- **2.2:** available expressions, abstract interpretation, context sensitivity, interprocedural analysis
- **2.1:** Tier 4+ (type information, build variants); additional language frontends; versioned concept definition files
- **2.3:** graph indexes, content-addressed caching, incremental invalidation
- **2.4:** CMake or deeper Cargo semantics (patches, profiles, workspace inheritance, `required-features`)
- **2.5/2.6:** plugin system, CLI export/import, configuration management
- Data-flow → concept evidence (e.g., dead-store or use-def predicates)

## Known limitations

- `use_def_chains` re-runs `reaching_definitions` internally; no shared analysis caching yet.
- Same may-analysis caveats as reaching definitions: a listed use is one the definition *may* reach, not must.
