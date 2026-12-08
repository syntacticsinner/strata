# Handoff — 2026-12-08 (autonomous Phase 2 session)

## What was done

Continued the autonomous kickoff-prompt loop (`docs/development/agent-kickoff-prompt.md`), Phase 2 roadmap. All work merged to `main` via PRs with green CI:

- **PR #100** — docs-only: pending doc updates + documentation audit from the prior session.
- **PR #101** — JavaScript frontend (roadmap 2.1). `frontends::js` (`JsFile`: symbols, comments, ESM `import`/`export` incl. `export ... from` re-exports, `require()` bindings, call sites, `semantic_model`), `js::cfg` CFG lowering (`JS_CFG_ASSUMPTIONS`), `js_project::JsProject` Tier 3-lite call graph over entry-directory `.js`/`.jsx`/`.mjs`/`.cjs` discovery (dot-dirs/`node_modules` skipped, ESM named/namespace/default + `require` resolution, `js-call-graph` producer), CLI `symbols`/`dataflow`/`calls` dispatch, JS call-graph evidence in `strata concepts`/`query`, fixture `tests/fixtures/js-sample/`. Unmodeled: `module.exports`/`exports.x`, dynamic `import()`, TypeScript syntax, `&&`/`||`/`??`/ternary short-circuit, `await`/`yield`.
- **PR #102** — constant-propagation analysis (roadmap 2.2). `core::dataflow::constant_propagation`: forward must-analysis over a per-variable {constant, overdefined} lattice reporting uses whose value is a single known constant on every path; unreachable blocks excluded. `Definition.value: Option<DefValue>` (`DefValue::Const(ConstValue::{Int,Bool,Str})` / `DefValue::Var` for bare-identifier copies) is populated by all five CFG lowerings for simple `x = <literal|ident>` assignments/declarations. `strata dataflow --analysis constant-propagation` on all five languages; `constant_propagation` fact type.
- **PR #103** — content-addressed CFG cache (roadmap 2.3). `core::cache::ContentCache` stores serialized `(FunctionGraph, Variant)` pairs under an FNV-1a key over language tag + file name + source bytes; `strata dataflow --cache <dir>` skips parse + CFG lowering on unchanged files while analyses rerun fresh (provenance never stale; `has_error` cached and re-warned). Serde derives added to `core::dataflow` graph types and `core::variant::Variant`.

~460 workspace tests pass; clippy/fmt clean on all PRs.

## What was inspected

- `core/src/dataflow.rs`, `core/src/fact_store.rs` — CFG IR, analysis engines, fact serialization arms.
- `frontends/src/{rust,python,go,c,js}/cfg.rs` — per-language def/assignment lowering sites for `Definition.value`.
- `cli/src/main.rs` — `dataflow` dispatch, `--analysis`/`--cache` flags, per-language graph resolution.
- Grammar node-types for all five tree-sitter grammars (literal/unary/declaration node kinds).

## What remains

Remaining roadmap candidates (roughly by tractability):

- **2.1** TypeScript syntax support (tree-sitter-typescript), type information, deeper per-language semantics.
- **2.2** Richer abstract interpretation: arithmetic folding, branch elimination via constant conditions, interval/range domains; interprocedural summaries; finer liveness/dead-store granularity.
- **2.3** Graph indexes for non-call-edge fact types; caching for `strata calls` project graphs; finer-grained invalidation (per-function source granularity).
- **2.4** Deeper Cargo semantics (unused-patch reporting, profile application), deeper CMake (`if()` conditionals, directory scopes, generator expressions), additional build systems (Meson/Bazel).
- **2.5** Plugin system (large).
- **2.6** Remaining CLI/tooling polish.
- **2.7** Semantic fabric: mostly done; deeper concept relationships/discovery remain.

## Where to look

- JS frontend: `frontends/src/js.rs`, `frontends/src/js/cfg.rs`, `frontends/src/js_project.rs`; fixture `tests/fixtures/js-sample/`.
- Const-prop: `core/src/dataflow.rs` (`ConstValue`/`DefValue`/`constant_propagation`), per-language `rhs_value` helpers in `frontends/src/*/cfg.rs`.
- Cache: `core/src/cache.rs`, `--cache` handling in `cli/src/main.rs` `dataflow` arm.
- Roadmap state: `docs/development/implementation-roadmap.md`; decisions in `docs/decisions/`.

## Uncertainty

- `Definition.value` coverage is intentionally narrow (simple identifier bindings + literal/identifier RHS). Destructuring, chained assignments (`a = b = e` propagates only to `b`), `x += e`, walrus targets, and Go multi-target specs get `None` (overdefined) — conservative, never wrong.
- C `number_literal` parsing handles decimal/hex/binary/octal + `u`/`l` suffixes; exotic forms (imaginary, hex floats) return `None`.
- The cache key includes the file name because Go filename-implied build variants (`foo_linux.go`) are semantically relevant; identical content under different names gets separate entries.
