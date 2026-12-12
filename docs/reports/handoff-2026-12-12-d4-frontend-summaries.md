# Handoff — D4 frontend summary evidence (2026-12-12)

## Task Summary

**What was the task?**
Continue the autonomous `work` session on roadmap item 2D/D4: populate `params`, `qualifier`, `Statement::calls` (`CallRecord`s), and `Statement::returns` (`ReturnValue`s) in the CFG lowerings so `core::dataflow::interprocedural_summaries` has evidence beyond Rust, then run the session cadence (verify, audit, PR, handoff).

**What did you accomplish?**
All eight CFG lowerings now emit interprocedural-summary evidence, PR #262 is open, and the scoped batch audit is recorded. Per language:

- **Engine (`core/src/dataflow.rs`):** `ReturnValue.unit` distinguishes bare/unit exits from unsummarizable value exits (fixes a `return_summary` over-claim); new `FunctionGraph::receiver_param` flag maps receiver calls onto a declared first parameter (Go receivers); `interprocedural_summaries` is now generic over `Borrow<FunctionGraph>` so callers can pass `&[&FunctionGraph]` without cloning (AUDIT-DF-002 resolved).
- **Python:** params (+`Var` self-defs so summary seeds survive), `A::m`/`A::m::inner` qualifiers via ancestor walk, returns, calls.
- **Go:** params, `T::M` qualifiers, returns (bare `return` = unit), calls incl. `go`/`defer`; `receiver_param: true` on methods.
- **C/C++:** shared `c::cfg` builder — params, returns (incl. structured ternary/comma/statement-expr operands via `gen_value`), calls; C `qualifier: None`, C++ `ns::`/`Type::` qualifiers via `cpp.rs` scope helpers.
- **JS/TS:** shared `js::cfg` builder — params, class/namespace qualifiers (`K::m`, `outer::h`), returns incl. expression-bodied arrows, calls.
- **Java:** params, `container::name` qualifiers matching `FunctionCalls` entity ids (`Outer::Inner::m`), `return` `ReturnValue`s (also fixed a latent gap where return-operand uses were dropped), calls for `method_invocation`/`object_creation_expression`/`explicit_constructor_invocation`, expression-bodied lambda returns.
- **Audit fix (AUDIT-DF-003):** every use-collecting emit gate in Python/Go/JS now checks `pending_calls` — previously call-only statements could leak records into a later emit or drop them at graph end.

**Status:**
- [x] Complete (PR open; merge is a separate decision)

### What You Inspected

**Files examined:**
- `core/src/dataflow.rs` — `FunctionGraph` fields, `summary_label`/`resolve`/`has_summary_evidence`, `return_summary`, receiver-mapping branch (~2820–3160)
- `frontends/src/{rust,python,go,c,cpp,js,ts,java}/cfg.rs` and `frontends/src/{python,go,java}.rs` — lowering patterns, `param_defs`/`uses_of`/`node_uses`/`collect_calls`/`scope_qualifier`, call-graph entity naming (`container::name`)
- `cli/src/dataflow.rs` — `(FunctionGraph, Variant)` pipeline and the summaries arm
- `docs/audits/2026-12-12-night-session-4-batch-audit.md`, `findings-index.md` — prior findings AUDIT-DF-001/002

**Documentation read:**
- `docs/development/agent-session-types.md`, `agent-kickoff-prompt.md`, `agent-cadence.md` — session procedure
- `docs/planning/near-term-phase-2.md` §D4 — scope and acceptance criteria

**Areas investigated:**
- `pending_calls` → `Statement.calls` attribution: audited every `uses_of`/`node_uses`/`expr_parts` call site and emit gate in the five touched lowerings (found and fixed AUDIT-DF-003)
- Entity/qualifier parity between CFG `summary_label` and `FunctionCalls`/`Symbol::container` ids per language

### What You Changed

**Files created:**
- `docs/audits/2026-12-12-d4-frontend-summaries-audit.md` — change-level batch audit
- `docs/reports/handoff-2026-12-12-d4-frontend-summaries.md` — this handoff

**Files modified:**
- `core/src/dataflow.rs` — `ReturnValue.unit` handling in `return_summary`, `receiver_param` field + receiver-call mapping, `interprocedural_summaries` generic signature
- `core/src/cache.rs`, `core/src/summaries.rs` — minor accompanying changes from the earlier engine-fix commit
- `frontends/src/python/cfg.rs` — params/qualifier/returns/calls + `pending_calls` gate fixes
- `frontends/src/go/cfg.rs` — same + `receiver_param`
- `frontends/src/c/cfg.rs`, `frontends/src/cpp/cfg.rs` — shared-builder params/returns/calls; C++ qualifier plumbing
- `frontends/src/js/cfg.rs`, `frontends/src/ts/cfg.rs` — shared-builder params/qualifier/returns/calls + gate fixes
- `frontends/src/java/cfg.rs` — params/qualifier/returns/calls
- `frontends/src/rust/cfg.rs` — return-recording adjustments for the `unit` distinction
- `cli/src/dataflow.rs` — summaries arm passes `&[&FunctionGraph]` (no clones)
- `docs/project-status.md`, `docs/development/implementation-roadmap.md`, `docs/planning/near-term-phase-2.md`, `docs/audits/findings-index.md` — D4 coverage, AUDIT-DF-002/003 status, stale "Rust-only" claims

**Dependencies added:** None

### What Remains

**Unfinished work:**
- [ ] Merge PR #262 — CI/review decision pending
- [ ] D4 follow-ons per `near-term-phase-2.md`: cross-file/call-graph-aware resolution (today file-local), context sensitivity (D5), richer summary families (effects, taint-style provenance)

**Known issues:**
- AUDIT-DF-001 (open, accepted): `return_summary` name-keyed seeds can over-claim `Const` when a local shadows a parameter name — documented "variable identity by name" limitation
- Java `throw` operand uses/calls are still uncollected (`collect_uses` skips `throw_statement`) — pre-existing gap, noted in the audit
- `pending_calls` correctness relies on the convention that every use-collecting site emits through a gated `emit`; a builder-drop-time debug assertion would harden this (suggested in audit, not implemented)

**Technical debt:**
- Entity-less contexts (lambdas/closures) record `params` with `qualifier: None`; harmless today because `<`-prefixed names are engine-excluded, but a future entity scheme for lambdas would need revisiting
- Java same-name methods in different classes resolve ambiguously → contribute nothing (conservative; call-graph receiver types could disambiguate later)

**Follow-up tasks:**
- [ ] Monitor CI on PR #262 (`gh pr checks 262`)
- [ ] Next roadmap batch per `near-term-phase-2.md` — D2 CFG identity or D5 profiles are the adjacent items; D4's remaining scope is cross-file resolution and richer summary families

### Where to Look

**For the next person working on this:**
- Start here: `docs/planning/near-term-phase-2.md` §D4 (updated notes), `docs/audits/2026-12-12-d4-frontend-summaries-audit.md`
- Key files: `core/src/dataflow.rs` (`interprocedural_summaries` ~3059, `CallRecord`/`ReturnValue` ~329–368, `FunctionGraph` ~430–456), `frontends/src/*/cfg.rs` (`pending_calls`/`call_record`/`collect_calls`/`scope_qualifier` per language)
- Key functions: `summary_label`, `resolve` (exact-then-unique-leaf), `return_summary`, `has_summary_evidence`

**For understanding the context:**
- Background: `docs/development/implementation-roadmap.md` data-flow section, `docs/decisions/` (taint-analysis, interval-analysis)
- Prior work: night-session-4 batch (`interprocedural_summaries` engine) — handoff `docs/reports/handoff-2026-12-12-night-session-4-batch.md`

### Verification Performed

**Tests run:**
```bash
cargo build --workspace
cargo test --workspace        # all green; 377 frontend tests
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

**Results:**
- All tests passed; build, clippy `-D warnings`, and fmt clean
- New per-language tests assert params/qualifier/returns/calls (e.g. `params_qualifier_and_returns_recorded`, `calls_recorded_with_receiver_and_args`, `nested_type_qualifier_and_lambda_params`, Go `params_qualifier_and_receiver_recorded`, C++ `in_class_method_gets_container_qualifier`, JS/TS `summary_evidence_on_typed_graphs`)

**Manual checks:**
- [x] Mechanical emit-gate re-scan across all five touched lowerings (basis of AUDIT-DF-003)
- [x] `git status`/`git diff --stat` before every commit — foreign uncommitted changes (`.devin/*`, `docs/development/agent-*.md`, `docs/repository-map.md`) excluded from all commits

### What You Learned

**Surprises or discoveries:**
- Java `return`/`throw` operand uses were silently dropped by `collect_uses`' statement-kind skip list — the new `gen_return` fixed returns; throws remain
- The `pending_calls` drain pattern is easy to get subtly wrong: every gate that can observe pending calls must name it explicitly (AUDIT-DF-003)

**Things that didn't work:**
- Nothing blocked; the generic `Borrow<FunctionGraph>` signature was the clean fix for AUDIT-DF-002 (vs. iterator signatures that would complicate random-access indexing inside the engine)

**Process improvements:**
- The uses→emit adjacency invariant for `pending_calls` deserves a code comment or debug assertion in `CfgBuilder::drop`/graph finalization — recorded as audit residual

### Uncertainty

**What you couldn't verify:**
- Corpus-scale behavior of `interprocedural-summaries` on non-Rust files — verified on unit fixtures only; resolution is file-local by design so cross-file calls stay unresolved
- Whether any exotic control-flow interleaving still lets `pending_calls` attach to an unintended statement — the gate re-scan covers conditions, not all paths

**Assumptions made:**
- Java constructors/compact constructors sharing the `name`-field entity convention (`K::K`) is the intended call-graph match — consistent with `FunctionCalls` naming but not exercised end-to-end through `strata calls` → summaries
- `explicit_constructor_invocation` (`this(...)`/`super(...)`) callee text (`this`/`super`) will simply stay unresolved — acceptable conservative behavior

**Open questions:**
- Should `throw` operands get the same use/call recording as `return`? (Pre-existing gap; small follow-up if desired.)
- Do lambdas deserve call-graph entities so their summaries resolve? (Currently excluded by the `<`-prefix filter.)

### Risks

**Risks introduced:**
- More `CallRecord`s flow into `interprocedural_summaries` → unresolved/ambiguous counts rise on real files; both are reported, not fatal — Low impact
- Java `object_creation_expression` records constructor calls keyed on the type leaf — same-name constructors across classes go ambiguous → no contribution (conservative) — Low

**Existing risks this affects:**
- AUDIT-DF-001 name-shadowing over-claim now applies to more frontends' seeds — same documented limitation, wider exposure; still Low under name-identity assumption

### Documentation Updates

**Documentation created:**
- `docs/audits/2026-12-12-d4-frontend-summaries-audit.md`
- `docs/reports/handoff-2026-12-12-d4-frontend-summaries.md` (this file)

**Documentation updated:**
- `docs/project-status.md` — D4 coverage bullet, dated log entry, taint `call_context` note ("Rust-only" claims removed)
- `docs/development/implementation-roadmap.md` — summaries bullet (all eight lowerings, AUDIT-DF-002 resolved)
- `docs/planning/near-term-phase-2.md` — limitations + D4 landed notes
- `docs/audits/findings-index.md` — AUDIT-DF-002/003 resolved, sources + counts

**Documentation that needs updating:**
- `docs/repository-map.md` — has unrelated uncommitted agent-permission edits; a future pass should reflect the new per-frontend summary-evidence fields if it documents CFG internals

### Commits

**Commit messages:**
```
86a1ebe - fix(core,frontends): distinguish unit vs unsummarizable returns; python summary evidence
09b47d3 - feat(frontends): record summary evidence in Go CFGs
8bb7660 - feat(frontends): record summary evidence in C and C++ CFGs
8760c9e - feat(frontends): record summary evidence in JS/TS CFGs
2700fc8 - feat(frontends): record summary evidence in Java CFGs
5bb92bd - fix(dataflow): avoid FunctionGraph clones in summaries CLI arm
663ef96 - docs: record D4 frontend summary-evidence coverage
8f0d33d - fix(frontends): drain pending_calls at every use-collecting emit gate
```

**Branch:**
`feature/d4-frontend-summaries` → PR #262 (https://github.com/syntacticsinner/strata/pull/262)
