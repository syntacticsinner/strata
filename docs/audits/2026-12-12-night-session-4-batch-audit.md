# Night session batch audit — batch 4 (2026-12-12)

## Audit metadata

**Audit title:** Night session batch 4 — interprocedural constant summaries (2D/D4 first slice), corpus baseline regression deltas (2H/H4), `reachable_build` bound (AUDIT-STORE-002 resolution)

**Audit type:** Change-level audit

**Audit scale:** Change-level audit

**Auditor:** Devin

**Date:** 2026-12-12

**Scope:** Working-tree changes on `feature/night-session-2026-12-12-c`: `dataflow::interprocedural_summaries` engine + `function_summary` fact family + `dataflow.interprocedural-summaries` pass/CLI arm; `CorpusBaseline::delta_vs` + `EntryRun.baseline_delta` + `corpus run` delta rendering; `FactStore::reachable_build(_page)` SQL traversal replacing the unbounded `cli::buildmodel::reachable_build`.

**Timebox:** Single session

## Context and objectives

**Why this audit?**
Agent-cadence trigger: every 3–5 completed roadmap items within a phase requires a scoped audit. This session completed three bounded increments, one of which resolves a prior audit finding.

**What are we trying to learn?**
- Do the summaries correctly join call-site evidence without overclaiming (poisoning, ambiguity, unresolved accounting)?
- Does the baseline-delta path consume `previous_baseline` as intended and stay comparable across runs with different flag sets?
- Does the SQL-side build traversal preserve the previous semantics while bounding materialization?

**What triggered this audit?**
Cadence rule in `docs/development/agent-cadence.md` (3–5 roadmap items per scoped audit).

## Evidence inspected

**Files and directories:**
- [x] `core/src/dataflow.rs` — `SummaryCell`/`SummaryParam`/`InterproceduralSummary`/`InterproceduralSummarySet`, `interprocedural_summaries`, `const_envs_seeded`/`const_transfer` reuse, `has_summary_evidence`, `summary_label`, `callee_leaf`, `arg_contribution`, `ParamJoin`, `return_summary`; six new unit tests
- [x] `core/src/fact_store.rs` — `Fact::FunctionSummary` variant, `insert_with_variant`/`deserialize_fact` arms, `function_summary_facts_round_trip` test; `reachable_build`/`reachable_build_page` recursive-CTE implementation + traversal/pagination test
- [x] `core/src/passes.rs` — `Precision::InterproceduralFlow`, `dataflow.interprocedural-summaries` registry entry (file scope), relaxed registry test
- [x] `core/src/corpus.rs` — `BaselineDelta`, `CorpusBaseline::delta_vs`, `baseline_delta_subtracts_present_metrics` test
- [x] `cli/src/dataflow.rs` — `interprocedural-summaries` dispatch arm (text/JSON/`--db` fact storage)
- [x] `cli/src/corpus.rs` — `EntryRun.baseline_delta`, delta computation in `run`, `format_baseline_delta`, `run_reports_baseline_deltas_on_second_run` test
- [x] `cli/src/buildmodel.rs` — removal of unbounded `reachable_build`/`edge_endpoints` and stale imports
- [x] `cli/src/main.rs` — `reach --build` now calls `reachable_build_page` directly; corpus-run text output appends `vs-base:` deltas

**Documentation:**
- [x] `docs/audits/findings-index.md` — AUDIT-STORE-002 status updated to resolved
- [x] `docs/planning/near-term-phase-2.md` — D4/H4 scope claims verified against implementation

**Tests:**
- [x] `cargo build --workspace --all-targets` — clean
- [x] `cargo test --workspace` — all green (incl. six new `summaries_*` tests, `function_summary_facts_round_trip`, `baseline_delta_subtracts_present_metrics`, `run_reports_baseline_deltas_on_second_run`, `reachable_build_walks_persisted_edges_both_directions`, `registry_covers_all_dataflow_analyses`)
- [x] `cargo clippy --workspace --all-targets -- -D warnings` — clean
- [x] `cargo fmt --all -- --check` — clean
- [x] Manual smoke: `strata dataflow` on a two-function Rust file — `inc(41)` summarizes param `x = const 41`, returns `const 42`; conflicting call sites (`double(21)`/`double(7)`) poison to `overdefined`; `--db` persists `function_summary` facts queryable by `function` column; `strata corpus run --baselines` twice reports `vs-base:` deltas on the second run

**Coverage limits:**
- Summaries verified on hand-built `FunctionGraph`s and one Rust fixture; only the Rust frontend populates `params`/`qualifier`/`calls`/`returns` today, so other languages contribute no summaries by design.
- Cross-file resolution is explicitly out of scope (file-local scope documented in `assumptions`); corpus-scale behavior unmeasured.
- `reachable_build_page` verified on synthetic `build_edge`/`build_target` facts and the prior Makefile end-to-end path was replaced by the fact_store-level test; the SQL `json_extract` walk was not exercised against a real multi-project store.
- Baseline deltas compare only the seven `CorpusBaseline` fields; newer `EntryMetrics` fields (cache counters, concepts) are not yet part of the baseline schema.

## Findings

### AUDIT-STORE-002 — RESOLVED — `reachable_build` materialized the full edge set with no cap

- **Finding (prior):** `cli::buildmodel::reachable_build` loaded every `build_target` and `build_edge` row via `query_exported` and built complete adjacency maps before BFS.
- **Resolution:** Traversal moved into `FactStore::reachable_build_page` as a SQL `WITH RECURSIVE` CTE over `json_extract(data,'$.from'/'$.to')` — no edge rows materialize in Rust; seed resolution uses the indexed `name` column on `build_target` facts. `strata reach --build` now paginates in SQL like call-graph reach (`depth`/`limit`/`cursor` semantics preserved). The kind-agnostic, variant-blind traversal contract is unchanged (documented on the new method).
- **Verification:** `reachable_build_walks_persisted_edges_both_directions` (fact_store) covers forward/reverse walks, depth bound, name-seeded lookup, unknown-entity empty result, and offset pagination; `cargo test --workspace` green.
- **Residual:** `json_extract` scans `build_edge` rows per recursion level (no endpoint index); acceptable at current fact-store sizes — a generated-column index is the escalation path if corpus baselines show large edge counts.

### AUDIT-DF-001 — Summary return cells can over-claim `Const` when a callee's return depends on an unseeded local that coincidentally matches a parameter name

- **Finding:** `return_summary` seeds the entry environment only with proven-constant parameters; the `x = x` parameter definitions fold absent/overdefined seeds to `Overdefined`. A local variable shadowing a parameter name in a nested scope is not modeled — Rust lowering records `params` by name and `const_transfer` is name-keyed, so a shadowed binding could inherit the seed. Same name-identity limitation as every intraprocedural analysis here, but the interprocedural seed makes it cross-function visible.
- **Affected area:** `core/src/dataflow.rs::return_summary` / `const_envs_seeded`
- **Evidence and locations inspected:** `Definition::value` `DefValue::Var` copy-through in `const_transfer`; no scope/def-site discrimination in `ConstLat` environments.
- **Impact and likelihood:** Impact Low — requires a parameter name shadowed by a same-named local *and* a constant call-site argument; the summary would report `Const` where the true return varies. Rust frontend lowering for shadowing `let` bindings was not exercised in tests.
- **Confidence:** Medium — mechanism is clear from the lattice code; trigger conditions narrow.
- **Type:** Theoretical gap
- **Recommended action:** Open — acceptable for the documented "variable identity by name" assumption; revisit if summaries feed soundness-sensitive consumers. A def-site-aware environment or frontend scope info would close it.

### AUDIT-DF-002 — `interprocedural_summaries` clones every `FunctionGraph` per CLI invocation

- **Finding:** The CLI arm collects `graphs.iter().map(|(g, _)| g.clone())` because the engine takes `&[FunctionGraph]` while the pipeline holds `Vec<(FunctionGraph, Variant)>`. CFG cloning is linear in graph size; fine per file, wasteful on very large files.
- **Affected area:** `cli/src/dataflow.rs` (`interprocedural-summaries` arm)
- **Evidence and locations inspected:** signature `interprocedural_summaries(graphs: &[FunctionGraph])` vs. `(FunctionGraph, Variant)` pairs.
- **Impact and likelihood:** Impact Low — per-file scope bounds the cost; the 4 MiB input budget applies.
- **Confidence:** High — direct code inspection.
- **Type:** Observed inefficiency
- **Recommended action:** Open — candidate fix is an iterator/generic signature (`impl IntoIterator<Item = &FunctionGraph>`) or a variant-agnostic view; not worth churn now.

## Outcome

**Result:** Pass with follow-ups

**Summary:** All three increments verified end-to-end; AUDIT-STORE-002 resolved in-batch by moving build-graph traversal into a bounded SQL recursive CTE. Two low-impact findings recorded open (AUDIT-DF-001 name-shadowing over-claim, AUDIT-DF-002 graph cloning).
