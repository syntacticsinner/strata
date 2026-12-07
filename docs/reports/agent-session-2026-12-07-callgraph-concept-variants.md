# Session report: call-edge and concept-classification variant tagging; Cargo dep renames

**Date:** 2026-12-07
**Scope:** Autonomous kickoff session (`docs/development/agent-kickoff-prompt.md`), completing roadmap 2.7 build-configuration → `Variant` derivation for the remaining producers (`call_edge`, `concept_classification`) and a 2.4 Cargo increment
**Branches:** `feature/callgraph-variants` (PR #62), `feature/callgraph-variants-rc` (PR #63), `feature/concept-variants` (PR #64), `feature/cargo-dep-rename` (PR #65) — four small PRs, all CI-green and merged

## What was done

### `CallEdge::variant` for all conditional-compilation languages (PRs #62, #63)

- `frontends::callgraph::CallEdge` gained a `variant: Variant` field —
  the configuration under which the edge holds.
- **Go (PR #62):** `GoProject::call_graph` merges each edge's caller-
  and callee-file `GoFile::build_variant()` (comment + filename
  constraints); unresolved callees depend on the caller alone;
  conflicting endpoint constraints → `go:build:unsatisfiable`.
  `cli::calls::store_call_edges` conjoins each edge variant with the
  invocation `--variant` and skips edges conflicting with it.
- **Rust + C (PR #63):** Rust edges merge endpoint functions'
  `#[cfg]` variants — `rust::cfg::cfg_variant` became public
  `function_variant`, and new `RustFile::function_node(range)`
  locates the `function_item` node from a symbol/`FunctionCalls`
  range so `cfg_predicates_for` sees the full ancestor chain
  (enclosing items, `cfg_attr`, inner `#![cfg]`). C edges merge
  endpoint functions' `c::preproc` variants via new
  `CFile::function_node(range)` + `CFile::variant_for`. Conflicts →
  `cfg:unsatisfiable` / `c:if:unsatisfiable` atoms.
- Python edges remain agnostic (no conditional-compilation analog).

### `concept_classification` fact variants (PR #64)

- `cli::concepts::entity_variants(ctx)` derives a `Variant` per entity
  id (`file:{rel}` / `function:{rel}::{name}[#{row}]`, replicating the
  `build_profiles` dedup scheme): Go file+function entities carry the
  file build variant; Rust function entities carry `#[cfg]` variants
  and file entities the file-level `#![cfg]` variant (new
  `rust::cfg::file_variant`); C function entities carry `c::preproc`
  variants; Python entities agnostic. Only non-agnostic variants are
  recorded.
- `classify_repository` now returns `(classifications, variants)`;
  `store_classifications` conjoins each entity variant with `--variant`
  and skips conflicts — same policy as `store_call_edges`.

### Cargo dependency `package` rename key (PR #65, roadmap 2.4)

- `core::cargo::Dependency` gained `package: Option<String>` — the
  `package = "..."` rename target (`name` stays the dep key / local
  import name). Applies to all dep tables.
- Workspace inheritance: rename comes from the `[workspace.dependencies]`
  entry — Cargo ignores a member-side `package` key on `workspace =
  true` deps (rust-lang/cargo#14673), so `dep.package` is overwritten
  with `ws_dep.package` on successful inheritance.
- `strata cargo` prints renames as a `(package X)` suffix.

## Verification

- `cargo build --workspace --all-targets`, `cargo test --workspace`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo fmt --all -- --check` — clean on every PR; GitHub CI passed
  on all four.
- New tests: `go_project::tests::edges_carry_merged_file_variants`,
  `callgraph::tests::edges_carry_merged_cfg_variants`,
  `c_project::tests::edges_carry_merged_preproc_variants`,
  `concepts::tests::entity_variants_cover_go_rust_and_c`,
  `cargo::tests::models_package_rename_key`,
  `cargo::tests::workspace_rename_comes_from_workspace_entry`.
- Manual smoke: `strata calls`/`strata concepts --db` on
  cfg/`#ifdef`/`//go:build`-gated sources persist `call_edge` and
  `concept_classification` facts with the expected `variant` column
  values (`{"platform":"linux"}`, `{"features":["unix"]}`,
  `{"features":["LINUX"]}`, `{"features":["go:build:unsatisfiable"]}`).

## What remains / next candidates

- 2.7 is now effectively complete for producers with a
  conditional-compilation mechanism; Python has none (call edges and
  concept entities stay agnostic or `--variant`-tagged only).
- 2.1 frontend gaps: type information, variable identity beyond names,
  Tier 4+.
- 2.2 analysis gaps: finer liveness/dead-store granularity,
  expression-level available expressions, abstract interpretation,
  documented per-language CFG subset gaps.
- 2.3 storage: graph indexes, content-addressed caching, incremental
  invalidation.
- 2.4 build systems: non-string inherited `[workspace.package]` fields,
  patch application to the dep graph; CMake conditionals → variants
  (no per-function fact target yet — would need a producer decision),
  generator expressions, directory-scope isolation,
  `CMAKE_MODULE_PATH` lookup.
- 2.6 CLI remainder: per-directory nested `strata.toml` configs
  (deferred pending monorepo corpus needs per the config decision).

## Notes for the next agent

- `CallEdge::variant` semantics: edge holds only where *both* endpoint
  functions/files are compiled; unresolved callees depend on the
  caller alone; conflicts produce per-producer unsatisfiable atoms
  (`go:build:`, `cfg:`, `c:if:` namespaces in `features`).
- `entity_variants` entity ids must stay in sync with `build_profiles`'s
  `function:{rel}::{name}[#{row}]` scheme — the shared
  `for_each_function_entity` helper encodes it.
- `RustFile::function_node`/`CFile::function_node` look up syntax nodes
  by exact byte range from `Symbol::range`/`FunctionCalls::range`;
  reuse them rather than re-walking the tree.
- Cargo `package` rename: `Dependency.name` is always the table key;
  `Dependency.package` is `Some` only when renamed. Member-side
  `package` on `workspace = true` deps is ignored by Cargo — do not
  "fix" the overwrite in `resolve_workspace_inheritance`.
