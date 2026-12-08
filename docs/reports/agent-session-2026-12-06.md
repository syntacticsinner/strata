# Agent Session Handoff — 2026-12-06 (Phase 2 Kickoff)

**Date:** 2026-12-06
**Session type:** Autonomous session via [`../development/agent-kickoff-prompt.md`](../development/agent-kickoff-prompt.md)
**PRs:** #14, #15, #16 (all merged)

## Task Summary

**What was the task?**
Continue autonomous development of the Strata repository per the agent kickoff prompt, working on Phase 2 roadmap items.

**What did you accomplish?**
Three increments landed on `main`:

1. **PR #14 — Rust call graph + concept evidence (`224a5f7`)**
   - `frontends::rust::RustFile::call_sites` — per-function call expressions (`name()`, `a::b::name()`, `recv.name()`); closures attributed to the enclosing function; macro invocations excluded
   - `frontends::callgraph` — `RustProject::call_graph` resolves callees via same-file functions, `use` imports, `crate::`/`self::`/`super::` paths, `Type::method`, `self.method`; unresolved sites recorded honestly
   - `strata calls <crate-root.rs> [--db] [--callers-of NAME]`; `call_edge` facts
   - `EntityProfile.calls`/`called_by` + `Predicate::Calls`/`CalledBy`; `data-transformer` bumped to v2 with a `Calls` supporting predicate (fixture verdicts unchanged)
   - Fixture `lib.rs` (both revisions): hoisted `format_name` call out of `format!` so the sample project exercises a resolved cross-file edge (body-only; semantic diff unaffected)
   - Completes the call half of roadmap 1.6

2. **PR #15 — Liveness analysis (`b303c0a`)**
   - `core::dataflow::liveness` — backward may-analysis, per-block `live_in`/`live_out`
   - `strata dataflow --analysis liveness`; `liveness` fact type; `--analysis` flag added (default unchanged)
   - First increment of roadmap 2.2

3. **PR #16 — Cargo.toml build model (`13b37f8`)**
   - `core::cargo::parse_cargo_toml` — package metadata, workspace members, targets (explicit + auto-discovery with `auto*` flags, snake_cased lib names, dedup), dependencies (normal/dev/build, `target.'cfg()'` tables, registry/path/git/workspace, optional, features), `[features]`
   - `strata cargo <manifest>`; `toml` 0.9.12 dep in strata-core; `tests/fixtures/cargo-sample/`
   - First increment of roadmap 2.4

**Status:**
- [x] Complete (this session's increments; roadmap items remain open)

## What You Inspected

**Files examined:**
- `frontends/src/rust.rs` — Rust frontend implementation
- `frontends/src/callgraph.rs` — Call graph resolution
- `core/src/dataflow.rs` — Data-flow analysis infrastructure
- `core/src/cargo.rs` — Cargo.toml parsing
- `tests/fixtures/vertical-slice/` — Sample project fixture

**Documentation read:**
- `docs/project-status.md` — Current implementation status
- `docs/repository-map.md` — Repository structure
- `docs/development/implementation-roadmap.md` — Phase 2 roadmap items
- `docs/development/agent-kickoff-prompt.md` — Session rules

## What You Changed

**Files created:**
- `tests/fixtures/cargo-sample/` — Cargo sample fixture for testing Cargo.toml parsing

**Files modified:**
- `frontends/src/rust.rs` — Added call site extraction
- `frontends/src/callgraph.rs` — Added Rust call graph resolution
- `core/src/dataflow.rs` — Added liveness analysis
- `core/src/cargo.rs` — Added Cargo.toml parsing
- `cli/src/main.rs` — Added CLI commands for calls, dataflow, cargo
- `tests/fixtures/vertical-slice/app/src/lib.rs` — Hoisted format_name call for cross-file edge testing
- `docs/project-status.md` — Updated implementation status
- `docs/repository-map.md` — Added new modules to repository map

**Dependencies added:**
- `toml` 0.9.12 — TOML parsing for Cargo.toml support

## What Remains

**Unfinished work:**
- [ ] Phase 2.1: Python call sites / deeper Rust or Python semantics (Tier 3+ types); `CalledBy` predicate is implemented but unused by the builtin concept
- [ ] Phase 2.2: more analyses (available expressions, use-def chains beyond reaching definitions, dead-store detection consumer of liveness)
- [ ] Phase 2.3: storage improvements (graph indexes, content-addressed caching, incremental invalidation)
- [ ] Phase 2.4: CMake or deeper Cargo semantics (patches, profiles, workspace inheritance, `required-features`)
- [ ] Phase 2.5/2.6: plugin system, CLI export/import
- [ ] Concept definitions are still in-code, not versioned data files

**Known issues:**
- Call graph: syntax-directed only; macros, glob imports, `use as` aliases, non-`self` receivers unresolved; enum-variant constructors appear as unresolved calls
- Rust CFG `uses_of` counts enum-variant constructor identifiers (e.g. `Some`, `Ok`) as variable uses — visible in liveness output; pre-existing behavior, worth a frontend fix later
- Cargo parser ignores `[patch]`/`[replace]`, profiles, workspace inheritance, `required-features`, and build-script semantics

## Where to Look

**For the next person working on this:**
- Start here: `docs/project-status.md` — current implementation status
- Key files: `frontends/src/callgraph.rs`, `core/src/dataflow.rs`, `core/src/cargo.rs`
- Key functions: `RustProject::call_graph`, `core::dataflow::liveness`, `core::cargo::parse_cargo_toml`
- Roadmap: `docs/development/implementation-roadmap.md` Phase 2 items

## Verification Performed

**Tests run:**
```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```

**Results:**
- All tests passed (94+ tests after all PRs)
- Clippy passed with no warnings
- Format check passed
- CI green on all three PRs; all squash-merged

## What You Learned

**Surprises or discoveries:**
- Call site extraction required careful handling of macro invocations to avoid false positives
- Liveness analysis integration with existing dataflow infrastructure was straightforward

**Things that didn't work:**
- Initial call graph resolution approach was too simple; required multiple iterations to handle `use` imports and path prefixes correctly

## Uncertainty

**What you couldn't verify:**
- Performance on large Rust projects — no large-scale benchmark available yet

**Assumptions made:**
- Syntax-directed call graph resolution is sufficient for the current use cases
- Liveness analysis granularity (block-level) is appropriate for current needs

## Risks

**Risks introduced:**
- Call graph resolution may miss calls through dynamic dispatch or macros — documented limitation
- Cargo parser ignores complex workspace features — documented limitation

## Documentation Updates

**Documentation created:**
- `docs/reports/agent-session-2026-12-06.md` — This handoff (converted from agent session report)

**Documentation updated:**
- `docs/project-status.md` — Added Rust call graph, liveness analysis, Cargo.toml parsing
- `docs/repository-map.md` — Added callgraph, cargo modules

**Documentation that needs updating:**
- `docs/development/implementation-roadmap.md` — Phase 2.1 and 2.2 statuses could be updated (minor)

## Commits

**Commit messages:**
```
224a5f7 - feat(frontends): add Rust call graph and concept evidence
b303c0a - feat(core): add liveness analysis
13b37f8 - feat(core): add Cargo.toml build model parsing
```

**Branch:**
Multiple feature branches, all merged via PRs #14, #15, #16

## Next Steps

1. Read `docs/project-status.md` and `docs/development/implementation-roadmap.md` to understand current state
2. Continue Phase 2 roadmap items — see "What Remains" section above
3. Follow the agent kickoff prompt: feature branch, conventional commits, accumulate increments, PR at coherent boundaries, merge after CI
