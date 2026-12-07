# Handoff — 2026-12-07 — CFG gap closures (Rust `?`, Python def names, C short-circuit) + Cargo workspace.package

## Task summary

**What was the task?**
Autonomous session per `docs/development/agent-kickoff-prompt.md`: continue Phase 2 roadmap work in small verified increments, committing locally, opening PRs at coherent boundaries, and merging once CI passes.

**What did you accomplish?**
Two PRs, both merged to `main`:

- **PR #95** (`55860fa`, branch `feature/phase2-cfg-cargo-increments`), three increments:
  - `feat(frontends)`: Rust `?` operator now produces CFG early-exit edges. `frontends/src/rust/cfg.rs` added a shared per-graph dead-end exit block (`CfgBuilder::try_split`/`emit_with_try`/`exit_block`); `try_expression` sites split the current block so `?` early-returns route to the exit and a continuation holds post-`?` defs. Covers let/assign/expr/tail statements, if/while conditions, match scrutinees and arm guards, for iterators, let-else values, and closure expression bodies. Decision record: `docs/decisions/rust-try-cfg-edges.md`. `contains_try` scans lowered subtrees while skipping closure/async/item interiors.
  - `feat(frontends)`: Python `def` statements (decorated or not) now bind their name as a def and contribute def-time uses (param defaults, param/return annotations). `python::cfg::gen_function_stmt`/`function_def_uses` handle plain and wrapped defs; `decorated_definition` emits decorator uses then delegates; `class_stmt_uses` counts def-time uses for methods/decorated members without binding names.
  - `feat(core)`: Cargo `package_inherited` no longer drops non-string `[workspace.package]` values — `render_value` renders strings verbatim, arrays/tables in inline TOML-ish form, scalars via `Display` (e.g. `keywords = ["a", "b"]`, `publish = false`).
- **PR #96** (`f52922b`, branch `feature/c-cfg-short-circuit`):
  - `feat(frontends)`: C condition expressions lower to real control flow. `c::cfg::gen_cond` decomposes `if`/`for`/`while`/`do`-`while` conditions: `&&`/`||` split operands into blocks with short-circuit edges, `!` swaps truthy/falsy targets (recursively), parentheses recurse, `?:` evaluates the picked arm only. `logical_operator`/`is_logical_not` detect operator tokens. Value positions (initializers, call args, `switch` discriminant) and comma expressions stay flat — updated `C_CFG_ASSUMPTIONS` and module docs. Six new tests.

**Status:** Complete for this session's increments. Phase 2 remains "Started" overall.

### What you inspected

- `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md`, prior handoffs
- `frontends/src/rust/cfg.rs`, `frontends/src/python/cfg.rs`, `frontends/src/c/cfg.rs` (full lowering + test modules)
- `core/src/dataflow.rs` (`FunctionGraph`/`BasicBlock`/`Statement` shape), `core/src/fact_store.rs` (index audit — concluded a composite `(fact_type, variant)` index would NOT help `query_by_type_for_variant`'s OR-clause SQL), `core/src/cargo.rs` (`package_inherited`, `apply_patches`)

### What you changed

- `frontends/src/rust/cfg.rs`, `frontends/src/python/cfg.rs`, `frontends/src/c/cfg.rs` — CFG lowering + tests
- `core/src/cargo.rs` — `render_value` + `package_inherited` population
- Docs: `docs/decisions/rust-try-cfg-edges.md` (new), `implementation-roadmap.md` §2.2/§2.4, `project-status.md`, `repository-map.md`

### What remains

**Unfinished work (roadmap, earliest first):**
- 2.1: type information / Tier 4+ for all languages (large)
- 2.2 CFG gaps still open: Rust `?` inside macro token trees and `?` as `return`/`break`/`continue` operand stays unmodeled; Rust control-flow expressions in value position; async blocks/closures and nested items unanalyzed; Python lambdas single-expression bodies, `:=` targets bind enclosing scope unmodeled, comprehension targets; Go type-switch alias conflation (needs identity beyond names), `select`/type-switch approximations; C `&&`/`||`/`!`/`?:` in *value* position still straight-line (condition position now modeled), `longjmp`/`setjmp`/statement expressions/VLA, GNU `case lo ... hi` ranges approximate; finer liveness/dead-store granularity, expression-level available expressions, abstract interpretation, context sensitivity
- 2.3: content-addressed caching, finer-grained invalidation (composite fact-type/variant index evaluated and rejected — OR-clause bypasses it)
- 2.4: Cargo patch version-req compatibility + unused-patch reporting (`apply_patches` matches by name only), alternate dep registries, profiles applied to dep graph; CMake depth (directory scopes, `target_compile_options`, configure-time conditionals/generator expressions)
- 2.5: plugin system (not started — large)

**Known issues:** none introduced.

**Follow-up tasks:**
- [ ] C value-position short-circuit (`x = a && b`, `f(a || b)`, ternary in initializers) — needs expression-level CFG generation mid-statement; larger than the condition-position `gen_cond` just landed. `gen_cond` in `c/cfg.rs` is the template.
- [ ] Cargo patch version-req compat — needs a semver-ish version-req matcher; `apply_patches` at `core/src/cargo.rs` ~line 210.
- [ ] CMake `target_compile_options`/directory scopes — `core/src/cmake.rs`.

### Where to look

- Rust `?`: `rust::cfg::try_split`/`emit_with_try`/`exit_block`/`contains_try`; decision `docs/decisions/rust-try-cfg-edges.md`
- Python def names: `python::cfg::gen_function_stmt`/`function_def_uses`/`class_stmt_uses`/`decorator_uses`
- C short-circuit: `c::cfg::gen_cond` + `logical_operator`/`is_logical_not`; call sites in `gen_if`/`gen_for`/`gen_while`/`gen_do_while` (target blocks are created *before* `gen_cond` so edges can be wired during decomposition)
- Cargo: `core::cargo::render_value`, `package_inherited` fill site ~line 646

### Verification performed

```bash
cargo build --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

All passed locally on both branches; CI green on PRs #95 and #96 before squash-merge.

### Uncertainty

- C `gen_cond` treats the `condition` field uniformly across `if`/`for`/`while`/`do` — verified by tests for `if`/`while`; `for`/`do` share the code path but have no dedicated short-circuit test.
- `render_value` table rendering is inline `{ k = v }` TOML-ish, not canonical TOML — fine for `package_inherited`'s string-map consumers, but consumers needing exact TOML should re-parse.
- Rust `?` exit blocks are dead-ends with no statements; per-block fact emission already filters empty blocks, but any future exit-sensitive analysis must treat them as function exits explicitly.
