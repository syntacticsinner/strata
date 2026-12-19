# Decision Records

This directory contains architectural decision records for Strata. Decisions record the context, alternatives, and trade-offs for significant architectural choices.

## Decision record format

Each decision record should contain:

### Title and status
- **Title:** Concise description of the decision
- **Status:** Accepted, Proposed, Rejected, Superseded, or Deprecated

### Date
- **Date:** When the decision was made

### Context and forces
- **Context:** Background and motivation for the decision
- **Forces:** Constraints, requirements, or pressures influencing the decision

### Decision
- **Decision:** What was decided

### Alternatives considered
- **Alternative 1:** Description — pros/cons
- **Alternative 2:** Description — pros/cons

### Consequences and trade-offs
- **Positive consequences:** Benefits of this decision
- **Negative consequences:** Drawbacks or costs
- **Trade-offs:** What was given up

### Evidence or research links
- **Research:** Links to research notes that informed this decision
- **Evidence:** Links to code, experiments, or external sources

### Assumptions and conditions
- **Assumptions:** What assumptions this decision depends on
- **Conditions:** What conditions would justify revisiting this decision

## Decision index

| Decision | Status | Date | Topic |
|----------|--------|------|-------|
| [`core-platform-language.md`](core-platform-language.md) | Accepted | 2026-12-06 | Use Rust for the core platform |
| [`no-universal-ir.md`](no-universal-ir.md) | Accepted | 2026-12-06 | Use multiple representations instead of a universal IR |
| [`canonical-semantic-model.md`](canonical-semantic-model.md) | Accepted | 2026-12-06 | Canonical language semantic model schema in `core` |
| [`variant-dimension.md`](variant-dimension.md) | Accepted | 2026-12-06 | Variant/configuration dimension for the fact store |
| [`evidence-first.md`](evidence-first.md) | Proposed | 2026-12-06 | Make evidence, provenance, and uncertainty first-class |
| [`branching-strategy.md`](branching-strategy.md) | Accepted | 2026-12-06 | Branching strategy and git workflow |
| [`project-type.md`](project-type.md) | Accepted | 2026-12-06 | Project type and Cargo workspace layout |
| [`sample-project.md`](sample-project.md) | Accepted | 2026-12-06 | Sample project for the Phase 1 vertical slice |
| [`per-project-config-file.md`](per-project-config-file.md) | Accepted | 2026-12-06 | Per-project `strata.toml` configuration file |
| [`python-variant-agnostic.md`](python-variant-agnostic.md) | Accepted | 2026-12-07 | Python facts remain agnostically variant-tagged |
| [`nested-strata-config.md`](nested-strata-config.md) | Accepted | 2026-12-07 | Per-directory nested `strata.toml` configs |
| [`concept-definition-files.md`](concept-definition-files.md) | Accepted | 2026-12-08 | Versioned TOML concept definition files |
| [`entity-identity.md`](entity-identity.md) | Accepted | 2026-12-06 | Snapshot-local entity keys now, durable UIDs later |
| [`provenance-evidence-envelope.md`](provenance-evidence-envelope.md) | Proposed | 2026-12-09 | Adopt the implemented provenance/evidence envelope as the fact contract |
| [`references-and-external-symbols.md`](references-and-external-symbols.md) | Proposed | 2026-12-09 | Reference fact family and `external:` symbol identity |
| [`canonical-build-model.md`](canonical-build-model.md) | Proposed | 2026-12-09 | Canonical `BuildProject` layer above the per-system parsers |
| [`next-frontend-depth.md`](next-frontend-depth.md) | Proposed | 2026-12-09 | C/C++ depth next; JS/TS ecosystem work folds into build-model/config |
| [`compile-command-variants.md`](compile-command-variants.md) | Accepted | 2026-12-09 | `strata dataflow` evaluates C/C++ `#if` conditions against compile_commands.json `-D`/`-U` defines |
| [`corpus-manifest.md`](corpus-manifest.md) | Accepted | 2026-12-09 | Corpus manifest format (`corpus/manifest.toml`) and pilot selection (nine enabled, three disabled) |
| [`plugin-payload-catalog.md`](plugin-payload-catalog.md) | Proposed | 2026-12-09 | Plugin payload catalog, trust taxonomy, and plugin-fact provenance |
| [`structured-query-results.md`](structured-query-results.md) | Accepted | 2026-12-09 | `strata-result/1` envelope, `strata-error/1` errors, `--format` CLI surface |
| [`analysis-orchestration.md`](analysis-orchestration.md) | Proposed | 2026-12-09 | In-process pass scheduler contract; first interprocedural value summaries |
| [`diagnostics-model.md`](diagnostics-model.md) | Proposed | 2026-12-09 | Diagnostic payload v2: rule IDs, evidence refs, coverage/known-unknowns |
| [`product-direction.md`](product-direction.md) | Accepted | 2026-12-09 | Wedge sequence, read-only-now/write-later boundary, temporal-identity posture, surface order |
| [`storage-normalization.md`](storage-normalization.md) | Proposed | 2026-12-09 | JSON facts canonical; normalized columns per measured query pattern |
| [`branch-guards.md`](branch-guards.md) | Accepted | 2026-12-10 | `BranchGuard` edge annotations enable value-dependent CFG pruning (`branch-pruning` analysis) |
| [`interval-analysis.md`](interval-analysis.md) | Accepted | 2026-12-10 | Integer-interval abstract interpretation (`interval-analysis`) feeds `interval_bound` facts and interval-guided branch pruning |
| [`taint-analysis.md`](taint-analysis.md) | Accepted | 2026-12-10 | Documented-subset taint: unmodeled `DefValue::None` definitions as sources flowing to recorded uses (`tainted_use` facts) |
| [`fact-entity-id-relativization.md`](fact-entity-id-relativization.md) | Proposed | 2026-12-11 | Fact-store entity ids stored analysis-root-relative via `relativize_entity_id` at write time (verification-audit F1 fix) |
| [`tsconfig-package-extends.md`](tsconfig-package-extends.md) | Proposed | 2026-12-12 | tsconfig `extends` package specifiers resolve via bounded `node_modules` lookup |
| [`null-analysis.md`](null-analysis.md) | Accepted | 2026-12-12 | Definitely-null must-analysis over CFG null literals (`null_use` facts; first 2D/D6 item-4 slice) |
| [`keyset-cursor-tokens.md`](keyset-cursor-tokens.md) | Accepted | 2026-12-12 | Opaque `sk:`/`rk:` keyset cursor tokens for `search`/`reach` pagination, stable under inserts |
| [`effect-analysis.md`](effect-analysis.md) | Accepted | 2026-12-12 | Vocabulary-based I/O/allocation/lock effect summaries with file-local propagation (`function_effects` facts; first 2D/D6 item-5 slice) |
| [`uninitialized-use-analysis.md`](uninitialized-use-analysis.md) | Accepted | 2026-12-12 | CFG-generic definite-assignment analysis over `reaching_definitions` (`uninitialized_use` facts; capability X1 first slice) |
| [`finding-baselines.md`](finding-baselines.md) | Accepted | 2026-12-12 | Position-independent `FindingKey` identity + multiset baseline diff; `strata findings` list/record/baseline modes with nonzero-exit CI gate (capability X3 first slice) |
| [`sarif-export.md`](sarif-export.md) | Accepted | 2026-12-12 | SARIF 2.1.0 log emitter over finding + diagnostic facts via `strata findings --sarif`; fact-type/`diagnostic.<kind>` ruleIds, `FindingKey` partial fingerprints (capability X4 first slice) |
| [`external-finding-ingestion.md`](external-finding-ingestion.md) | Accepted | 2026-12-12 | rustc `--error-format=json` + ruff `--output-format=json` + eslint `-f json` → `diagnostic` facts via `strata ingest <tool>`; per-tool certainty authority (compiler `Certain`, linters `Likely`), per-input replace-on-rerun (capability X5) |
| [`model-consistency-oracles.md`](model-consistency-oracles.md) | Accepted | 2026-12-12 | Store-internal consistency checks (`entity_file_anchor`/`call_edge_file_anchor`/`build_edge_endpoint`) emitting `strata-oracles` diagnostics via `strata oracles [--store]` (capability X7 first slice) |
| [`variant-differential-findings.md`](variant-differential-findings.md) | Accepted | 2026-12-12 | Per-variant finding grouping via `FactStore::query_by_type_with_variants` + `core::findings::variant_diff`; `strata findings --variant-diff` reports config-conditional findings (capability X6 first slice) |
| [`finding-explanation-surfaces.md`](finding-explanation-surfaces.md) | Accepted | 2026-12-12 | `strata explain` provenance/derivation endpoint, `strata explain-debt` per-family provenance coverage, `strata clusters` taint root-cause grouping (capabilities X27/X35/X29 first slices) |
| [`finding-derivation-links.md`](finding-derivation-links.md) | Accepted | 2026-12-12 | Canonical `fact:{type}:{key}` `derived_from` link scheme (`core::explain::fact_ref`/`positional_ref`), oracle + dataflow premise producers, count-based `resolve_links` (capability X27 remainder) |
| [`dead-code-entry-points.md`](dead-code-entry-points.md) | Accepted | 2026-12-12 | Dead-code entry-point model: `main` + test-attributed roots, `call_edge`+`call_candidate` over-approximate reachability, `strata-dead-code` diagnostics at `Likely` certainty (capability X2 first slice) |
| [`workaround-comment-facts.md`](workaround-comment-facts.md) | Accepted | 2026-12-12 | `comment` fact family from `SemanticFile.comments` with symbol entity attribution; query-side `core::workarounds` marker taxonomy + `strata workarounds` command (capability X18 first slice) |
| [`finding-suppressions.md`](finding-suppressions.md) | Accepted | 2026-12-13 | `[[suppress]]` strata.toml rules (finding/kind/entity/until/note) as a view-layer filter over `strata findings` list + gate modes; facts never deleted, `--record` stays suppression-agnostic (capability X28 first slice) |
| [`evidence-bundles.md`](evidence-bundles.md) | Accepted | 2026-12-13 | `strata-bundle/1` budgeted entity evidence export reusing `strata export` row shape; `FactQuery` caller/callee endpoint filters; per-section limit/total/truncated budgets (capability X40 first slice) |
| [`planted-bug-eval.md`](planted-bug-eval.md) | Accepted | 2026-12-13 | `strata eval <expect.toml>` scores planted-bug expectations through the real `dataflow::run` pipeline into per-file temp stores; `contains` substring matching over fact payloads; `--min-recall` CI gate; misses document coverage gaps (capability X36 first slice) |
| [`inter-analyzer-agreement.md`](inter-analyzer-agreement.md) | Accepted | 2026-12-13 | `strata disagree <db>` positional `(file, row)` agreement between Strata-produced and ingested (`rustc`/`ruff`/`eslint`) `diagnostic` facts; per-side matched totals + only-lists; semantic matching deferred (capability X39 first slice) |
| [`dead-code-lowering.md`](dead-code-lowering.md) | Accepted | 2026-12-13 | Dead fallthrough lowers into unreachable orphan blocks (all frontends) + `prune_unreachable_edges` strips fictitious out-edges; `unreachable_block` facts carry `variables`; `dead_stores`/`unused_variables` scope to reachable blocks — closes the post-`return` dead-code gap the planted-bug eval measured |
| [`maybe-null-analysis.md`](maybe-null-analysis.md) | Accepted | 2026-12-14 | Maybe-null may-analysis over CFG null-ish literals reporting the join cases `null-analysis` discards (`null_use` facts under `analysis="maybe-null-analysis"`, disjoint by construction); `ConstValue::Undefined` distinguishes JS/TS `undefined` from `null` (capability X11 first slice) |
| [`error-flow-edges.md`](error-flow-edges.md) | Accepted | 2026-12-14 | `FunctionGraph::error_edges` parallel annotation (mirroring `BranchGuard`) records CFG edges taken on the error path; producers: Rust `?`/diverging macros → exit block, Python/Java/JS+TS/C+C++ catch-handler edges (capability X9) |
| [`loop-induction-bounds.md`](loop-induction-bounds.md) | Proposed | 2026-12-14 | `FunctionGraph::inductions` parallel annotation records canonical `for i in a..b` range-loop bounds (`Expr` summaries, inclusive flag); Rust lowering is the first producer; interval/trip-count consumer deferred (capability X10 first slice) |
| [`induction-bounds-analysis.md`](induction-bounds-analysis.md) | Proposed | 2026-12-14 | `induction-bounds` analysis refines induction-variable intervals at in-body uses via `LoopInduction::region` block ids + `interval_envs`; reports `interval_bound` facts under `analysis="induction-bounds"` (capability X10 consumer slice) |
| [`error-path-analysis.md`](error-path-analysis.md) | Proposed | 2026-12-14 | `error-path` analysis classifies each `FunctionGraph::error_edges` entry by reachability (`reaches_exit`, `error_only_blocks`), skipping annotations inconsistent with `successors`; persists `error_path` facts under `analysis="error-path"` (capability X9 consumer slice) |
| [`plugin-env-and-rlimits.md`](plugin-env-and-rlimits.md) | Accepted | 2026-12-15 | Scrubbed plugin environment (base vars + manifest `env` passthrough + `STRATA_PLUGIN` markers) and POSIX rlimits (CPU/NOFILE/CORE) for trusted-local plugin execution (roadmap 4.4) |
| [`option-state-analysis.md`](option-state-analysis.md) | Accepted | 2026-12-15 | `DefValue::Variant`/`Expr::Variant` representation + Rust `None`/`Some(_)` lowering; `option-none-analysis` must + `maybe-option-none-analysis` may analyses over CFG variant state reporting `none_use` facts (capability X12 first slice; implemented same day, schema v5) |
| [`result-err-analysis.md`](result-err-analysis.md) | Accepted | 2026-12-15 | `Ok`/`Err`/`Result::*` lowering + `result-err-analysis`/`maybe-result-err-analysis` over the predicate-parameterized variant-state machinery reporting `err_use` facts (capability X12 `Result` slice; `CACHE_FORMAT_VERSION` 6) |
| [`variant-pattern-narrowing.md`](variant-pattern-narrowing.md) | Accepted | 2026-12-15 | `FunctionGraph::variant_refinements` block-entry annotations + Rust `match`/`if let`/`while let` lowering pin scrutinee variants inside arm/body blocks, consumed by `variant_envs` (capability X12 narrowing slice; `CACHE_FORMAT_VERSION` 7) |
| [`uncaught-propagation-exits.md`](uncaught-propagation-exits.md) | Accepted | 2026-12-17 | `FunctionGraph::propagation_exits` block set marks uncaught `raise`/`throw`/`?`-exit points; `error_path_analysis::reaches_exit` tests propagation exits in the error-only region instead of any sink — closes the AUDIT-DF-010 `except: return` residual (capability X9 follow-on; `CACHE_FORMAT_VERSION` 9) |
| [`symbol-visibility.md`](symbol-visibility.md) | Accepted | 2026-12-19 | `Symbol::visibility` canonical vocabulary (`public`/`protected`/`package`/`restricted`/`private`) + `symbol_visibility` facts; per-language extraction across all eight frontends; `deadcode` treats `public`/`protected` as entry-point roots (capability X19 first slice; `SEMANTIC_SCHEMA_VERSION` 7, `CACHE_FORMAT_VERSION` 13) |
| [`attribute-level-suppressions.md`](attribute-level-suppressions.md) | Accepted | 2026-12-19 | `suppresses_finding` matcher over `symbol_attribute` facts; `deadcode.unreachable-function` honors Rust `allow`/`expect` lints and Java `@SuppressWarnings("unused")` — source-level counterpart of `[[suppress]]` (capability X18 slice) |
| [`concept-evidence-layers.md`](concept-evidence-layers.md) | Proposed | 2026-12-19 | Classifications as evidence: `EntityProfile::classifications` channel + predicate vocabulary v5 `concept_verdict` op + topologically ordered layered classification pass, so larger patterns compose smaller concept verdicts |

## Creating a decision record

1. **Check for existing decisions:** Search this directory for similar decisions
2. **Use the format:** Follow the format above
3. **Be specific:** Describe the decision clearly, not the general problem
4. **List alternatives:** Show that options were considered
5. **Document trade-offs:** Be honest about drawbacks
6. **Link to research:** If research informed the decision, link to it
7. **Mark the status:** Clearly indicate whether the decision is accepted, proposed, etc.

## Decision statuses

- **Accepted:** The decision has been made and is being followed
- **Proposed:** The decision is being considered but not yet accepted
- **Rejected:** The decision was considered and rejected
- **Superseded:** The decision was accepted but has been replaced by a new decision
- **Deprecated:** The decision is no longer relevant (e.g., due to external changes)

## Revisiting decisions

When a decision needs to be revisited:

1. **Create a new decision record** for the new decision
2. **Mark the old decision** as Superseded or Deprecated
3. **Link the decisions** to each other
4. **Explain why** the decision is being revisited

## Retroactive decisions

Do not retroactively claim that an undocumented choice was formally accepted. If a decision was made without a record:

1. Create a decision record with the current status
2. Clearly note that this is being documented after the fact
3. Include the actual date the decision was made (if known) or note that it's unknown

## Evidence basis

Decision records are based on the technical blueprint and subsequent implementation. Statuses distinguish accepted direction from proposals that remain unimplemented.

## Last updated

2026-12-19
