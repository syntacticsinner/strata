# Handoff — 2026-12-12 — D2/F2 vocabulary batch + AUDIT-DF-005/DF-006 fixes

## Task Summary

**What was the task?**
Autonomous `kickoff` session (type `work`, effort `night`, no focus) on the
Strata repo — continue the roadmap loop from the merged PR #265
(interprocedural constant propagation + predicate v2).

**What did you accomplish?**
Two completed rounds on `feature/d2-f2-vocabulary` (6 commits, all verified):

- Round 1: AUDIT-DF-005 fix (structural `FunctionGraph::deferred` marker
  across all 8 CFG lowerings), F2 predicate vocabulary v3 (`All`/`Not`
  combinators + `stage_name_contains` op), D2 doc slice (positional
  `(block, stmt, def)` identity guarantee), and the due change-level audit
  (`docs/audits/2026-12-12-d4-consumer-v3-batch-audit.md`).
- Round 2: AUDIT-DF-006 fix — the audit's reproduced defect where
  `constant_propagation_interprocedural` seeded wrapped call RHS
  (`y = -f()` → `Const(5)` instead of `-5`). New structural
  `Definition::rhs_is_call` flag set per-lowering only for bare-call RHS;
  consumer gates on it. Verified end-to-end.
- Docs pass: findings-index summary statistics reconciled (was 37
  recorded vs 40 actual rows).

**Status:**
- [x] Complete (stopped on context exhaustion after 2 rounds; PR opened
  at the batch boundary)

## What You Inspected

**Files examined:**
- `core/src/dataflow.rs` — `Definition` struct, `constant_propagation_interprocedural` (~3369), `const_transfer_seeded`, `summary_scope`, test module
- `frontends/src/{rust,python,go,java,c,js}/cfg.rs` — `fn def` helpers, every `rhs_value` assignment site, `collect_calls` node kinds per language
- `frontends/src/{cpp,ts}/cfg.rs` — confirmed they reuse `c::cfg`/`js::cfg` (no separate edits needed)
- `cli/src/dataflow.rs` — interprocedural arm (~901), `Fact::ConstantPropagation` storage
- `docs/audits/findings-index.md`, `docs/audits/2026-12-12-d4-consumer-v3-batch-audit.md`, `docs/decisions/analysis-orchestration.md`, `docs/planning/near-term-phase-2.md`

**Documentation read:**
- `docs/development/agent-session-types.md`, `agent-kickoff-prompt.md`, `agent-cadence.md` (session procedure)
- `docs/development/handoff-template.md` (this document)

## What You Changed

**Files created:**
- `docs/audits/2026-12-12-d4-consumer-v3-batch-audit.md` — change-level audit of PR #265 + Round-1 commits; recorded AUDIT-DF-006
- `docs/reports/handoff-2026-12-12-d2-f2-vocabulary-df006.md` — this handoff

**Files modified:**
- `core/src/dataflow.rs` — `FunctionGraph::deferred` flag + `summary_scope`/`assign_function_id` eligibility (DF-005); `Definition::rhs_is_call` field; consumer gate; `All`/`Not`/`stage_name_contains` predicate ops are in `concepts.rs`/`concept_file.rs`; tests
- `core/src/concepts.rs`, `core/src/concept_file.rs` — predicate vocabulary v3 (`PREDICATE_VOCABULARY_VERSION = 3`)
- `core/src/cache.rs`, `core/src/summaries.rs` — test literal updates for the new field
- `frontends/src/{rust,python,go,java,c,js}/cfg.rs` — `deferred` marker at graph construction; `is_bare_call` helper + `rhs_is_call` set at each RHS assignment site (let/assign/spec/declaration-init/ternary-or-if arm leaves)
- `cli/` — unchanged this batch (wiring landed in PR #265)
- `docs/architecture/concepts.md` — v3 predicate catalog
- `docs/decisions/analysis-orchestration.md`, `docs/planning/near-term-phase-2.md` — landed-note annotations for DF-005/DF-006 + positional identity
- `docs/audits/findings-index.md` — DF-005/DF-006 → Resolved; summary stats reconciled to 40 rows

## What Remains

**Unfinished work (next batch to select):**
- [ ] F2 remaining vocabulary — data-flow evidence predicates, definition-level scope conditioning, concept discovery (see `docs/planning/near-term-phase-2.md` F2 section)
- [ ] D2 remaining increments — scoped variable identity (the big one; would also resolve AUDIT-DF-001 properly), result source ranges, unsupported-construct diagnostics
- [ ] AUDIT-DF-001 (Open, Low/Theoretical) — name-shadowing over-claim in summary return cells; blocked on scoped variable identity (D2)
- [ ] Open findings: AUDIT-PERF-001 (#57), AUDIT-ARCH-001, AUDIT-SEC-001 (in progress, #42); F1/F3 in progress

**Known issues:**
- `rhs_is_call` is set only at RHS-value sites; walrus bindings (`:=`), for-loop iterables, match bindings intentionally stay unset (conservative — no seed). If a future consumer needs call-result facts there, extend the flag sites deliberately.
- JS `new_expression` records no `CallRecord`, so `x = new F()` is unflagged (conservative).
- Java `explicit_constructor_invocation` is a call kind but can never be an assignment RHS — included in `is_bare_call`'s sibling set only via `method_invocation`/`object_creation_expression`.

**Technical debt:**
- Variable identity remains name-keyed across all analyses (documented assumption in every frontend's CFG assumptions) — AUDIT-DF-001 and several latent gaps trace to this; D2 scoped identity is the real fix.

## Where to Look

**For the next person working on this:**
- Start here: `core/src/dataflow.rs` `Definition` (~line 300) and `constant_propagation_interprocedural` (~line 3379)
- Key files: `frontends/src/*/cfg.rs` `is_bare_call` + `rhs_value` sites; `docs/audits/findings-index.md` for open findings
- Key functions: `is_bare_call` (per-frontend), `rhs_value`, `const_transfer_seeded`, `summary_scope`, `assign_function_id`
- Related decisions: `docs/decisions/analysis-orchestration.md` §2–3

**For understanding the context:**
- Background: `docs/planning/near-term-phase-2.md` (D2/D4/F2 slices), `docs/project-status.md`
- Prior audit: `docs/audits/2026-12-12-d4-consumer-v3-batch-audit.md`
- Prior handoff: `docs/reports/handoff-2026-12-12-d4-consumer-f2-predicate.md`

## Verification Performed

**Tests run:**
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p strata-core iprop   # 5 interprocedural tests incl. new regression
cargo test -p strata-frontends    # 385 tests
```

**Results:**
- fmt clean, clippy `-D warnings` clean, full workspace suite green (0 failures)

**Manual checks:**
- [x] Live repro `/tmp/df6-repro` (`fn f() -> i64 { 5 }`, `g` with `x = f() as u64 as i64`, `y = -f()`, `z = f()?`; `h` with `let w = f()`, `let v = (f())`): after fix, `g` produces zero `constant_propagation` facts; `h`'s `w`/`v` uses report `Const(5)` — bare and parenthesized calls still seed, wrapped calls do not

## What You Learned

**Surprises or discoveries:**
- The consumer's "calls inside larger expressions are not attributed" doc claim was aspirational, not implemented — the positional `(1 call, 1 def)` heuristic could not see RHS shape (AUDIT-DF-006).
- Findings-index summary stats had drifted 3 rows behind the table (SEC/PERF/ARCH issue-tracked findings never counted); reconciled to literal recounts.

**Things that didn't work:**
- Nothing blocked; the `rhs_is_call` approach needed per-language call-kind tables (`call_expression`/`call`/`method_invocation`+`object_creation_expression`) and per-language transparent wrappers (parens everywhere; TS `as`/`satisfies`/`!`/instantiation in JS/TS only).

## Uncertainty

**What you couldn't verify:**
- Whether every exotic RHS shape across all 8 grammars is covered — `is_bare_call` is conservative by construction (unknown wrappers → `false` → no seed), so misses degrade to `Overdefined`, never wrong constants.
- C++ `new_expression` and Java `explicit_constructor_invocation` edge cases in non-RHS positions — unreachable as assignment RHS.

**Assumptions made:**
- TS value-transparent wrappers (`as T`, `x!`, `f<T>`) preserve the call result, so unwrapping them for `rhs_is_call` is sound (types are erased at runtime).

## Risks

**Risks introduced:**
- New `Definition` field is `#[serde(default, skip_serializing_if)]`; `ContentCache` keys include crate version so stale cached graphs cannot resurface — low risk.
- Frontends that fail to set `rhs_is_call` at a genuine bare-call site lose interprocedural seeds (conservative direction only).

## Documentation Updates

**Documentation created:**
- `docs/audits/2026-12-12-d4-consumer-v3-batch-audit.md`
- `docs/reports/handoff-2026-12-12-d2-f2-vocabulary-df006.md` (this file)

**Documentation updated:**
- `docs/audits/findings-index.md` — DF-005/DF-006 resolved; stats reconciled
- `docs/audits/2026-12-12-d4-consumer-v3-batch-audit.md` — DF-006 marked RESOLVED with fix description
- `docs/decisions/analysis-orchestration.md`, `docs/planning/near-term-phase-2.md` — landed-note annotations
- `docs/architecture/concepts.md` — predicate vocabulary v3 catalog

## Commits

**Commit messages:**
```
6f9b540 fix(core,frontends): structural deferred marker for CFG entity identity (AUDIT-DF-005)
e2cc8dc feat(core): predicate vocabulary v3 — all/not combinators, stage_name_contains (2F/F2)
9537a98 docs(core,decisions): document CFG positional identity guarantee (2D/D2)
364d1a9 docs(audits): change-level audit of D4 consumer + predicate v2/v3 batch
91c6c7c fix(dataflow): gate interprocedural const-prop seeds on bare-call RHS
69df0b2 docs(audits): reconcile findings-index summary statistics
<handoff commit> docs(reports): session handoff — D2/F2 vocabulary + DF-005/DF-006
```

**Branch:** `feature/d2-f2-vocabulary` (PR opened against `main`)
