# Handoff — 2026-12-07 — Python CFG precision: try-handler reachability and class bodies

## Task summary

**What was the task?**
Autonomous session per `docs/development/agent-kickoff-prompt.md`: continue Phase 2 roadmap work in small verified increments, committing locally, opening PRs at coherent boundaries, and merging once CI passes.

**What did you accomplish?**
Two increments on branch `feature/python-cfg-try-class` (one PR):

- `feat(frontends)`: Python `try`/`except` handlers are now reachable from every block created while generating the try body, not just the entry block. `gen_try` records `body_block_start..body_block_end` around `gen_seq(body)` and edges each `except`/`except*` handler entry from `body_b` plus all blocks in that range — an exception can be raised at any statement, so handler entries now see definitions made inside the body (e.g. a `y = 2` inside an `if` in the try body reaches `return y` in the handler). `else` still runs only on normal completion; `finally` handling unchanged.
- `feat(frontends)`: Python `class` bodies now contribute creation-time uses. `gen_class` binds the class name as a local def, emits uses for the `superclasses` argument list (bases, `metaclass=`, etc.), and walks each top-level body statement via `class_stmt_uses`: simple assignments contribute RHS/place uses only (targets bind class attributes, not local defs), `def`/`import` contribute nothing, `decorated_definition` contributes decorator uses (shared `decorator_uses` helper), nested `class_definition`s recurse, `type_alias_statement` contributes RHS uses, and other statements fall back to `uses_of` (syntactic uses — binding positions inside compound statements may over-count). Nested `def`/`lambda` interiors remain unanalyzed (methods still get their own graphs via `function_graphs` traversal).

**Status:** Complete for this session's increments. Phase 2 remains "Started" overall.

### What you inspected

- `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md`, `docs/risks-and-unknowns.md`, `CONTRIBUTING.md`, prior handoff `handoff-2026-12-07-cfg-gap-closures-2.md`
- `frontends/src/python/cfg.rs` (`gen_try`, `gen_node`, `collect_uses`, `collect_walrus`, `assign_parts`, `uses_of`, test module)
- `frontends/src/{rust,go,c}/cfg.rs` limitation docs (to pick the next gap)
- `core/src/fact_store.rs` index list and `core/src/cmake.rs`/`core/src/cargo.rs` gap notes (considered and deferred)

### What you changed

- `frontends/src/python/cfg.rs` — `gen_try` body-block range + handler edges; `gen_class`/`class_stmt_uses`/`decorator_uses`; `class_definition` arm in `gen_node`; doc comments, `PYTHON_CFG_ASSUMPTIONS`; 3 new tests
- Docs: `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md`

### What remains

**Unfinished work (roadmap, earliest first):**
- 2.1: type information / Tier 4+ for all languages (large)
- 2.2 CFG gaps still open: Rust `?` edges (needs an exit/sink block in `FunctionGraph` — no exit node today; consider a decision record first), Rust control-flow expressions in value position (`let x = if ..` — arm defs are scoped, so straight-line uses may be the right approximation), C ternary/`&&`/`||`/comma short-circuit branching (needs expression-level CFG generation), C `longjmp`/`setjmp`/statement expressions, Python decorated-`def` name binding (decorated defs bind no def today — pre-existing approximation), Go type-switch alias conflation (needs identity beyond names), finer liveness/dead-store granularity, expression-level available expressions, abstract interpretation, context sensitivity
- 2.3: broader graph indexes for other fact types, content-addressed caching, finer-grained invalidation
- 2.4: deeper Cargo semantics (non-string `[workspace.package]` fields, patch version-req compatibility, profiles applied to dep graph); CMake depth
- 2.5: plugin system (not started — large)
- 2.6: complete (per-directory nested `strata.toml` landed)
- 2.7: complete pending only the Python-variant decision, which is recorded (Python facts stay agnostically variant-tagged)

**Known issues:** none introduced.

**Follow-up tasks:**
- [ ] Rust `?` edges — requires an exit/sink block convention in `FunctionGraph` or per-function exit handling in `core::dataflow`; affects all six analyses' outputs. Write a small decision record first.
- [ ] C ternary/`&&`/`||` short-circuit branching — expression-level CFG generation; larger than the flattened-statement model.
- [ ] Python decorated `def`/`class` names bind no definition today (pre-existing approximation in the `decorated_definition` arm).

### Where to look

- Python try handlers: `python::cfg::gen_try` — `body_block_start`/`body_block_end` snapshot around `gen_seq(body)`; every block in `body_b..range` edges to each handler entry
- Python class bodies: `python::cfg::gen_class` + `class_stmt_uses` (recursive for nested classes); `decorator_uses` shared with the `decorated_definition` arm
- `collect_uses` still skips `class_definition` interiors — correct now that `gen_class` handles them explicitly (uses_of on a class node would miss the structured handling)
- Fact invalidation: `core/src/fact_store.rs::delete_for_source`

### Verification performed

```bash
cargo build --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

All passed locally; CI on the PR.

### Uncertainty

- `class_stmt_uses` fallback (`uses_of` on compound statements like `if`/`for` inside class bodies) counts binding positions (assignment targets, loop targets) as uses — an over-approximation documented in the module docs and `PYTHON_CFG_ASSUMPTIONS`; it can suppress dead-store reports inside class bodies but never invents definitions.
- Decorated `def`/`class` statements (the `decorated_definition` wrapper) still contribute only decorator uses — the wrapped definition's name/body are unanalyzed, matching the pre-existing approximation for decorated functions.
- Exceptions raised inside a class body at class-creation time are not modeled (class bodies emit flat use statements, no CFG structure) — consistent with the statement-level granularity of the rest of the frontend.
