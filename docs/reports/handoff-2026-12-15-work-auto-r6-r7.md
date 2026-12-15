# Work-Auto Handoff — Rounds 6–7: X9 Error-Edge Producers + X12 Match Catch-All Narrowing

## Task Summary

**What was the task?**
Autonomous `work large` kickoff session on the Strata repo, continuing the multi-round capability-extension loop (X9 error-flow edges, X12 enum/variant-state tracking).

**What did you accomplish?**
Two rounds merged to `main`:

- **Round 6 — X9 producer expansion** (PR #359, `154da3b`): `FunctionGraph::error_edges` is now populated beyond Rust `?`→exit. Python try-body→handler, Java try-body→catch and try-body→finally(exception), JS/TS try-exit→catch, and C/C++ try-region→catch-entry edges are tagged at emission (handler entries only execute via exception, so the edges are unambiguously error flow; no `successors` change). Rust diverging macros `panic!`/`todo!`/`unimplemented!`/`unreachable!` edge to the exit block as error edges and kill the path; conditional `panic!` under `cfg` records nothing. Go unchanged (value-based error idiom needs a non-CFG mechanism). `CACHE_FORMAT_VERSION` 7→8. `error-flow-edges` decision → Accepted.
- **Round 7 — X12 `match` catch-all narrowing** (PR #360, `5d234d7`): catch-all/binding `match` arms (`_`, `x`, `mut`/`ref`/`&` wrappers via `catch_all_pattern`) record a `variant_refinements` complement pin (`Some`↔`None`, `Ok`↔`Err`) when the *preceding* arms exclude exactly one variant — an unguarded payload-total pin excludes its variant; guarded pins, refutable payloads (`Some(5)`), or-patterns, unresolved paths/consts (`pattern_may_match_variant`), and earlier catch-alls disqualify. `match x { Some(v) => .., _ => x.unwrap() }` now yields `none_use` facts. No schema or cache bump (reuses `variant_refinements`).

**Status:**
- [x] Complete — both rounds verified, PR'd, CI-green, squash-merged; stopped at a clean round boundary.

### What You Inspected

**Files examined:**
- `frontends/src/rust/cfg.rs` — `gen_match` arm loop, `variant_complement`, `variant_pattern_total`, `pattern_variant`, `let_negative_refinement`, `MatchArm`/`catch_all_pattern`/`pattern_may_match_variant`/`match_catch_all_refinement` (new, ~line 3160+)
- `frontends/src/{python,java,js,c,cpp}/cfg.rs` — try/catch lowering and `FunctionGraph` literals for Round 6 edge tagging
- `core/src/cache.rs` — `CACHE_FORMAT_VERSION` bump to `"8"`
- `docs/decisions/{error-flow-edges,variant-pattern-narrowing}.md`, `docs/decisions/README.md`, `docs/planning/capability-extensions.md`, `docs/project-status.md` — doc updates
- `tree-sitter-rust-0.24.2/src/node-types.json` — confirmed `_` wildcard is an *anonymous* node (`named: false`); `match_arm.pattern` is always a `match_pattern` wrapper

**Documentation read:**
- `docs/development/agent-session-types.md`, `agent-kickoff-prompt.md`, prior handoff `handoff-2026-12-15-work-auto-r3-r5.md`

### What You Changed

**Files created:** none (docs/reports handoff is the only new file this round)

**Files modified (Round 6, PR #359):**
- `frontends/src/python/cfg.rs`, `java/cfg.rs`, `js/cfg.rs`, `c/cfg.rs`, `cpp/cfg.rs` — `error_edges` plumbing + `edge_error`/`error_edge` helpers + tags on catch-handler edges + per-frontend tests
- `frontends/src/rust/cfg.rs` — `diverging_macro` predicate + `diverging_macro_exit` helper + call sites in `gen_seq`/`gen_expr` + tests
- `core/src/cache.rs` — `CACHE_FORMAT_VERSION` 7→8
- `docs/decisions/error-flow-edges.md` (→ Accepted + amendment), `docs/decisions/README.md`, `docs/planning/capability-extensions.md` (X9 row), `docs/project-status.md`

**Files modified (Round 7, PR #360):**
- `frontends/src/rust/cfg.rs` — `gen_match` restructure (`MatchArm` precompute, `children` instead of `named_children` for pattern extraction), `MatchArm`/`catch_all_pattern`/`pattern_may_match_variant`/`match_catch_all_refinement`, test `match_catch_all_records_complement_refinements`
- `docs/decisions/variant-pattern-narrowing.md` (follow-on section + scope), `docs/planning/capability-extensions.md` (X12 row), `docs/project-status.md`

### Resume State

**Current position:**
- Active task/increment: none — Round 7 merged; loop continues next kickoff
- Exact next action: select Round 8 batch per `work` effort table
- Todo/done state: Rounds 6–7 done; handoff written

**Durable state already written:**
- [x] `docs/project-status.md` updated through Round 7
- [x] Decision records amended (`error-flow-edges` Accepted; `variant-pattern-narrowing` follow-on)
- [x] Capability rows updated (X9, X12 in `capability-extensions.md`)
- [x] This handoff

**Compression safety:**
- [x] Current task checkpointed at a merged-PR boundary
- [x] No in-progress task spans compression
- [x] Next agent should reread `docs/planning/capability-extensions.md` X9/X10/X12 rows + `docs/decisions/` before selecting

### What Remains

**Unfinished work (Round 8+ candidates, roughly by size):**
- [ ] X12 remainder: non-catch-all fallthrough arms (e.g. `Some(_) | None` or-pattern unions as *excluded* sets), payload bindings (`Some(v)`'s `v` contents), non-identifier scrutinees (place expressions), user enums (needs import/symbol evidence per AUDIT-FE-001), TS-union extraction, interprocedural return summaries
- [ ] X9 remainder: `unwrap`/`expect` conditional panics, uncaught-propagation exits, Go error-idiom recognition (explicitly non-CFG mechanism), error-only uses/taint consumers
- [ ] X10 remainder: `while`-induction/trip-count beyond `for`-range inductions
- [ ] G-series `strata-result/1` breadth, roadmap 4.4 sandboxing continuation

**Known issues:** none new.

**Technical debt:**
- `error_edges`/`variant_refinements` annotations can drift from `successors` if a lowering records an edge it didn't emit — mitigated by recording at emission sites; no validator yet (noted in decision record).

### Where to Look

**For the next person working on this:**
- Start here: `docs/planning/capability-extensions.md` rows X9/X10/X12 (remaining-work columns are current)
- Key files: `frontends/src/rust/cfg.rs` (`gen_match` ~line 1618, helpers ~line 3050–3300), `core/src/dataflow.rs` (`variant_envs`, `ErrorEdge`), per-frontend `cfg.rs` `gen_try`/throw sites
- Related decisions: `docs/decisions/error-flow-edges.md`, `error-path-analysis.md`, `variant-pattern-narrowing.md`, `result-err-analysis.md`, `option-state-analysis.md`

### Verification Performed

**Tests run:**
```bash
cargo test --workspace        # all green (437 frontend tests incl. 8 new this session)
cargo clippy --workspace --all-targets -- -D warnings   # clean
cargo fmt --all -- --check   # clean
```

**Results:** all tests passed; CI green on PRs #359 and #360 (build/test/clippy/fmt, cargo deny, conventional title, unused deps).

### What You Learned

**Surprises or discoveries:**
- tree-sitter-rust `_` wildcard is an *anonymous* node — `named_children` silently drops it; `MatchArm::new` must use `children` (pattern precedes the `if` token so first non-guard child is the pattern).
- Java catch params record as *defs* not uses in handler blocks — assert on defs when testing catch-handler facts.

**Things that didn't work:**
- Initial catch-all refinement attempt left placeholder code mid-edit (compile error); rewrote the block cleanly with a file-scope `MatchArm` struct.

### Uncertainty

- `pattern_may_match_variant` whitelist may miss exotic pattern kinds (defaults to disqualify = conservative, may under-record rather than over-record).
- Mixed-enum ill-typed code (e.g. `Ok` arm on `Option` scrutinee) inherits the codebase's documented spelling-based approximation — consistent with existing pins.

### Risks

- Catch-all pins rely on arm ordering; the lowering already over-approximates arm reachability (every arm gets an edge from scrutinee), so pins are per-block-entry approximations consistent with existing refinement semantics.

### Documentation Updates

**Documentation updated:**
- `docs/decisions/error-flow-edges.md` — Status → Accepted, producer-coverage amendment, evidence
- `docs/decisions/README.md` — index row status/summary
- `docs/decisions/variant-pattern-narrowing.md` — catch-all follow-on section, scope update
- `docs/planning/capability-extensions.md` — X9 + X12 rows
- `docs/project-status.md` — two dated entries

### Commits

**Commit messages:**
```
154da3b - feat(frontends): tag catch-handler and diverging-macro error edges (X9) (#359)
5d234d7 - feat(rust): pin complement variant on match catch-all arms (X12) (#360)
```

**Branch:** `main` (both PRs squash-merged; feature branches deleted)
