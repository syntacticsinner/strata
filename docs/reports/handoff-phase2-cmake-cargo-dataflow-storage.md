# Handoff: Phase 2 increments — CMake/Cargo semantics, const-prop expressions, storage

**Date:** 2026-12-08
**Branch:** `feature/constprop-arithmetic` (stacked on `feature/cmake-conditionals-scopes`)

## What was done

Four roadmap Phase 2 increments, each verified with `cargo build --workspace
--all-targets`, `cargo test --workspace`, `cargo clippy --workspace
--all-targets -- -D warnings`, and `cargo fmt --all -- --check` (all green;
~480 tests):

1. **CMake semantics (roadmap 2.4)** — `core::cmake` rewritten around a
   `Processor`: `if`/`elseif`/`else`/`endif` conditions evaluated with
   three-valued logic (true/false/unknown; unknown keeps the old
   all-branches over-approximation), `option()`, per-`add_subdirectory`
   variable scopes with `PARENT_SCOPE` write-back, `return()`. Condition
   evaluator + `CondParser` near the bottom of `core/src/cmake.rs`;
   CMake `AND`/`OR` equal-precedence left-to-right semantics confirmed
   against upstream docs. Decision record:
   `docs/decisions/cmake-condition-evaluation.md`.
2. **Cargo semantics (roadmap 2.4)** — `core::cargo`: semver
   version-requirement compatibility checking for `[patch]` overrides and
   unused-patch reporting on the parsed model.
3. **Expression constant propagation (roadmap 2.2)** — `DefValue::Expr`
   added in `core::dataflow` (new `Expr`/`BinOp`/`UnOp` types with
   `Expr::eval`); all five `frontends/src/*/cfg.rs` record arithmetic/
   logical RHS trees (`binary_def_value`, `unary_def_value`,
   `binary_parts`, `binop`, `def_to_expr` helpers per file);
   `const_transfer` evaluates them, so `z = x + 1` folds in every
   language. Bitwise ops, shifts, `in`/`is`/`instanceof` stay unrecorded.
4. **Storage (roadmap 2.3)** — `strata calls --cache <dir>`: serde derives
   on `CallEdge`/`CallGraph`, `ContentCache::tree_key` (project-tree
   fingerprint with per-language roots/exts) + generic
   `get_entry`/`put_entry`, `calls::call_graph_cache_key`/
   `cached_call_graph`. `fact_store`: normalized `function` column
   (auto-migrated + backfilled like `caller`/`callee`), `idx_function`,
   `FactStore::facts_for_function` for the seven analysis fact types.

Docs updated: `implementation-roadmap.md` (2.2/2.3/2.4 statuses),
`project-status.md`, `repository-map.md`, new decision record.

## What remains / next increments

- Roadmap 2.2: abstract interpretation beyond constants, context
  sensitivity, branch elimination from folded conditions, remaining CFG
  subset gaps.
- Roadmap 2.3: indexes for symbol-name/concept-classification fact
  families, finer-grained (per-variant/per-file) invalidation.
- Roadmap 2.4: alternate registries, Cargo profile application, CMake
  generator expressions / `CACHE` semantics / `UNSET`.
- C-project cache fingerprint covers ancestors to `.git` (cap 8); exotic
  `#[path]` Rust modules outside the crate root are not covered.

## Where to look

- `core/src/cmake.rs` (`Processor`, `eval_condition`, `CondParser`)
- `core/src/cargo.rs` (version-req/patch checks)
- `core/src/dataflow.rs` (`Expr`, `DefValue::Expr`, `const_transfer`)
- `frontends/src/{rust,python,go,c,js}/cfg.rs` (`rhs_value`,
  `binary_def_value`, `unary_def_value`)
- `core/src/cache.rs` (`tree_key`, `get_entry`/`put_entry`)
- `core/src/fact_store.rs` (`function` column, `facts_for_function`)
- `cli/src/calls.rs` (`call_graph_cache_key`, `cached_call_graph`),
  `cli/src/main.rs` (`calls --cache`)
