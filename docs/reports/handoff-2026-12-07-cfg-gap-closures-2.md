# Handoff — 2026-12-07 — Phase 2 increments: CFG gap closures (Go fallthrough, Python uses/finally, C nested assignments)

## Task Summary

**What was the task?**
Autonomous session per `docs/development/agent-kickoff-prompt.md`: continue Phase 2 roadmap work in small verified increments, committing locally, opening PRs at coherent boundaries, and merging once CI passes.

**What did you accomplish?**
Four increments across two merged PRs:

- **PR #85** (`feature/go-fallthrough-python-decorators`, merged):
  - `feat(frontends)`: Go expression-switch `fallthrough` — `go::cfg::gen_switch` edges a case's exit to the next clause in source order via `case_falls_through` (final non-comment/non-empty statement); trailing `fallthrough` (invalid Go) falls back to the join; type-switch/select unaffected.
  - `feat(frontends)`: Python `decorated_definition` decorator expressions and `type_alias_statement` RHS type expressions contribute variable uses in `python::cfg`; decorated bodies stay unanalyzed, alias names bind no definition.
  - `feat(frontends)`: C assignments/updates nested inside expressions bind definitions — `c::cfg::expr_parts`/`collect_expr_parts`/`collect_target_parts` handle `assignment_expression`/`update_expression`/`comma_expression` descendants in conditions, case values, call arguments, and initializer values (e.g. `while ((c = getc()) != EOF)`); ordering within one expression stays flattened. `emit_expr_stmt`, `gen_assignment` RHS, `gen_declarator` init, and all condition/case-value sites route through it.
- **PR #86** (`feature/python-cfg-finally-exits`, merged):
  - `feat(frontends)`: Python `finally` bodies now run on modeled exits — `CfgBuilder::finally_stack` (tagged by try body-block id, stores `finally_clause` byte `Range`s re-located via `tree.root_node().descendant_for_byte_range`); `return`/`raise` run all enclosing finallys innermost-first (`run_finally_exits(0)`), `break`/`continue` run only finallys pushed inside their target loop via `LoopCtx::finally_depth`. Each `try` removes its own ctx by tag (rposition) since exiting paths may already have consumed it. Normal completion still emits `finally` into the join block.

**Status:** Complete for this session's increments. Phase 2 remains "Started" overall.

### What You Inspected

- `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md`, `docs/risks-and-unknowns.md`, `CONTRIBUTING.md`, prior handoff `handoff-2026-12-07-phase2-increments.md`
- `frontends/src/go/cfg.rs` (`gen_switch`, `gen_case_body`, `label_text`)
- `frontends/src/python/cfg.rs` (`gen_try`, `gen_jump`, `gen_node`, `LoopCtx`, `collect_uses`)
- `frontends/src/c/cfg.rs` (`gen_expression`, `gen_assignment`, `emit_expr_stmt`, condition sites, `collect_uses`)
- tree-sitter node-types.json for tree-sitter-python 0.23.6 / tree-sitter-rust 0.24.2 (decorator, type_alias_statement, try_expression shapes)
- `core/src/dataflow.rs` (`reaching_definitions` result pass)

### What You Changed

- `frontends/src/go/cfg.rs` — `case_falls_through` helper, `gen_switch` fallthrough_exit chaining, docs/assumptions, 1 test
- `frontends/src/python/cfg.rs` — `decorated_definition`/`type_alias_statement` arms in `gen_node`, `finally_stack`/`run_finally_exits`/`LoopCtx::finally_depth`, `CfgBuilder` gained `tree: &Tree` + `'t` lifetime, `build_function` takes `&Tree`, 4 tests
- `frontends/src/c/cfg.rs` — `expr_parts`/`collect_expr_parts`/`collect_target_parts`, `emit_expr_stmt`/`gen_assignment`/`gen_declarator`/condition sites route through it, docs/assumptions, 1 test
- Docs: `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md`

### What Remains

**Unfinished work (roadmap, earliest first):**
- 2.1: type information / Tier 4+ for all languages (large)
- 2.2 CFG gaps still open: Rust closures, `?` edges (needs an exit/sink block — `FunctionGraph` has no exit node today), control-flow expressions in value position; Python lambdas/nested scopes/decorated bodies, `try` handler approximation, comprehension targets (correct as-is — comprehension-local); Go `func_literal` bodies, type expressions as uses, `select` approximations, type-switch alias conflation; C ternary/`&&`/`||`/comma short-circuit branching, `case` ranges, `longjmp`/`setjmp`, statement expressions. Also finer liveness/dead-store granularity, expression-level available expressions, abstract interpretation, context sensitivity.
- 2.3: broader graph indexes for other fact types, content-addressed caching, finer-grained invalidation
- 2.4: deeper Cargo semantics; CMake depth
- 2.5: plugin system (not started — large)
- 2.6: per-directory nested `strata.toml` configs (last remaining item there)
- 2.7: Python build-configuration derivation — only variant-producer gap; likely needs a decision that Python facts stay agnostic (no conditional-compilation analog)

**Known issues:** none introduced.

**Follow-up tasks:**
- [ ] Rust `?` edges — requires introducing an exit/sink block into `FunctionGraph` or an equivalent convention; affects all six analyses' outputs. Consider a small decision record first.
- [ ] C ternary/`&&`/`||` short-circuit branching — needs expression-level CFG generation (bigger than the flattened-statement model used so far)
- [ ] Per-directory nested `strata.toml` (roadmap 2.6 tail)
- [ ] Go `func_literal` bodies as separate (unnamed) graphs

### Where to Look

- CFG lowering: `frontends/src/{rust,go,c,python}/cfg.rs` — each documents its supported subset and `*_CFG_ASSUMPTIONS`
- Go fallthrough: `go::cfg::gen_switch` + `case_falls_through` (source-order clause chaining; only `expression_switch_statement` honors it)
- Python finally exits: `python::cfg::run_finally_exits(keep)` — `keep=0` for return/raise, `LoopCtx::finally_depth` for break/continue; ctxs tagged by try `body_b` block id, stored as `tree_sitter::Range` and re-located via `tree.root_node().descendant_for_byte_range` (store the `finally_clause` range, NOT the inner `block` range — the block's range can resolve to a deeper node like `assignment`)
- C nested-expression defs: `c::cfg::expr_parts` (uses+bindings) feeds `emit_expr_stmt`, `gen_assignment` RHS, `gen_declarator` init, and all `if`/`for`/`while`/`do`/`switch` condition + `case` value sites
- Fact invalidation: `core/src/fact_store.rs::delete_for_source`, producers stamp `Provenance.source` with the analyzed scope

### Verification Performed

```bash
cargo build --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

All passed locally and in GitHub Actions CI on both PRs.

### Uncertainty

- Python `finally` duplication: each modeled exit generates a fresh copy of the finally body (new `DefId`s per copy) — deliberate, preserves exit-target correlation; analyses treat them as distinct defs at the same source pos.
- `break`/`continue` inside a `finally` body resolve targets via `loop_stack` normally and run remaining outer finallys down to the loop's `finally_depth` — matches Python semantics but is only covered by construction, not a dedicated test.
- `descendant_for_byte_range` assumes the stored `finally_clause` range uniquely identifies the clause (true: it includes the `finally` keyword); a same-range collision would silently skip the body.
- C `expr_parts` flattens intra-expression ordering into one statement — same approximation level as before, but defs from conditional positions (ternary branches) are now recorded unconditionally, consistent with the documented straight-line evaluation.
