# Session report: available-definitions analysis, CMake module path, call-edge indexes

**Date:** 2026-12-07
**Scope:** Autonomous kickoff session (`docs/development/agent-kickoff-prompt.md`), continuing Phase 2 roadmap increments (2.2, 2.3, 2.4, 2.6)
**Branches:** `feature/declared-type-signatures` (PR #67 — pre-existing local batch pushed and merged), `feature/available-definitions` (PR #68), `feature/cmake-module-path` (PR #69), `feature/call-edge-indexes` (PR #70), `feature/cargo-patch-application` (PR #72) — all CI-green and merged

## What was done

### Declared-type signatures across all four frontends (PR #67)

A pre-existing local branch with six commits was verified, pushed, and
merged: Rust const/static/type-alias, Go var/const/type-spec, C
file-scope variables and typedefs, and Python type aliases now record
declared types in `Symbol.signature` for semantic-diff comparisons.

### `available-definitions` data-flow analysis (PR #68, roadmap 2.2)

- `core::dataflow::available_definitions`: forward must-analysis over
  definition sites — per-block sets of definitions reaching entry/exit
  on *every* path, the must-counterpart of `reaching_definitions`.
  Reuses the existing `BlockTransfer` summary; iterates from the
  universe boundary like `available_variables`.
- New `Fact::AvailableDefinitions` (`available_definitions` fact type)
  with variant/provenance support; `strata dataflow --analysis
  available-definitions` works for all four CFG-lowering frontends.
  `[analysis] enabled` picks it up automatically via `dataflow::ANALYSES`.
- Tests: straight-line kill semantics, diamond join (different defs per
  branch → nothing available), dominating def survival, loop back-edge;
  fact-store round-trip; pipeline integration assertion.

### CMake `CMAKE_MODULE_PATH` include resolution (PR #69, roadmap 2.4)

- `include()` now resolves like CMake: including file's directory
  first, then each `CMAKE_MODULE_PATH` entry (semicolon-separated;
  relative entries resolve against the including directory; first match
  wins).
- `list(APPEND var ...)` modeled for building semicolon-separated
  variables — the common way `CMAKE_MODULE_PATH` is constructed.
- Documented subset notes updated in `core::cmake` header docs.

### Call-edge endpoint indexes and stored-edge queries (PR #70, roadmap 2.3)

- `facts` table gained normalized `caller`/`callee` columns with
  `idx_caller`/`idx_callee` indexes. Schema auto-migrates on open and
  backfills existing `call_edge` rows from their JSON payloads;
  `insert_with_variant` and `import_facts` populate the columns.
- `FactStore::callers_of`/`callees_of`: indexed endpoint queries across
  all variants (unresolved edges have NULL callee).
- New `strata callers <facts.db> <entity>` / `strata callees
  <facts.db> <entity>` commands print stored edges with source
  positions.

### Cargo `[patch]` application to the dep graph (PR #72, roadmap 2.4)

- `Dependency::patch`: `[patch.crates-io]` entries matching a registry
  dep's package name annotate it with the overriding source
  (`strata cargo` prints `(patch -> <source>)`). Renamed deps match by
  `package` name; path/git/workspace-source deps are never patched.
- Documented approximations: version-req compatibility not evaluated,
  unused patches not reported, alternate dep registries unmodeled.

## Verification

- `cargo build --workspace --all-targets`, `cargo test --workspace`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo fmt --all -- --check` — clean on every PR; GitHub CI passed on
  all five.
- Manual smoke tests: `strata dataflow --analysis
  available-definitions` on the vertical-slice fixture;
  `strata calls --db` followed by `strata callers`/`callees`.

## What remains / next candidates

- Roadmap 2.2: finer liveness/dead-store granularity, expression-level
  available expressions, abstract interpretation, context sensitivity,
  per-language CFG subset gaps.
- Roadmap 2.3: broader graph indexes for other fact types,
  content-addressed caching, incremental invalidation.
- Roadmap 2.4: CMake `if()`/generator-expression/directory-scope
  evaluation; Cargo patch application to the dep graph, non-string
  `[workspace.package]` fields.
- Roadmap 2.6: per-directory nested `strata.toml` configs.
- Roadmap 2.1: type information / Tier 4+ for all languages; additional
  frontends.
- Roadmap 2.7: Python build-configuration derivation is the only
  remaining producer gap (no conditional-compilation analog).
