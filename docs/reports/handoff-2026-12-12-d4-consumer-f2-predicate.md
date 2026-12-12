# Handoff — 2026-12-12 — D4 consumer + F2 predicate v2

## Task Summary

**What was the task?**
Autonomous `work` session, effort `large` (no focus), per `docs/development/agent-session-types.md` → `agent-kickoff-prompt.md` with cadence in `agent-cadence.md`. Continue the Phase 2 analysis-orchestration roadmap (2D/D-series, 2F/F-series, 2H/H-series) on fresh branches off main.

**What did you accomplish?**
One round on branch `feature/d2-interprocedural-consumer` (PR #265, open, not merged):

1. `bff2519 feat(core,cli): interprocedural constant propagation under deep/corpus profiles (2D/D4)` — new `constant_propagation_interprocedural` dataflow consumer. Seeds `value: None` defs paired with exactly one call + one such def per statement from resolved callees' `Const` return cells; seeds key by `(block, stmt, def)` position (not `DefId`) because lowerings clone `Definition`s across branch leaves. `strata analyze --with-dataflow --profile deep|corpus` selects the mode via an `interprocedural mode` provenance assumption; all other profiles/direct runs stay intraprocedural. Includes `graph_indices` helper, extracted summary-resolution helpers in `core/src/dataflow.rs`, and integration test `analyze_deep_profile_seeds_interprocedural_constants`.
2. `09644fc feat(core,cli): variant_contains concept predicate (2F/F2)` — `EntityProfile::variant` field populated in `cli/src/concepts.rs` `build_profiles` via `entity_variants`-style lookup keyed by entity id; `Predicate::VariantContains(String)` in `core/src/concepts.rs`; `variant_contains` op in `core/src/concept_file.rs`; `PREDICATE_VOCABULARY_VERSION` bumped 1→2; `case_profile` `variant` field in `core/src/concept_suite.rs`; tests in all three crates. Docs updated (concepts.md catalog, near-term F2 note, roadmap, project-status).

**Status:** Partially complete — round boundary reached and PR opened; session stopped on context exhaustion after 2 completed increments (large-effort chunk).

### What You Inspected

- `docs/development/agent-session-types.md`, `agent-kickoff-prompt.md`, `agent-cadence.md`, `implementation-roadmap.md`, `near-term-phase-2.md`
- `docs/decisions/analysis-orchestration.md` (Proposed) — D1–D6 driver
- `core/src/dataflow.rs`, `cli/src/dataflow.rs`, `cli/src/analyze.rs`, `cli/src/concepts.rs`, `cli/src/concept_file.rs`, `core/src/{concepts,concept_file,concept_suite}.rs`
- `cli/src/concepts.rs::entity_variants` — per-entity `Variant` maps; entity id schemes match between `build_profiles` and `symbol_entity_id` dedup

### What You Changed

See commits above (12 files, +638/−60 across the branch). Key new symbols: `constant_propagation_interprocedural`, `const_transfer_seeded`, `graph_indices`, `Predicate::VariantContains`, `EntityProfile::variant`.

### What Remains

**Next batch to select (per cadence order):**

- [ ] **AUDIT-DF-005 hardening** — `'<'`-prefix deferred-context guard in `assign_function_id` (`cli/src/dataflow.rs`); cheap fix, still Open/Low in findings index.
- [ ] **Remaining F2 vocabulary items** — type/effect predicates, data-flow evidence predicates, definition-level scope conditioning, concept discovery (see `near-term-phase-2.md` F2; vocabulary is now v2).
- [ ] **D2 remaining increments** — per `decisions/analysis-orchestration.md` §3 and `implementation-roadmap.md` dated log.
- [ ] **Change-level audit** — cadence trigger: audit every 3–5 completed items. This session completed 2 roadmap increments; an audit is due within the next 1–3 items. Candidate scope: the two commits on PR #265 (interprocedural const-prop consumer + predicate v2). Record a deferral in the next handoff if it slips again.

**Known issues:**
- `docs/audits/findings-index.md` summary stats are stale — table actually has 36 finding rows (29 resolved / 2 open / 2 in-progress / 3 N/A) vs recorded 31 total. Left conservative per prior instruction; reconcile in a future docs pass.

**Follow-up:**
- [ ] Merge PR #265 when CI green and reviewed.
- [ ] Rebase/branch next batch off updated main after merge.

### Where to Look

- Start here: `docs/decisions/analysis-orchestration.md` §3 (consumer roadmap), `docs/planning/near-term-phase-2.md` F2/D2 sections
- Key files: `core/src/dataflow.rs` (consumer + seeded transfer), `cli/src/dataflow.rs` (profile-gated analysis arm), `core/src/concepts.rs` + `cli/src/concepts.rs` (predicate + variant evidence), `cli/tests/integration.rs` (deep-profile e2e)
- Related: `docs/audits/findings-index.md` (AUDIT-DF-005), PR #265

### Verification Performed

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

All PASS (full workspace green incl. new tests). No manual checks needed — changes are library/CLI internals covered by tests.

### What You Learned

- Lowerings clone `Definition`s into multiple branch leaves, so `DefId`-keyed seeds are ambiguous — positional `(block, stmt, def)` seeds are required for correct propagation (noted in commit message).
- `entity_variants(ctx)` and `symbol_entity_id` share the same canonical entity-id scheme, so variant evidence attaches cleanly to `EntityProfile`s.
- Vocabulary versioning (`PREDICATE_VOCABULARY_VERSION`) makes predicate additions cheap; old definition files remain valid.
