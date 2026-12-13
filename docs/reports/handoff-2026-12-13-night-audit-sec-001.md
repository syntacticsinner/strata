# Handoff — Night work session: AUDIT-SEC-001 depth guard (round 2)

## Task Summary

**What was the task?** Autonomous `work` session (night effort) continuing roadmap Phase 4: Round 1 = 4.2 corpus measurement, Round 2 = 4.4 AUDIT-SEC-001 stack-overflow fix, Round 3 = 4.3 reliability or 4.2 scalability follow-ups.

**What did you accomplish?**
- **Round 2 complete.** AUDIT-SEC-001 (stack overflow on deeply nested syntax) fixed across all eight language frontends and merged-ready as **PR #335** (`fix(frontends): bound tree-walk recursion depth across all frontends`).
- New `frontends/src/depth.rs`: thread-local `DepthGuard`, `MAX_DEPTH = 256`, RAII enter/drop, `is_active()` early-return pattern.
- ~140 recursive functions instrumented across `frontends/src/{c,cpp,go,java,js,ts,rust,python}.rs`, their `*/cfg.rs` modules, `c/preproc.rs`, `go/build.rs`, `js_project.rs`, `project.rs` (`split_use_paths`), plus fn-pointer-passed recursive predicates (`is_bare_call` ×6, `single_block_cond`, `short_circuit_value`, `contains_try`).
- `cli/src/main.rs`: `main` now spawns `real_main` on a 256 MiB stack thread; rayon global pool installed with same stack size.
- Regression tests: `depth_tests` mod in each frontend (20k-deep parens through `symbols`/`call_sites`/`semantic_model`/`cfg::function_graphs`), plus python's existing 200k-deep suite and `depth::tests::guard_bounds_recursion`.
- `docs/audits/findings-index.md`: AUDIT-SEC-001 → Resolved.
- Verified: `cargo build --workspace --all-targets`, `cargo test --workspace` (all green), `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check`. CLI: `strata symbols|calls|dataflow` on 200k-deep `/tmp/deep.py` exit 0 (`analyze` needs a project dir — unrelated).

**Status:** Round 2 complete, PR #335 open. Round 1 corpus run still in progress.

### Critical implementation note (do not regress)

`DepthGuard::enter()` must return an **always-present guard with an `active: bool` field** — NOT `Option<DepthGuard>`. The `Option` destructure pattern (`let Some(_depth) = ... else`) caused rustc to drop the moved-out ZST guard early while recursion frames stayed live (measured 1595 live frames vs depth=8), silently defeating the cap. `depth.rs` doc comment records this.

`MAX_DEPTH = 256` (not 512): java `collect_symbols` uses ~3 stack frames per guarded level (walker + `for_each_named_child` + closure); 512 overflowed 2 MiB test-thread stacks in debug builds. 256 passes everywhere; CLI workers have 256 MiB anyway.

### What You Inspected
- `frontends/src/depth.rs` — final guard implementation
- All `frontends/src/**/*.rs` — recursive-walk survey (self-calls, mutual `gen_*` CFG hubs, fn-pointer-passed predicates via `is_some_and`/`any`/`map`)
- `docs/audits/findings-index.md`, `docs/development/implementation-roadmap.md` (§4.3/4.4)

### What Remains
- **Round 1 (in progress):** corpus run `strata corpus run corpus/manifest.toml --with-callgraph --with-dataflow --with-concepts --baselines corpus/baselines --json` still running in background shell `e8fcce` (~48 min CPU at handoff; started 20:16, uses pre-guard binary — depth guard adds only a TLS check per call, results still valid). Output → `/tmp/corpus-run-all.json` (currently 0 bytes until finish). On completion: compare against `corpus/baselines`, file/fix 4.2 scalability findings, commit baseline refresh.
- **Round 3 (pending):** roadmap 4.3 reliability slice (error handling / failure recovery / resource limits — pick a concrete item from `docs/risks-and-unknowns.md` or audit findings) OR 4.2 scalability fixes if corpus results show regressions.
- **Cadence:** batch audit due after 3–5 completed items this session; handoff/report at session end.
- Open audit findings remaining: AUDIT-PERF-001 (#57), AUDIT-ARCH-001.

### Where to Look
- Guard mechanism: `frontends/src/depth.rs`; call-site pattern `let _depth = DepthGuard::enter(); if !_depth.is_active() { return <empty>; }`
- Depth tests: `mod depth_tests` at end of each `frontends/src/<lang>.rs`
- Corpus command/state: see Round 1 note above; baselines in `corpus/baselines/`

### Uncertainty
- `gh` issue references "#42"/"#57" in audit docs appear stale (issue #42 on GitHub is an unrelated merged Cargo-inheritance PR); findings-index is the live tracker.
- Mutual-recursion survey was pair-based; 3+-cycles among *unguarded* helpers are unlikely (remaining unguarded recursive-looking fns were verified false positives: `parse`/`parse_str` wrappers, `has_error` tree-sitter calls, `new` constructors, trait-impl wrappers) but not exhaustively proven.
