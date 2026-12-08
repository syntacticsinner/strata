# Handoff — 2026-12-08 — Phase 2 increments round 2: Rust guard/item/use/let-chain/macro-`?` fixes, C statement expressions + array bounds

## Task Summary

**What was the task?**
Continuation of the autonomous session per `docs/development/agent-kickoff-prompt.md` (user: "continue"): keep closing Phase 2 CFG-lowering gaps in small verified increments on `feature/phase2-next-increments`, then PR/merge/handoff.

**What did you accomplish?**
One PR (**#99**, branch `feature/phase2-next-increments`), 10 commits:

- `fix(frontends)` **Rust match-arm guards**: the `if` guard is a field of `match_pattern` (`condition`), not `match_arm` — `arm.child_by_field_name("condition")` always returned `None`, so guard identifiers were collected as *pattern defs* by `pattern_defs(match_pattern)` and their uses dropped entirely. New `gen_guard`/`gen_let_condition` read the guard correctly: control-flow guards (`pat if if ..`/`match ..`) lower to real branches, `let`/`let_chain` guards bind patterns + use values, other guards emit flat uses. Only the `match_pattern`'s `_pattern` child feeds `pattern_defs` now.
- `feat(frontends)` **Rust nested items**: `gen_item` binds `function_item`/`struct_item`/`enum_item`/`union_item`/`trait_item`/`mod_item`/`const_item`/`static_item`/`type_item` names as defs in the enclosing scope. Nested bodies already lowered to their own graphs via the top-level DFS (the "nested items unanalyzed" doc was stale).
- `feat(frontends)` **Rust `use`/`extern crate`**: `use_bound_names`/`path_last_segment` bind imported names — leaf identifiers, `as` aliases, `self` items (parent path's last segment), nested `use_list`/`scoped_use_list`; `use_wildcard`/`crate`/`self`/`super` bind nothing. `extern_crate_declaration` binds `alias` else `name`.
- `feat(frontends)` **Rust let-chains**: `condition_parts` handles `let_chain` on `if`/`while` — each `let_condition` contributes pattern defs + value uses (previously the whole chain fell back to `uses_of`, losing bindings).
- `feat(frontends)` **Rust `?` in macro token trees**: `contains_try` scans *all* children (not just named) for the anonymous `"?"` token inside `token_tree`s, so `foo!(bar()?)` splits to the shared dead-end exit like `try_expression`; `attribute_item`/`inner_attribute_item` skipped (`?` there is attribute syntax). `macro_invocation` gen path now uses `emit_with_try`. All token-tree uses stay in the pre-split block.
- `feat(frontends)` **C GNU statement expressions**: `({ ... })` parses as `parenthesized_expression`→`compound_statement`; `gen_value`/`structured_value` lower the compound via `gen_seq` in order; bindings ignore the block scope (name-only identity).
- `feat(frontends)` **C array bounds**: `collect_array_sizes` gathers `array_declarator` `size` expressions in declarator chains (`int a[n]`, `int a[2][m]`, `int (*p)[k]`) as uses before the initializer; function declarators/parameter lists skipped, `[*]` inferred sizes ignored.
- `docs(frontends)` ×2 **stale-coverage corrections**: async closures share `closure_expression` (no `async_closure_expression` node exists — they already lowered to `<closure@LINE:COL>` graphs); Python nested `def` bodies already lower to their own graphs.

**Status:** PR #99 open; CI pending at handoff time.

### What You Inspected

- `frontends/src/rust/cfg.rs` (`gen_match` arm loop, `gen_guard`, `gen_item`, `use_bound_names`, `condition_parts`, `contains_try`, `value_expr`), `frontends/src/c/cfg.rs` (`gen_declarator`, `collect_array_sizes`, `gen_value`), `frontends/src/python/cfg.rs` (assumptions)
- tree-sitter-rust 0.24.2 `node-types.json`: `match_arm` fields = `pattern`+`value` only; `match_pattern` has `condition` (`_expression`/`let_chain`/`let_condition`) + required `_pattern` child; no `async_closure_expression`/`use_tree` types; `let_chain` children = `_expression`/`let_condition`; `use_declaration.argument` + `use_as_clause`/`use_list`/`scoped_use_list`/`use_wildcard`/`scoped_identifier` fields
- tree-sitter-c 0.24.2 `node-types.json`: `array_declarator` `size` field (`*`|`expression`), `init_declarator` fields
- Verified via `strata dataflow` on `/tmp` fixtures: nested `fn` items get own graphs; async closures → `<closure@LINE:COL>`; nested Python `def` → own graph + enclosing def; `use`/`extern crate`/let-chain/`?`-in-macro/VLA all produce expected defs/uses
- `docs/audits/findings-index.md`, `gh issue list` (empty), roadmap status sections

### What You Changed

- `frontends/src/rust/cfg.rs` — `gen_guard`/`gen_let_condition`, `gen_item` (+`use_bound_names`/`path_last_condition`... see `path_last_segment`), `condition_parts` let_chain arm, `contains_try` all-children `"?"` scan + attribute skip, `macro_invocation`→`emit_with_try`, dead `async_closure_expression` strings removed, module docs + `CFG_ASSUMPTIONS`, ~12 new tests
- `frontends/src/c/cfg.rs` — `collect_array_sizes` + `gen_declarator` size-use emission, module docs + `C_CFG_ASSUMPTIONS`, 1 new test
- `frontends/src/python/cfg.rs` — `PYTHON_CFG_ASSUMPTIONS` wording only
- Docs: `project-status.md`, `repository-map.md` (6 new "Last updated" entries), `implementation-roadmap.md`

### What Remains

**Unfinished work (roadmap, earliest first):**
- 2.1 type information / Tier 4+ (large)
- 2.2 residual CFG gaps: control-flow expressions nested inside other expressions (`f(if c {a} else {b})`, `x + match ..` — needs mid-expression CFG generation); finer liveness/dead-store granularity; expression-level available expressions; abstract interpretation; context sensitivity; Go type expressions/`select`/type-switch approximations (alias conflation needs identity beyond names); C `longjmp`/`setjmp`/true VLA semantics/GNU `case lo ... hi` range semantics; Python comprehension targets (deliberate — comprehension-local scope, correct as-is); Rust `use` glob imports bind nothing nameable (correct); attribute-macro token trees other than `?` unmodeled
- 2.3 content-addressed caching, finer-grained invalidation, broader graph indexes
- 2.4 Cargo patch version-req compatibility + unused-patch reporting (needs semver/req matcher AND patch-source version resolution — the patch's real version comes from its manifest, not the spec), alternate dep registries, profile application to dep graph; CMake directory scopes, `target_compile_options`, configure-time conditionals/generator expressions
- 2.5 plugin system (large)
- 2.7 Python variant derivation — resolved agnostic by decision; remaining fabric items per `docs/audits/2026-12-06-scaling-architecture-review.md`

**Known issues / uncertainties:**
- `contains_try` `"?"`-token detection can false-positive on `?` used as macro DSL syntax inside token trees (rare) — adds a spurious exit edge; documented approximation
- `use a::b::{self}` binds `b` via `path_last_segment`; `use self::x`/`crate::` paths bind nothing for `self` items (acceptable)
- Match-guard `let` bindings land in the arm block before the arm body — Rust let-chains in guards are edition-2024; tree-sitter parses regardless
- `gen_item` emits item-name defs but no uses from item signatures/bodies (bodies are separate graphs; type positions aren't uses) — `const`/`static` initializer exprs are lazily evaluated, correctly not enclosing-scope uses

**Follow-up tasks:**
- [ ] Merge PR #99 once CI passes
- [ ] Mid-expression control-flow lowering (call args, binary operands) — the largest remaining CFG gap; `value_expr`/`gen_expr` recursion is the template but needs per-subexpression block threading
- [ ] Cargo `[patch]` version-req compat — needs `core::cargo` semver matcher + patch manifest resolution

### Where to Look

- Rust guards: `rust::cfg::gen_match` arm loop (~line 945) + `gen_guard`/`gen_let_condition` (~line 1010); `match_pattern.condition` field is the key grammar fact
- Rust items/use: `rust::cfg::gen_item`, `use_bound_names`, `path_last_segment` (~line 460-530, 1290+)
- Rust `?`/let-chains: `contains_try` (~line 1240), `condition_parts` (~line 1180), `emit_with_try`/`try_split`/`exit_block`
- C bounds/statements: `c::cfg::collect_array_sizes` (~line 1070), `gen_declarator` (~line 950), `gen_value`/`structured_value`
- Verification: `cargo build/test/clippy/fmt --workspace`; `strata dataflow <file>` smoke tests
