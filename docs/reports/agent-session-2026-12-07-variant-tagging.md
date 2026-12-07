# Session report: Go/C build-constraint variant tagging for data-flow facts

**Date:** 2026-12-07
**Scope:** Autonomous kickoff session (`docs/development/agent-kickoff-prompt.md`), Phase 2 roadmap items 2.1 (frontend gaps: `#[cfg]`/target-conditional awareness) and 2.7 (semantic fabric: build-configuration → `Variant` derivation)
**Branches:** `feature/go-build-constraints` (PR #58), `feature/c-preproc-variants` (PR #59), `feature/go-filename-constraints` (PR #60) — three small PRs, all CI-green and merged

## What was done

### Go `//go:build` / `// +build` constraints (PR #58)

- New `frontends::go::build` module: recursive-descent parser for
  `//go:build` expressions (`||`, `&&`, `!`, parens, tags) and a parser
  for legacy `// +build` lines (space-separated OR options of
  comma-separated AND `!`-negated terms; multiple lines ANDed).
- Placement approximating `go/build`: constraint comments must precede
  the `package` clause with a blank line before it; `//go:build` takes
  precedence over `// +build`; block comments and lookalike prefixes
  ignored.
- `Variant` lowering: positive GOOS tags → `platform`; GOARCH/`unix`/
  `go1.N`/custom tags → `features` (bare names); `&&` conjoins;
  `||`/`!`/unparseable → opaque `go:build:any/not/unparsed` atoms;
  conflicting GOOS conjunctions → `go:build:unsatisfiable`.
- `GoFile::build_constraints()`/`build_variant()`;
  `go::cfg::function_graphs_with_variants()` pairs every CFG with the
  file-level variant; `strata dataflow <file.go>` uses it.

### C preprocessor conditionals (PR #59)

- New `frontends::c::preproc` module: ancestor-walk over
  `preproc_if`/`preproc_ifdef` nodes (tree-sitter-c uses
  `preproc_ifdef` for both `#ifdef` and `#ifndef` — the directive token
  child distinguishes them) whose `alternative:` field chains to
  `preproc_elif`/`preproc_else`; alternative edges contribute negated
  conditions (`#elif`/`#else` branches require prior conditions false).
- Encoding (all in `features`): `defined(X)`/`#ifdef X`/bare `#if`
  identifiers → bare macro atom; `#ifndef` → `c:if:not(X)`;
  `&&` flattens; `||`/`!`/unsupported expressions → opaque
  `c:if:any/not/unparsed` atoms; literal `0` → `c:if:false`; `#else`
  under `#ifndef` simplifies back to the bare atom.
- `CFile::variant_for(node)`; `c::cfg::function_graphs_with_variants()`
  pairs each `function_definition` CFG with its enclosing-conditional
  variant; `strata dataflow <file.c|file.h>` uses it.

### Go filename-implied constraints (PR #60)

- `go::build::filename_variant`: `_GOOS`, `_GOARCH`, and
  `_GOOS_GOARCH` suffixes before `.go` map to `platform`/`features`
  like comment tags; `_test.go` adds a `go:test` feature atom;
  unrecognized suffixes ignored. Conjoined with comment constraints
  (conflicts → `go:build:unsatisfiable`).

## Verification

- `cargo build --workspace --all-targets`, `cargo test --workspace`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo fmt --all -- --check` — clean on every PR; GitHub CI passed
  on all three.
- New tests: 9 in `go::build` (expr parsing, lowering, placement,
  filename suffixes), 1 in `go::cfg`, 9 in `c::preproc` (ifdef/ifndef/
  else/elif chains, nesting, literals, opaque atoms), 1 in `c::cfg`.
- Manual smoke: `strata dataflow` on tagged Go (`//go:build linux &&
  amd64`, `foo_linux_amd64.go`) and conditional C (`#ifdef
  LINUX_ONLY`) files persists the expected `variant` column values.

## What remains / next candidates

- 2.7: build-constraint/conditional derivation for other producers —
  call graphs (`call_edge` facts) and concept classification still tag
  only via `--variant`/`analysis.default_variant`; Python has no
  conditional-compilation analog.
- 2.1 frontend gaps: type information, variable identity beyond names,
  Tier 4+.
- 2.2 analysis gaps: finer liveness/dead-store granularity,
  expression-level available expressions, abstract interpretation,
  documented per-language CFG subset gaps.
- 2.3 storage: graph indexes, content-addressed caching, incremental
  invalidation.
- 2.4 build systems: deeper Cargo semantics (`package.workspace`
  rename keys, non-string inherited fields, patch application), deeper
  CMake evaluation (conditionals → variants is a natural next step,
  mirroring `c::preproc`).
- 2.6 CLI remainder: per-directory nested `strata.toml` configs.

## Notes for the next agent

- `Variant::features` is a flat atom set shared by Rust cfg atoms,
  Cargo features, Go tags, and C macro names — bare names intentionally
  collide across languages (a `FOO` atom means "FOO enabled" in any
  producer). Opaque atoms are namespaced: `go:build:`, `c:if:`.
- `go::build::constraints()` returns comment-derived expressions only;
  `variant()` additionally conjoins `filename_variant`. `constraints()`
  is for inspection/tests, not the full constraint set.
- tree-sitter-c quirks worth remembering: `#ifndef` parses as
  `preproc_ifdef` (check the `#ifndef` directive token child), `#elif`
  is `preproc_elif` with its own `condition:`/`alternative:` fields,
  and `#endif` is an anonymous token child, not a named node.
- C `#if` bare identifiers are approximated as `defined(X)` — the
  preprocessor substitutes macro values, so `#if X` with `X` defined as
  `0` is mis-modeled (documented in `c::preproc` module docs).
- `strata dataflow` merges the invocation/config `--variant` with each
  graph's derived variant via `Variant::merge`; when the merge is
  unsatisfiable the fact is skipped (`stored_variant` is `None`).
