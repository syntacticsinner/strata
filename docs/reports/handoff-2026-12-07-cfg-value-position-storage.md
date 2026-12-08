# Handoff — 2026-12-07 — Phase 2 increments: CFG value-position control flow (Rust/C), async blocks, `?` jump operands, lambda walrus scope, variant-scoped invalidation

## Task Summary

**What was the task?**
Autonomous session per `docs/development/agent-kickoff-prompt.md`: continue Phase 2 roadmap work in small verified increments, committing locally, opening PRs at coherent boundaries, and merging once CI passes. User asked for extra-long autonomous work across multiple tasks.

**What did you accomplish?**
One PR (**#98**, branch `feature/phase2-cfg-storage-increments`), six increments:

- `feat(frontends)` **Rust CFG value-position control flow**: `rust::cfg::value_expr` unwraps parentheses and recognizes `if`/`match`/`for`/`while`/`loop`/`block` in value position — `let` initializers, assignment RHS (LHS place uses split from the compound read-use), `return`/`break`/`continue` operands, `for` iterables, `match` scrutinees, `if`/`while` conditions now lower to real branches via the existing `gen_*` paths. `let_else_tail` shares the let-else split; `block` bindings ignore block scoping; nested-inside-other-expression and `?`-wrapped values stay flat.
- `feat(frontends)` **C CFG value-position control flow**: `c::cfg::gen_value` lowers top-level comma operands to ordered statements and `&&`/`||`/`?:` (plus `!` over them) to real short-circuit blocks via `gen_cond`, both outcomes converging on a join. Applied at assignment RHS, `init_declarator` values, `return` operands, expression statements, and the `switch` discriminant (`disc_src` re-targets case-entry/no-match edges). Helpers: `unparen`/`short_circuit_value`/`structured_value`/`first_named_child`.
- `feat(core)` **Variant-scoped fact invalidation**: `FactStore::delete_for_source_and_variant` deletes producer+source facts matching one canonical variant (untagged legacy rows count as agnostic, mirroring `query_by_type_for_variant`). `strata versions` uses it — version facts are stored under the single invocation variant per run, so rerunning under one variant no longer destroys facts under others. Multi-variant producers (dataflow/calls/concepts) keep all-variant `delete_for_source` because one run regenerates the full variant set and must also clear tags it no longer produces. Shared `source_scope_params` helper extracted.
- `feat(frontends)` **Rust async blocks**: `async_block` lowers to separate `<async@LINE:COL>` graphs like closures (`build_async_block`); `?` inside splits only the async graph's own dead-end exit; async closures and nested items stay unanalyzed.
- `feat(frontends)` **Rust `?` in jump operands**: `gen_return`/`gen_jump` route non-control-flow operands through `emit_with_try` — for `break`/`continue` only the success continuation edges to the loop target (the `?` failure exits the function; previously it incorrectly flowed to the loop target).
- `feat(frontends)` **Python lambda walrus scope**: verified against CPython that `:=` inside a lambda binds in the lambda's own scope (does not leak to enclosing function). `build_lambda` now emits `walrus_defs_of(body)`; `collect_walrus` still skips lambda interiors for enclosing-scope collection.

**Status:** PR #98 open; CI pending at handoff time. Phase 2 remains "Started" overall.

### What You Inspected

- Startup docs: `AGENTS.md`, `CONTRIBUTING.md`, `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md`, `docs/risks-and-unknowns.md`, prior handoffs
- `frontends/src/rust/cfg.rs`, `frontends/src/c/cfg.rs`, `frontends/src/python/cfg.rs` (full lowering + test modules)
- `core/src/fact_store.rs` (`delete_for_source`, variant column semantics, `query_fact_rows` NULL-variant handling), `core/src/variant.rs`, `cli/src/main.rs` (versions/dataflow/calls producers), `cli/src/calls.rs`, `cli/src/concepts.rs`
- tree-sitter-rust 0.24.2 `node-types.json` (`async_block` children = `block`; no `async_closure_expression` type exists)
- CPython semantics check for lambda walrus scoping (`python3 -c ...`)

### What You Changed

- `frontends/src/rust/cfg.rs` — `value_expr` + value-position lowering across let/assign/return/jump/for/match/conditions; `build_async_block`; `emit_with_try` in `gen_return`/`gen_jump`; ~200 lines of new tests; module docs + `CFG_ASSUMPTIONS`
- `frontends/src/c/cfg.rs` — `gen_value`, `unparen`/`short_circuit_value`/`structured_value`/`first_named_child`, rewired gen_expression/gen_assignment/gen_declarator/gen_node(return)/gen_switch; 4 new/updated tests; docs + `C_CFG_ASSUMPTIONS`
- `frontends/src/python/cfg.rs` — `build_lambda` walrus defs; 1 updated test; module docs
- `core/src/fact_store.rs` — `delete_for_source_and_variant`, `source_scope_params` extraction, 2 new tests
- `cli/src/main.rs` — `strata versions` uses variant-scoped delete
- Docs: `project-status.md`, `repository-map.md`, `implementation-roadmap.md`

### What Remains

**Unfinished work (roadmap, earliest first):**
- 2.1: type information / Tier 4+ for all languages (large)
- 2.2 CFG gaps still open: Rust `?` inside macro token trees; control-flow expressions nested inside other expressions (call args, binary operands, literals, match guards); async closures (no `async_closure_expression` node type in tree-sitter-rust 0.24.2 — check how `async |x| ..` actually parses first); Python nested `def` bodies, `try` handler approximation (handlers reachable from every try-body block — likely correct for Python since any statement can raise), comprehension targets (correct as-is); Go type expressions as uses, `select`/type-switch approximations, type-switch alias conflation (needs identity beyond names); C `longjmp`/`setjmp`/VLA/statement expressions/GNU `case lo ... hi` ranges, operators nested inside other expressions; finer liveness/dead-store granularity, expression-level available expressions, abstract interpretation, context sensitivity
- 2.3: content-addressed caching, finer-grained invalidation (variant-scoped delete now exists for single-variant producers)
- 2.4: Cargo patch version-req compatibility + unused-patch reporting, alternate dep registries, profiles applied to dep graph; CMake depth (directory scopes, `target_compile_options`, configure-time conditionals/generator expressions)
- 2.5: plugin system (not started — large)
- 2.6: per-directory nested `strata.toml` configs (done per repo-map line ~144? verify — nested configs were implemented; check remaining tail)
- 2.7: Python build-configuration derivation — only variant-producer gap; likely needs a decision that Python facts stay agnostic

**Known issues:** none introduced.

**Follow-up tasks:**
- [ ] Merge PR #98 once CI passes, then continue with next Phase 2 item
- [ ] Rust control-flow exprs nested inside other expressions (`f(if c {a} else {b})`, `x + match ..`) — needs mid-expression CFG generation; `value_expr`/`gen_expr` are the template
- [ ] C statement expressions `({ .. })` — GNU extension; defs inside are block-scoped (name-only identity caveat applies)
- [ ] Cargo patch version-req compat — `apply_patches` at `core/src/cargo.rs` ~line 210

### Where to Look

- Rust value-position: `rust::cfg::value_expr` + call sites in `gen_let`/`gen_assign`/`gen_return`/`gen_jump`/`gen_for`/`gen_match`/`gen_if`/`gen_while`
- Rust async/`?`: `rust::cfg::build_async_block`, `try_split`/`emit_with_try`/`exit_block`, `contains_try`
- C value-position: `c::cfg::gen_value` + `unparen`/`short_circuit_value`/`structured_value`; `gen_cond` is the lowering engine; `disc_src` in `gen_switch`
- Storage: `core::fact_store::delete_for_source_and_variant` vs `delete_for_source` — choice rule documented on both methods (single-variant producers vs full-variant-set producers)
- Python lambda walrus: `python::cfg::build_lambda` + `walrus_defs_of`/`collect_walrus`

### Verification Performed

```bash
cargo build --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

All passed locally after each increment; CI run on PR #98 pending at handoff time.

### Uncertainty

- C `gen_value` emits duplicate successor edges when `gen_cond` is called with `tt == ft` (the join) — analyses tolerate duplicate successors, but a future dedup pass may be warranted.
- `strata versions` variant-scoped delete assumes version facts are only ever written under the invocation variant — true today (`insert_with_variant(&fact, &variant)` single site); if a future producer merges per-file variants like dataflow does, it must switch back to `delete_for_source`.
- Python lambda walrus scope verified empirically on the local CPython (walrus binds lambda-locals, does not leak); comprehension walrus still binds containing scope and remains unmodeled inside lambda graphs (comprehension interiors are uses-only anyway).
- `async_closure_expression` appears in skip-lists defensively but is not a node type in tree-sitter-rust 0.24.2 — `async |x| ..` parse shape unverified.
