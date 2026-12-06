# Session report: C frontend (Tier 1–2) + available-variables analysis

**Date:** 2026-12-06
**Scope:** Autonomous kickoff session (`docs/development/agent-kickoff-prompt.md`), Phase 2 roadmap items 2.1 and 2.2
**PRs:** #49 (C frontend), #50 (available-variables analysis) — both CI-green and squash-merged

## What was done

### PR #49 — `feat(frontends): add C frontend Tier 1-2`

- New `frontends/src/c.rs` (`strata_frontends::c::CFile`, tree-sitter-c 0.24.2):
  `parse`, `symbols`, `comments`, `imports` (`#include` → canonical `Import`),
  `call_sites` per `function_definition`, `has_error`, `to_sexp`, `semantic_model()`
- Symbol coverage: functions and prototypes — including pointer-returning
  declarators (`int *f(void)`) via ancestor analysis that distinguishes them
  from function-pointer declarators (`int (*fp)(int)` → `Variable`);
  named struct/union/enum definitions (body required, so `struct S` references
  don't duplicate); typedefs with kind inference; `#define` macros; enum
  constants; file-scope variables. Declarations inside `#if`/`#ifdef` chains
  count as file-scope when the chain reaches top level.
- Grammar quirks handled: `size_t` lexes as `primitive_type` (accepted as a
  typedef-declarator leaf); `#include_next` is ungrammatical (parses as a
  preprocessor call, not an import); `parenthesized_declarator` has no
  `declarator` field.
- CLI: `strata symbols` accepts `.c`/`.h`; `strata concepts`/`query`/`diff`
  consume C `SemanticFile`s; `main`-function entry-point detection for C.
- Fixture `tests/fixtures/c-sample/` (main.c, transform.c, transform.h with
  include guards); 9 unit tests + `c_frontend_fixture_end_to_end` integration test.
- Docs: project-status, repository-map, roadmap 2.1, frontend-model, overview,
  representations, testing, CONTRIBUTING, README.

### PR #50 — `feat(core): add available-variables data-flow analysis`

- `core::dataflow::available_variables` / `BlockAvailable`: forward
  must-analysis over the shared `FunctionGraph` — per-block
  `available_in`/`available_out` sets of variables defined on every path.
  This is the variable-granularity form of the roadmap's "available
  expressions" (expression-level AE remains future work).
- Iterates from the top (universe of all mentioned variables) since `∩`
  can only shrink; `in[entry]` is empty; unreachable blocks get the universe.
- `Fact::AvailableVariables` → `available_variables` fact type with
  serialize/deserialize and a round-trip test.
- CLI: `strata dataflow --analysis available-variables` works on `.rs`,
  `.py`, `.go` (all CFG-lowering languages); `--db`/`--variant` supported.
- Docs: project-status, repository-map, roadmap 2.2, analysis-engines.

Also committed a pending docs-refresh (`docs: refresh project docs for Phase 2
state`, 34 files) that was sitting uncommitted on `main` — it documented the
already-merged Go/variant/config work.

## Verification

- `cargo build --workspace --all-targets`, `cargo test --workspace`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo fmt --all -- --check` — all clean locally and in CI on both PRs.
- Manual: `strata symbols`/`concepts` on `c-sample`; `strata dataflow
  --analysis available-variables` on vertical-slice Rust and Python fixtures.

## What remains / next candidates

- C frontend next increments (mirroring Go's path): project/header resolution
  + call graph (`strata calls <file.c>`), `c::cfg` CFG lowering for the five
  data-flow analyses, C concept evidence.
- 2.1 alternatives: type information, remaining frontend gaps.
- 2.2: finer liveness/dead-store granularity, expression-level available
  expressions, abstract interpretation, CFG subset gaps.
- 2.3 storage, 2.5 plugins, 2.6 config remainder (`include_generated`,
  `[analysis] enabled`, config-diff) are untouched.

## Notes for the next agent

- `strata dataflow` supports `.rs`/`.py`/`.go` only; C has no CFG lowering yet.
- `.h` files scan as `Language::C` (tree-sitter-c parses them; C++ headers
  `.hpp`/`.hh`/`.hxx` scan as `Language::Cpp`, still unsupported).
- `preproc_include` `path` field can be an `identifier` or inlined
  `call_expression` for macro includes — `imports()` records the text either way.
