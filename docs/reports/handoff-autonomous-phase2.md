# Handoff — 2025-XX (autonomous Phase 2 session)

## What was done

Continued the autonomous kickoff-prompt loop (`docs/development/agent-kickoff-prompt.md`), Phase 2 roadmap. All work merged to `main` via PRs with green CI:

- **PR #88** — Go func literals and Python lambdas lowered into their own `FunctionGraph`s (named `<func_literal@LINE:COL>` / `<lambda@LINE:COL>`), each with its own scope. Gotcha recorded in code: tree-sitter's anonymous `lambda` keyword token shares kind `"lambda"` — must check `node.is_named()`.
- **PR #89** — C `case lo ... hi` GNU ranges: tree-sitter-c emits an `ERROR` node; the `...`/`..` tail now counts label-ish uses instead of being dropped.
- **PR #90** — Rust closures (`closure_expression`) get their own graphs (increment from prior session).
- **PR #91** — Docs-only decision record: `docs/decisions/python-variant-agnostic.md` (Python facts stay agnostically variant-tagged; no conditional-compilation analog). Also updated `docs/decisions/per-project-config-file.md`.
- **PR #92** — Nested `strata.toml` configs (roadmap 2.6 tail). Decision record `docs/decisions/nested-strata-config.md`. `ScanOptions` gained `nested_configs`/`applied_config`; `[scan]` settings (`extra_excludes`, `generated_dirs`, `include_generated`) apply per-subtree with nearest config winning; `[analysis]`/`root` in nested configs warn-and-ignore; malformed nested configs warn-and-skip; `Repository` gained `warnings`; `strata scan` prints them. Flat `scan_repository`/`scan_repository_filtered` ignore nested configs. 7 new tests in `core/src/scan.rs`.
- **PR #93** — `idx_variant ON facts(variant)` index backing variant-filtered queries (roadmap 2.3); index-existence test extended.

371 workspace tests pass; clippy/fmt clean on all PRs.

## What was inspected

- `core/src/fact_store.rs` — schema/index layout; variant queries filter on `variant` column.
- `core/src/config.rs`, `core/src/scan.rs`, `cli/src/main.rs` — nested config implementation.
- `docs/development/implementation-roadmap.md`, `docs/decisions/` — for remaining item selection.

## What remains

Remaining roadmap candidates (roughly by tractability):

- **Rust `?` operator CFG edges** — needs an exit/sink block in `FunctionGraph`; decision record suggested this approach before implementing.
- **C ternary / `&&` / `||` short-circuit branching** — flagged as bigger (expression-level CFG work, not statement-level).
- **Go type-switch alias conflation**, Go type-expression handling — marginal gaps.
- **2.4** deeper Cargo/CMake semantics (unused-patch reporting, CMake directory scopes).
- **2.3** further graph indexes / caching.
- **2.1** type information (large).
- **2.5** plugin system (large).
- **2.7** semantic fabric (large).

## Where to look

- CFG gaps: `frontends/src/{rust,go,python,c}/cfg.rs` — each documents its unmodeled constructs.
- Scan/config: `core/src/scan.rs` (`scan_repository_inner` config stack), `core/src/config.rs`.
- Store: `core/src/fact_store.rs` (`init_schema`, variant query paths).
- Roadmap state: `docs/development/implementation-roadmap.md`; decisions in `docs/decisions/` (read `README.md` index first).

## Uncertainty

- C ternary/logical-operator short-circuit CFG was assessed as a bigger increment than a single-session item; no design written yet.
- Rust `?`-edge design was sketched in a decision record discussion but not formally decided — verify before implementing.
