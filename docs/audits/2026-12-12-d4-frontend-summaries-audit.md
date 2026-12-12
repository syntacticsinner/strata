# D4 frontend-summaries batch audit (2026-12-12)

## Audit metadata

**Audit title:** D4 frontend summary-evidence batch — `params`/`qualifier`/`CallRecord`/`ReturnValue` population across the seven non-Rust CFG lowerings plus the AUDIT-DF-002 clone fix

**Audit type:** Change-level audit

**Audit scale:** Change-level audit

**Auditor:** Devin

**Date:** 2026-12-12

**Scope:** Branch `feature/d4-frontend-summaries` commits `86a1ebe`..`663ef96`: engine `ReturnValue.unit` distinction and `interprocedural_summaries` `Borrow<FunctionGraph>` generic; Python, Go, C/C++, JS/TS, and Java CFG summary-evidence population (`pending_calls` → `Statement.calls`, `ReturnValue`s, `params`, `qualifier`, Go `receiver_param`); docs updates.

**Timebox:** Single session

## Context and objectives

**Why this audit?**
Agent-cadence trigger: the session completed a multi-frontend roadmap increment (2D/D4 frontend coverage) plus a prior-finding resolution (AUDIT-DF-002), exceeding the 3–5 item batch threshold.

**What are we trying to learn?**
- Does `pending_calls` reach `Statement.calls` on every path that computes uses, or can call records be dropped or misattached?
- Do recorded params/qualifiers/callees line up with call-graph entity naming so `interprocedural_summaries` resolution actually fires?
- Did the engine signature change preserve semantics for existing callers?

**What triggered this audit?**
Cadence rule in `docs/development/agent-cadence.md`.

## Evidence inspected

**Files and directories:**
- [x] `core/src/dataflow.rs` — `ReturnValue.unit` semantics in `return_summary`, `receiver_param` receiver-mapping branch, `interprocedural_summaries` generic signature and all `graphs[...]` indexing sites
- [x] `frontends/src/python/cfg.rs`, `go/cfg.rs`, `js/cfg.rs` (shared by `ts/cfg.rs`), `c/cfg.rs` (shared by `cpp/cfg.rs`), `java/cfg.rs` — `pending_calls` field/drain, every `uses_of`/`node_uses`/`expr_parts` call site and its emit gate, `param_defs`/`param_parts`/`pattern_parts`, `call_record`/`collect_calls` helpers, `scope_qualifier` implementations
- [x] `frontends/src/java.rs` — `is_type_decl`/`type_decl_name`/`container_of` reuse for qualifier parity with `FunctionCalls` entity ids; `collect_java_calls` scope rules mirrored in `collect_java_call_records`
- [x] `cli/src/dataflow.rs` — summaries arm now passes `&[&FunctionGraph]`
- [x] `docs/audits/findings-index.md` — AUDIT-DF-002 marked resolved

**Tests:**
- [x] `cargo test --workspace` — all green (377 frontend tests incl. new per-language summary-evidence tests; core summary tests unchanged and passing under the generic signature)
- [x] `cargo clippy --workspace --all-targets -- -D warnings` — clean
- [x] `cargo fmt --all -- --check` — clean
- [x] Mechanical re-scan: every `if ...is_empty()` emit gate in the five touched lowerings checked for a `pending_calls` disjunct within its condition

**Coverage limits:**
- Call-record correctness verified structurally (callee text, receiver summary, arg alignment) and via unit tests on representative snippets; no corpus-scale run of `strata dataflow --analysis interprocedural-summaries` on non-Rust files.
- `pending_calls` attribution was audited by inspection of uses→emit adjacency, not by exhaustive path enumeration; the re-scan covers gate conditions but not exotic control-flow interleavings.

## Findings

### AUDIT-DF-003 — RESOLVED — `pending_calls` emit gates missing in Python/Go/JS lowerings could drop or misattach call records

- **Finding:** `uses_of`/`node_uses`/`expr_parts` collect `CallRecord`s into `pending_calls`, drained by `emit`. Several emit gates checked only `uses`/`expr_uses`/`defs` emptiness, so a statement contributing *only* calls (or whose uses vecs were empty) skipped the emit — leaving `pending_calls` to leak into the next emitted statement (misattribution) or be dropped when the graph ended (lost evidence). Concrete sites: Python `gen_class` header and class-body gates, return-type annotation, decorated-definition, lambda parameter/body, walrus annotation, `for`-target, and class-superclass gates; Go type-switch alias-target gate; JS arrow-parameter and nested-function-declaration gates.
- **Affected area:** `frontends/src/{python,go,js}/cfg.rs`
- **Evidence and locations inspected:** mechanical scan of every `is_empty()` emit gate against preceding use-collection calls; `param_parts`/`decorator_uses`/`lhs_parts` confirmed to route through `uses_of`.
- **Impact and likelihood:** Impact Low-Medium — most real call sites also produce identifier uses so the emit fired anyway; the loss window was call-only expressions (e.g. `(lambda: f())()`-shaped callees, annotation calls with no name uses) and end-of-graph tails. Certainty High for the mechanism; trigger frequency Low.
- **Confidence:** High
- **Type:** Observed defect (latent)
- **Recommended action:** Resolved in-batch — `pending_calls` added to every use-collecting emit gate in the three files; C/Java sites audited and already covered or defs-only. Follow-up hardening idea (not required): a debug assertion that `pending_calls` is empty at builder drop would catch future regressions.

### Verified — no finding

- **Engine generic:** `interprocedural_summaries<G: Borrow<FunctionGraph>>` preserves `&[FunctionGraph]` callers (tests pass unchanged) and lets the CLI pass `&[&FunctionGraph]` — AUDIT-DF-002 resolved with no clone.
- **Java `throw` operand uses** remain uncollected (`collect_uses` skips `throw_statement`) — pre-existing gap unchanged by this batch; calls inside throw operands are likewise unrecorded. Not a regression; noted for completeness.
- **Java `return` operand uses** are now collected (previously dropped by the same skip) — incidental fix, tests green.
- **Qualifier parity:** Java `scope_qualifier` reuses `is_type_decl`/`type_decl_name` from `java.rs`, matching `FunctionCalls` `container::name` ids including nested types (`Outer::Inner::m`); Go `T::M`, C++ `ns::`/`W::`, JS/TS class/namespace scopes, Python `A::m`/`A::m::inner` all follow the same `summary_label` contract. C records `None` (free functions only).
- **Receiver mapping:** Java instance calls record `method=true` + `receiver=expr_summary(object)`; `receiver_param` stays `false` (Java `this` is implicit, not a declared param) — positional arg alignment is correct. `this`/`super` receivers summarize to `None` → `Overdefined`, conservative.
- **Entity-less contexts:** lambdas/closures record `params` but `qualifier=None` where the call graph has no entity; `<lambda@…>`/`<paramN>` names are excluded by the engine's `<`-prefix filter, so they cannot be resolved as callees or pollute leaf maps.
- **Nested scopes:** `collect_*_call_records` in each lowering skips nested function-like/type bodies, mirroring `collect_uses` scope rules — inner calls stay in their own graphs.

## Outcome

**Result:** Pass with follow-ups

**Summary:** All eight CFG lowerings now emit summary evidence; one latent defect class (missed `pending_calls` gates) found and fixed in-batch as AUDIT-DF-003; AUDIT-DF-002 resolved via the `Borrow` generic. Residual notes: Java throw-operand uses/calls uncollected (pre-existing), and the uses→emit adjacency invariant for `pending_calls` is maintained by convention — a drop-time debug assertion is a cheap future guard.
