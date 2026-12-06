# Phase 1 Complete: Vertical Slice

**Date:** 2026-12-06
**Status:** Milestone — roadmap items 1.1 through 1.11 all complete

## Context

Phase 1 of the [implementation roadmap](../development/implementation-roadmap.md) built a minimal vertical slice of Strata: scan a repository, model its build, extract symbols from two language frontends (Rust, Python), run reaching-definitions dataflow analysis, classify entities against a concept catalog, navigate from concept to code, and diff two revisions semantically.

## What was delivered

| Item | PR | Summary |
|------|-----|---------|
| 1.1–1.6 | earlier | Rust workspace, CI, repo scanner, Makefile build model, generated-artifact detection, fact store, code graph |
| 1.7 | #8 | Reaching-definitions dataflow (`core::dataflow`, `frontends::rust::cfg`); `strata dataflow` |
| 1.8 | #9 | Concept engine (`core::concepts`) — predicates, evidence, verdicts; built-in `data-transformer`; `strata concepts` |
| 1.9 | #10 | Concept-to-code query — locations on profiles, `strata query` with filters and evidence chain |
| 1.10 | #11 | Semantic diff (`core::diff`) — snapshots over files/build targets/symbols/classifications; `strata diff`; `Symbol.signature`; second fixture revision `vertical-slice-r2` |
| 1.11 | #12 | Test suite — co-located unit tests everywhere, `cli` split into lib+bin, `cli/tests/integration.rs` end-to-end pipeline tests |

## Evidence

- `cargo test --workspace`: 75 tests pass (core 39, cli 43 unit + 3 integration, frontends 21)
- CI (`.github/workflows/ci.yml`) runs build/test/clippy/fmt on every PR
- Fixture: `tests/fixtures/vertical-slice/` (Rust app + codegen + Makefile + Python script + CSV data) and `tests/fixtures/vertical-slice-r2/` (modified revision)

## Known gaps / deferred

- No coverage tooling wired into CI (`cargo llvm-cov` documented as intended reporter in `docs/development/testing.md`)
- Differential/metamorphic testing and a real-project corpus are Phase 2+ scope
- Frontends cover only Rust and Python; most predicates are language-agnostic but evidence extraction is Rust/Python-specific

## Next

Phase 2 begins with **2.1 — additional language frontends** (see [implementation roadmap](../development/implementation-roadmap.md)). Recommended starting point: pick the next language by demand, and reuse `frontends::model` + the concept-evidence patterns established in `cli/src/concepts.rs`.
