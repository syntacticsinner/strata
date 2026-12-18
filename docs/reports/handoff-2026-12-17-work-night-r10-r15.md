# Handoff — Work Session (night effort), Rounds 10–16

## Task Summary

**What was the task?**
Autonomous `work` session at `night` effort continuing the capability-extension loop (X9 error-flow / X12 variant-state slices), starting from the Round 10 cadence audit trigger.

**What did you accomplish?**
- Round 10: scoped batch audit of PRs #353–#363 → `docs/audits/2026-12-17-prs353-363-batch-audit.md` with three new findings (AUDIT-DF-010, AUDIT-FE-002, AUDIT-FE-003); findings index + audit history updated.
- Round 11: fixed all three findings with regression tests (enum import aliases, Rust match catch-all unit-variant exclusion, `reaches_exit` catch-handler semantics).
- Round 11/12: resolved AUDIT-DF-010 by design + implementation — new `propagation_exits` annotation and `reaches_exit` redefinition ("propagates uncaught"), plus decision record `docs/decisions/uncaught-propagation-exits.md`.
- Round 13: X9 variant-state suppression of provably-safe panic edges — `ErrorEdge::panic_calls` provenance + consumer-side suppression in `error_path_analysis`.
- Round 14: X9 panic-method edges inside macro token trees — `println!("{}", x.unwrap())` now records `PanicCall`s (with receiver provenance) via token-tree scanning; the `macro_invocation` lowering arm now invokes the panic-method hook.
- Round 15: X12 same-variant or-pattern pinning — `pattern_variant` resolves `or_pattern` when all alternatives agree (`Some(a) | Some(b)` → `Some`); `variant_pattern_total` treats all-total or-patterns as payload-total for catch-all exclusion.
- Round 16: post–Round-10 commits audit (`docs/audits/2026-12-17-post-r10-commits-audit.md`) — one finding AUDIT-DF-011 (token-tree scan missed chained receivers → possible unsound suppression), fixed same-round in `5cc0aa6`.

**Status:**
- [x] Complete — all committed to `main`; loop continues next kickoff

## What You Inspected

**Files examined:**
- `core/src/dataflow.rs` — `error_path_analysis`, `variant_envs`/`NullFlow`, `ErrorEdge`, variant predicates (`is_option_none`/`is_result_err` + new `is_option_some`/`is_result_ok`)
- `frontends/src/rust/cfg.rs` — `panic_method_edges`/`may_exit_edge`/`panic_method_calls`/`panic_call_info`, variant-narrowing helpers, `try_split`, `diverging_macro_exit`
- `frontends/src/python.rs`, `frontends/src/rust/cfg.rs` (match arms) — AUDIT-FE-002/FE-003 fix sites
- `docs/decisions/error-path-analysis.md`, `docs/decisions/uncaught-propagation-exits.md`, `docs/planning/capability-extensions.md`
- `docs/audits/2026-12-17-prs353-363-batch-audit.md`, `docs/audits/findings-index.md`

**Documentation read:**
- `docs/development/agent-session-types.md`, `agent-kickoff-prompt.md`, `agent-cadence.md` — session procedure (prior thread)
- `docs/development/handoff-template.md` — this document

**Areas investigated:**
- X9 error-edge producer/consumer split across Rust/Python/Java/JS/C/C++/Go frontends
- X12 variant-state must/may envs and pattern refinements (suppression substrate)

## What You Changed

**Files created:**
- `docs/audits/2026-12-17-prs353-363-batch-audit.md` — Round 10 batch audit report
- `docs/decisions/uncaught-propagation-exits.md` — decision record for `propagation_exits` semantics

**Files modified:**
- `core/src/dataflow.rs` — `FunctionGraph::propagation_exits`; `ErrorEdge::panic_calls` + `PanicCall`; `is_option_some`/`is_result_ok`; grouped `error_path_analysis` with panic-edge suppression; tests
- `core/src/cache.rs` — `CACHE_FORMAT_VERSION` 9 → 10 (annotation format changed twice this session)
- `frontends/src/rust/cfg.rs` — propagation-exit marking at `?`/diverging exits; `panic_method_edges` records per-call `PanicCall`s (incl. macro token trees via `panic_token_calls`/`panic_calls_in_token_tree`); `may_exit_edge` downgrades panic-only records when mixed with assert producers; `panic_call_info`; regression tests
- `frontends/src/python.rs` + `frontends/src/python/cfg.rs` — AUDIT-FE-002 enum-alias fix; `raise` propagation exits; return does not mark
- `frontends/src/{c,js,java,go}/cfg.rs` (+ `go/cfg.rs` literal) — `panic_calls: None` on `ErrorEdge` literals; propagation-exit producers per language
- `docs/audits/findings-index.md` — FE-002/FE-003 resolved, DF-010 resolved-by-design, audit-history row
- `docs/decisions/{README,error-path-analysis}.md`, `docs/planning/capability-extensions.md` — X9 row + decision cross-links

**Dependencies added:** none

**Configuration changes:** none

## Resume State

**Current position:**
- Active task/increment: none — Round 16 committed; loop continues next kickoff
- Exact next action: select Round 17 batch per `work` effort table
- Todo/done state: Rounds 10–16 done; X9 remainder, X10 while-induction, X12 remainder, `strata-result/1` breadth, roadmap 4.4 sandboxing open

**Durable state already written:**
- [x] Roadmap/status docs updated through Round 13 (`capability-extensions.md` X9 row current)
- [x] Session notes/handoff updated (this file)
- [x] Deferrals/blockers recorded (X9 remainder column in capability-extensions)

**Compression safety:**
- [x] Current task is checkpointed at a verifiable boundary (all work committed)
- [x] No in-progress task is expected to span context compression
- [x] Next agent should reread `docs/planning/capability-extensions.md` X9/X10/X12 rows before selecting

## What Remains

**Unfinished work:**
- [ ] X9 remainder: Go value-based error idiom (`if err != nil` — explicitly non-CFG, needs value-flow), error-only uses/taint consumers
- [ ] X10 remainder: `while`-style induction + trip-count beyond `for`-range inductions
- [ ] X12 remainder: non-catch-all fallthrough arms beyond same-variant or-patterns (landed), payload bindings, non-identifier scrutinees, user enums (needs AUDIT-FE-001 import evidence), TS-union extraction, interprocedural return summaries
- [ ] `strata-result/1` breadth; roadmap 4.4 sandboxing

**Known issues:**
- Panic-edge suppression cannot see defs earlier in the same block — conservative (reports rather than suppresses); sound but misses straight-line `let x = Some(..); x.unwrap()` cases
- `propagation_exits` + `reaches_exit` approximate `finally` propagation

**Technical debt:**
- `ErrorEdge` grouping in `error_path_analysis` dedups by `(from,to)`; producers emitting duplicate `(from,to)` records with different provenance rely on the all-records rule — keep producers honest

**Follow-up tasks:**
- [ ] Round 12+ cadence audit due after ~3–5 more landed items (last: Round 10 covered #353–#363; #364 + this session's 11 commits are unaudited)
- [ ] Consider statement-level variant envs if same-block suppression proves valuable

## Where to Look

**For the next person working on this:**
- Start here: `docs/planning/capability-extensions.md` rows X9/X10/X12 (remaining-work columns current as of 2026-12-17)
- Key files: `core/src/dataflow.rs` (`error_path_analysis` ~line 3340, `variant_envs` ~line 4210, `ErrorEdge`/`PanicCall` ~line 520), `frontends/src/rust/cfg.rs` (`panic_method_edges` ~line 643, `panic_token_calls`/`panic_calls_in_token_tree`/`panic_call_info` ~line 3390)
- Key functions/modules: `error_path_analysis`, `variant_envs`, `panic_method_calls`, `panic_call_info`, `may_exit_edge`, `try_split`
- Related decisions: `docs/decisions/uncaught-propagation-exits.md`, `docs/decisions/error-path-analysis.md`, `docs/decisions/error-flow-edges.md`

**For understanding the context:**
- Background: `docs/audits/2026-12-17-prs353-363-batch-audit.md` (finding rationale)
- Architecture: `docs/architecture/` dataflow/representations docs
- Prior work: PRs #353–#364; commits `ee1ffd5`…`0d70e55`

## Verification Performed

**Tests run:**
```bash
cargo build --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
cargo run -q -p strata-cli -- dataflow /tmp/strata-x9/suppress.rs --analysis error-path
cargo run -q -p strata-cli -- dataflow /tmp/strata-x9/suppress2.rs --analysis error-path
cargo run -q -p strata-cli -- dataflow /tmp/strata-x9/macro.rs --analysis error-path
cargo test -p strata-frontends panic
```

**Results:**
- Build succeeded; all workspace tests pass; clippy `-D warnings` clean; fmt clean
- Live verification: `Some`/`Ok`-arm `unwrap` and `None`-arm `unwrap_err` suppressed; `None`-arm `unwrap`, `?`-mixed blocks, redefined receivers, and unproven receivers still report; `println!("{:?}", x.unwrap())` inside a proven-`Some` arm suppressed while unproven `g` reports

**Manual checks:**
- [x] Suppression is sound-conservative: mixed-producer groups and non-identifier receivers never suppress
- [x] Serde compatibility: `panic_calls`/`propagation_exits` are `#[serde(default)]`; `CACHE_FORMAT_VERSION` bumped to `"10"`

## What You Learned

**Surprises or discoveries:**
- Block-entry-granular variant envs cannot prove same-block defs — the first live test (`let y = Some(3); y.unwrap()` in one block) still reported; match/`if let` arm refinements are the cases that actually suppress
- `may_exit_edge`'s successor-dedup hid record multiplicity: panic-method calls needed per-call provenance, which required downgrading panic-only records when assert/`?` producers share the `(from,to)` edge

**Things that didn't work:**
- First suppression draft used a lazy closure over `variant_envs` results — borrow/lifetime friction; replaced with eager computation gated on `needs_envs` (only when a panic-only group exists)

**Process improvements:**
- None beyond existing cadence

## Uncertainty

**What you couldn't verify:**
- Whether other frontends' `error_edges` producers can ever emit panic-method-style edges needing `panic_calls` (currently only Rust populates it; others pass `None` — correct but unexercised)
- Suppression behavior on very large CFGs (4 extra must-fixpoints per function when panic-only groups exist — bounded, untested at scale)

**Assumptions made:**
- Rust receiver identifier text matches CFG variable names (`x.unwrap()` → `"x"`) — verified on fixtures, not exhaustively
- `unwrap`/`expect` safe-variant set {`Option::Some`, `Result::Ok`} and `unwrap_err`/`expect_err` {`Option::None`, `Result::Err`} — matches std semantics; other enums' same-named methods are spelling-based false-positive/negative sources (documented pattern in this codebase)

**Open questions:**
- Should suppressed edges be surfaced as facts (e.g. `panic_edge_suppressed`) for auditability, or is silence correct? Currently silent.

## Risks

**Risks introduced:**
- Over-suppression if a producer mislabels a non-panic edge `panic_calls: Some` — mitigated by the all-records rule + `panic_calls: None` defaults everywhere else; low likelihood, medium impact
- `error_path_analysis` result ordering changed (BTreeMap group order vs source order) — deterministic; consumers keying on order could notice (none known)

**Existing risks this affects:**
- X9 error-path facts are now strictly fewer for Rust panic-method edges — findings relying on may-panic over-approximation see reduced counts (intended)

## Documentation Updates

**Documentation created:**
- `docs/audits/2026-12-17-prs353-363-batch-audit.md`
- `docs/decisions/uncaught-propagation-exits.md`

**Documentation updated:**
- `docs/audits/findings-index.md` — three findings resolved
- `docs/decisions/{README,error-path-analysis}.md` — cross-links
- `docs/planning/capability-extensions.md` — X9 row: suppression landed, block-entry limitation + remaining items noted; Last updated → 2026-12-17

**Documentation that needs updating:**
- `docs/decisions/error-path-analysis.md` — could note the suppression slice + `panic_calls` provenance (currently describes pre-suppression behavior)

## Commits

**Commit messages:**
```
ebaa6f7 - docs(audit): post-Round-10 commits audit — AUDIT-DF-011 chained receivers
5cc0aa6 - fix(rust): record chained-receiver panic calls in macro token trees (AUDIT-DF-011)
c107ea3 - feat(rust): pin same-variant or-patterns in match narrowing (X12)
01e362a - feat(rust): record panic-method edges inside macro token trees (X9)
39046f4 - docs(reports): work-night handoff — rounds 10-13 X9 error-flow slices
0d70e55 - feat(dataflow): suppress panic edges proven safe by variant state (X9)
292e146 - feat(dataflow): propagation-exit annotations for uncaught error exits (X9)
497466e - fix(dataflow): restrict error-path reaches_exit to the error-only region (AUDIT-DF-010)
a039fb0 - fix(rust): count unit-variant arms in match catch-all exclusion (AUDIT-FE-003)
a59f7c0 - fix(python): admit aliased enum-base imports (AUDIT-FE-002)
ee1ffd5 - docs(audit): PRs #353-#363 batch audit — X12 variant-state + X9 error-edge arcs
```

**Branch:** `main` (work lands directly per session convention)
