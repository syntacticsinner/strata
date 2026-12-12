# Orchestration-slices batch audit (2026-12-12)

## Audit metadata

**Audit title:** Session batch — CFG `function_id` (2D/D2), analysis profiles (2D/D5), pass-graph `depends_on`/`pass_order` (2D/D1), corpus baseline schema extension (2H/H4), plus the entity-relativization fix found by this audit

**Audit type:** Change-level audit

**Audit scale:** Change-level audit

**Auditor:** Devin

**Date:** 2026-12-12

**Scope:** Branch `feature/d2-d5-orchestration` commits `b2b34e9`..`acb145a` plus the follow-up relativization fix: `FunctionGraph::function_id` + `assign_function_id` across all eight CFG lowerings and `InterproceduralSummary::entity` propagation; `core::profiles` + `strata analyze --profile`; `AnalysisPass::depends_on` + `core::passes::pass_order`/`PassGraphError`; `CorpusBaseline`/`BaselineDelta` cache/concept fields; docs updates.

**Timebox:** Single session

## Context and objectives

**Why this audit?**
Agent-cadence trigger: every 3–5 completed roadmap items within a phase requires a scoped audit. This session completed four bounded increments (D2, D5, D1, H4).

**What are we trying to learn?**
- Does the stamped `function_id` produce entity ids that actually join with `entities`/`call_edge` fact families (path form, qualifiers, deferred contexts)?
- Do the new contract fields (`depends_on`, profile selection, baseline metrics) stay honest — no overclaimed edges, no silent profile drift, backward-compatible payloads?

**What triggered this audit?**
Cadence rule in `docs/development/agent-cadence.md` (3–5 roadmap items per scoped audit).

## Evidence inspected

**Files and directories:**
- [x] `core/src/dataflow.rs` — `FunctionGraph::function_id` field + serde attributes, `assign_function_id` (`'<'`-prefix deferred-context guard, qualifier-or-name entity), `InterproceduralSummary::entity`, `summary_label`, `interprocedural_summaries` entity propagation, `assign_function_id_stamps_entity_and_skips_deferred`/`summaries_carry_function_id_as_entity` tests
- [x] `frontends/src/{rust,python,go,c,cpp,js,ts,java}/cfg.rs` — `assign_function_id(file.path())` call sites and per-frontend `function_id_records_canonical_entity` tests; deferred-context naming (`<closure@…>`/`<lambda@…>`/`<func_literal@…>`)
- [x] `core/src/fact_store.rs` — `function_summary` payload serialize (`entity` key) / deserialize (`value["entity"].as_str()` → `None` when absent) arms, round-trip test
- [x] `core/src/profiles.rs` — five profiles, `EDITOR_ANALYSES` subset, `dataflow_analyses()` selection, parse/name/info tests
- [x] `core/src/passes.rs` — `depends_on` field, `concepts → entities` edge rationale, `pass_order`/`order_passes` Kahn sort, `PassGraphError`, four new tests
- [x] `core/src/corpus.rs` — `CorpusBaseline`/`BaselineDelta` new optional fields, `delta_vs` wiring, extended delta test
- [x] `cli/src/corpus.rs` — baseline population from `EntryMetrics` (`cache_*` always `Some`, `concept_*` gated on `--with-concepts`), `format_baseline_delta` new pushes
- [x] `cli/src/analyze.rs` — profile plumbing (`analysis-profile=` provenance), `run_dataflow` per-file `DataflowOptions`, `rel_base` for callgraph relativization
- [x] `cli/src/dataflow.rs` — `DataflowOptions::{profile,entity_base}`, post-lowering `function_id` relativization, summaries JSON/fact arms
- [x] `cli/src/main.rs` — `--profile` parsing (unknown → usage), `passes` text `deps=` column
- [x] `cli/tests/integration.rs` — `analyze_profile_editor_limits_dataflow_analyses`, `analyze_dataflow_function_ids_are_repo_relative`

**Documentation:**
- [x] `docs/decisions/analysis-orchestration.md` §1/§2 annotations, `docs/planning/near-term-phase-2.md` D1/D2/D5/H4 notes, `docs/planning/integration-contracts.md` §11 contract list + current-state paragraph, roadmap/status dated entries

**Tests:**
- [x] `cargo build --workspace` — clean
- [x] `cargo test --workspace` — all green (incl. eight frontend `function_id` tests, core `assign_function_id`/`summaries_carry_function_id_as_entity`, four `pass_order` tests, extended corpus delta test, two new CLI integration tests)
- [x] `cargo clippy --workspace --all-targets -- -D warnings` — clean
- [x] `cargo fmt --all -- --check` — clean
- [x] Manual: `strata passes` text shows `deps=` column; `--json` payloads carry `depends_on`

**Coverage limits:**
- `function_id` correctness verified per-frontend on fixture snippets; no corpus-scale `interprocedural-summaries` run across all eight languages.
- `pass_order` exercised on the real registry plus synthetic unknown/cycle cases; no scheduler consumes it yet (by design).
- Entity relativization verified for the `strata analyze` path (canonicalized root) and reasoned for direct `strata dataflow` (current-directory base); absolute paths outside the base intentionally pass through unchanged.
- Corpus baseline delta verified on the C fixture; the new `concept_*` fields were populated in code review but the `--with-concepts` + `--baselines` combination was not run end-to-end.

## Findings

### AUDIT-DF-004 — RESOLVED — `function_summary.entity` embedded unrelativized lowering paths, breaking cross-family entity joins

- **Finding:** `assign_function_id` stamps `function:{file.path()}::{entity}` where `file.path()` is the path verbatim as passed to the frontend parse. `strata analyze --with-dataflow` lowers `file.absolute_path`, so stored `function_summary` payloads and `--json` output carried absolute-path entity ids — while `entities` facts are repo-relative and `call_edge` endpoints are relativized at store time (`relativize_entity_id` against the canonicalized analyze root, `cli/src/analyze.rs` `run_callgraph`). The documented goal — "the stable identity call-graph endpoints and `entities` facts share" — did not hold: the ids could not join, and fact stores were not portable across machines (the same class of leak AUDIT-BUILD-008 fixed for build facts).
- **Affected area:** `cli/src/dataflow.rs`, `cli/src/analyze.rs`, `core/src/dataflow.rs` (`InterproceduralSummary::entity`)
- **Evidence and locations inspected:** `run_dataflow` passes `file.absolute_path.display()` into `cli::dataflow::run`; `run_callgraph` relativizes against `root.canonicalize()`; `relativize_entity_id` semantics in `core/src/entity.rs`.
- **Impact and likelihood:** Impact Medium — the headline D2 deliverable (stable, joinable identity) silently failed its purpose on the primary `strata analyze` path; direct `strata dataflow` runs with relative paths were unaffected. Likelihood Certain for analyze runs.
- **Confidence:** High — directly traced path flow; confirmed by the new regression test failing before the fix (absolute id) and passing after.
- **Type:** Observed defect
- **Recommended action:** Resolved in-batch — `DataflowOptions::entity_base` added; `cli::dataflow::run` relativizes every graph's `function_id` against `entity_base` (analyze passes the canonicalized root, matching `run_callgraph`) or the current directory for direct runs, covering cache hits and fresh lowerings alike. Regression test `analyze_dataflow_function_ids_are_repo_relative` asserts stored entities start with `function:src/lib.rs::`.

### AUDIT-DF-005 — OPEN — `assign_function_id`'s `'<'`-prefix guard couples identity to frontend deferred-context naming

- **Finding:** `FunctionGraph::assign_function_id` treats any graph whose `name` is empty or starts with `'<'` as entity-less. Today all eight lowerings name deferred contexts `<closure@…>`/`<lambda@…>`/`<func_literal@…>`, so the heuristic is correct — but it is a naming convention, not a structural flag. A future callable legitimately named `<…>` would silently lose its entity id, and a deferred context named otherwise would pick up a spurious one.
- **Affected area:** `core/src/dataflow.rs` (`assign_function_id`), `frontends/src/*/cfg.rs` (deferred-context naming)
- **Evidence and locations inspected:** all eight lowerings' deferred-context `format!("<kind@{}:{}>")` sites; `assign_function_id` guard and its unit test.
- **Impact and likelihood:** Impact Low — wrong identity only affects summary `entity` labels and any future consumers; no current mis-stamp. Likelihood Low — requires a naming-convention violation.
- **Confidence:** Medium — convention verified across all current producers; future-producer risk is inferred.
- **Type:** Risk (latent)
- **Recommended action:** Cheap hardening, not required now: an explicit `entity: Option<String>`/`is_deferred` marker set at graph construction would remove the string heuristic; alternatively document the `<kind@…>` contract next to `assign_function_id` (the doc comment already names the current forms).

### Verified — no finding

- **Serde/payload compatibility:** `FunctionGraph::function_id` and `InterproceduralSummary::entity` carry `#[serde(default, skip_serializing_if = "Option::is_none")]`; cached CFGs and pre-D2 `function_summary` payloads (missing `entity` → `None` via `value["entity"].as_str()`) still deserialize. `CorpusBaseline`/`BaselineDelta` new fields are optional — older baseline JSON parses and yields `None` deltas.
- **`depends_on` honesty:** the only edge is `concepts → entities`, matching the existing `producer=entities` invalidation coupling, the declared `inputs` ("entities pass output"), and `strata analyze`'s run order. Passes that re-derive inputs in-process (callgraph seeds, diff snapshots, versions/deps tree walks, dataflow lowerings) correctly declare no edges — `depends_on` records consumed pass *outputs*, not shared inputs.
- **`pass_order`:** deterministic Kahn sort (registry-order ties); unknown dependency names and cycles (including self-edges) surface as `PassGraphError` contract errors; covered by four unit tests including synthetic cycle/unknown cases.
- **Profiles:** `EDITOR_ANALYSES` membership is test-guarded against `ANALYSES`; non-editor profiles intentionally select the full set until expensive passes differentiate them (documented); unknown `--profile` values exit via usage; `analysis-profile=<name>` provenance is recorded on dataflow facts.
- **Corpus baseline semantics:** `cache_hits`/`cache_misses` are always `Some` (0 when no cache ran — an accurate measurement, matching `EntryMetrics`' non-optional counters); `concept_*` fields stay `None` without `--with-concepts`, preserving the absent-means-unmeasured convention; `format_baseline_delta` renders all new metrics.
- **Docs accuracy:** near-term D1/D2/D5/H4 annotations, the orchestration decision's landed-slice notes, and the integration-contracts field list match the implemented behavior (checked each claim against code).

## Outcome

**Result:** Pass with follow-ups

**Summary:** Four roadmap increments verified; one real defect found and fixed in-batch (AUDIT-DF-004 — entity-id relativization) with a regression test, and one latent convention-coupling risk recorded (AUDIT-DF-005, open/low). The D2 stable-identity deliverable now produces repo-relative entity ids that join with `entities`/`call_edge` facts on the `strata analyze` path.
