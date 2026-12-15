# Work-Auto Handoff — Rounds 8–9: X9 Panic-Method + Assert-Macro May-Edges

## Task Summary

**What was the task?**
Autonomous `work auto continue` kickoff session on the Strata repo, resuming the capability-extension loop from `handoff-2026-12-15-work-auto-r6-r7.md`.

**What did you accomplish?**
Two rounds merged to `main`, both X9 `error_edges` producer slices in the Rust lowering:

- **Round 8 — panic-method may-edges** (PR #362, `f41a8c4`): `.unwrap()`/`.expect()`/`.unwrap_err()`/`.expect_err()` receiver-method calls record `error_edges` to the shared exit block via `panic_method_edges`/`panic_method_calls` (`PANIC_METHODS`) — success path continues (may-panic, not divergence). Spelling-based over-approximation for any receiver; closures/async blocks excluded (separate graphs). Hooked at `gen_expr`/`gen_node` catch-all arms plus flat paths for `let` RHS, `return` operands, `if`/`while` conditions, `for` iterables, `match` scrutinees.
- **Round 9 — assert-family conditional panics** (PR #363, `691cc2b`): `assert!`/`assert_eq!`/`assert_ne!`/`debug_assert!`/`debug_assert_eq!`/`debug_assert_ne!` record may-panic `error_edges` via `panic_macro`/`panic_macro_edge` — conditional panic, path continues. New `may_exit_edge` helper dedups may-panic edges per block (shared by both producers). `conditional_panics_record_no_error_edges` test replaced by `conditional_panics_record_error_edges_but_continue`.

**Status:**
- [x] Complete — both rounds verified, PR'd, CI-green, squash-merged; stopped at a clean round boundary.

### What You Inspected

**Files examined:**
- `frontends/src/rust/cfg.rs` — `gen_expr`/`gen_node`/`gen_let`/`gen_return`/`gen_if`/`gen_while`/`gen_for`/`gen_match` lowering paths, `try_split`/`exit_block`/`diverging_macro_exit`, `diverging_macro`/`panic_macro` predicates, `call_record`/`field_expression` shape
- `core/src/dataflow.rs` — `BasicBlock`/`ErrorEdge` shapes (ids == block indices)
- `tree-sitter-rust-0.24.2` node kinds (prior round: `_` is anonymous)

**Documentation read:**
- `docs/development/agent-session-types.md`, `agent-kickoff-prompt.md`, `handoff-2026-12-15-work-auto-r6-r7.md`, `docs/planning/capability-extensions.md` X9/X10/X12 rows

### What You Changed

**Files created:** `docs/reports/handoff-2026-12-15-work-auto-r8-r9.md` (this file)

**Files modified (Round 8, PR #362):**
- `frontends/src/rust/cfg.rs` — `PANIC_METHODS`, `panic_method_calls`, `panic_method_edges`, hook sites, test `panic_methods_record_error_edges`
- `docs/decisions/error-flow-edges.md`, `docs/planning/capability-extensions.md` (X9 row), `docs/project-status.md`

**Files modified (Round 9, PR #363):**
- `frontends/src/rust/cfg.rs` — `panic_macro`, `panic_macro_edge`, `may_exit_edge` (dedup), hooks in `gen_expr` macro arm + `gen_node` catch-all, test rewrite
- `docs/decisions/error-flow-edges.md`, `docs/planning/capability-extensions.md`, `docs/project-status.md`

### Resume State

**Current position:**
- Active task/increment: none — Round 9 merged; loop continues next kickoff
- Exact next action: select Round 10 batch per `work` effort table
- Todo/done state: Rounds 8–9 done; handoff written

**Durable state already written:**
- [x] `docs/project-status.md` updated through Round 9
- [x] `error-flow-edges` decision + X9 row current
- [x] This handoff

**Compression safety:**
- [x] Checkpointed at merged-PR boundary
- [x] No in-progress task spans compression
- [x] Next agent should reread `capability-extensions.md` X9/X10/X12 rows + `error-flow-edges.md` before selecting

### What Remains

**Unfinished work (Round 10+ candidates):**
- [ ] X9 remainder: Go error-idiom recognition (explicitly non-CFG mechanism — likely needs value-flow not CFG edges), uncaught-propagation exits, error-only uses/taint consumers, variant-state suppression of provably-safe panic calls, `expect`/`unwrap` inside macro token trees (not parsed as `call_expression`)
- [ ] X10 remainder: `while`-induction/trip-count beyond `for`-range inductions
- [ ] X12 remainder: non-catch-all fallthrough arms, or-pattern unions, payload bindings, non-identifier scrutinees, user enums (needs AUDIT-FE-001 import evidence), TS-union extraction, interprocedural return summaries
- [ ] G-series `strata-result/1` breadth, roadmap 4.4 sandboxing continuation

**Known issues:** none new.

**Technical debt:**
- May-panic edges are unconditional over-approximations — a consumer-side suppression pass using `variant_envs` (skip edge when receiver proven `Some`/`Ok`) is the documented next refinement.
- `panic_method_calls` descends into control-flow subexpressions inside flat-emitted expressions, recording edges from the enclosing block — sound may-edges but coarser than the precise arm-block edges recorded when those subexpressions lower separately.

### Where To Look

**For the next person working on this:**
- Start here: `docs/planning/capability-extensions.md` rows X9/X10/X12 (remaining-work columns current)
- Key files: `frontends/src/rust/cfg.rs` (`may_exit_edge`/`panic_macro_edge`/`panic_method_edges` ~line 596–640, `panic_macro` ~line 2587, `panic_method_calls`/`PANIC_METHODS` ~line 3227+), `core/src/dataflow.rs` (`variant_envs`, `ErrorEdge`)
- Related decisions: `docs/decisions/error-flow-edges.md`, `error-path-analysis.md`, `variant-pattern-narrowing.md`

### Verification Performed

**Tests run:**
```bash
cargo test --workspace        # all green (438 frontend tests)
cargo clippy --workspace --all-targets -- -D warnings   # clean
cargo fmt --all -- --check   # clean
```

**Results:** all tests passed; CI green on PRs #362 and #363.

### What You Learned

**Surprises or discoveries:**
- `edge()` does not dedup `successors` — multiple may-panic sites in one block produced `succ=[1,1]` duplicates; fixed with `may_exit_edge` dedup.
- The Rust lowering emits an entire straight-line function body into a single block when no control flow exists — reachability assertions must seed BFS with `g.entry`, not `blocks[0].successors`.

**Things that didn't work:**
- First catch-all-narrowing attempt (prior session) needed `children` not `named_children` because `_` is anonymous — already fixed in Round 7.

### Uncertainty

- `panic_method_calls` coverage of unwrap calls inside macro token trees is nil (token trees don't produce `call_expression` nodes) — documented deferral.
- Whether `error-path` analysis consumers want per-call-site granularity vs block-granular `ErrorEdge`s — current block-granular records match `?`/catch-handler precedent.

### Risks

- Unconditional may-panic edges add noise to `error_path` facts for provably-safe unwraps — accepted over-approximation, suppression path documented.

### Documentation Updates

**Documentation updated:**
- `docs/decisions/error-flow-edges.md` — producer list + evidence
- `docs/planning/capability-extensions.md` — X9 row
- `docs/project-status.md` — two dated entries

### Commits

**Commit messages:**
```
f41a8c4 - feat(rust): record may-panic error edges for unwrap/expect calls (X9) (#362)
691cc2b - feat(rust): record may-panic error edges for assert-family macros (X9) (#363)
```

**Branch:** `main` (both PRs squash-merged; feature branches deleted)
