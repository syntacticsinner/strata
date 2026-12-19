# Capability Extensions — Distilled Direction Catalog

**Date:** 2026-12-12
**Status:** Synthesis of the [capability-extension brainstorm](../reports/capability-extension-brainstorm-2026-12-12.md); **not a roadmap, decision record, or commitment**

This document is the canonical integration point for the 2026-12-12
capability-extension brainstorm. It catalogs candidate analytical
extensions — deeper reasoning, new analysis targets, finding lifecycle,
evaluation harnesses, and agent surfaces — maps them onto existing
workstreams, and records the cheapest probes. The brainstorm report
holds the full reasoning; this file holds the decision-ready summary.

Status meanings follow [`README.md`](README.md): **Proposed** = grounded
enough for a bounded probe; **Speculative** = needs strong validation;
**Research needed** = external/user evidence first. None are
commitments; promotion requires a bounded probe plus a decision record
per the dreaming-synthesis rule.

## Highest-leverage near-term candidates

These are mostly composition of landed pieces (S–M complexity) and were
the brainstorm's top recommendations:

| ID | Direction | Cluster | Status | Cheapest probe | Hard dependency / main risk |
|---|---|---|---|---|---|
| X1 | Definite-assignment / uninitialized-variable analysis | Depth | Implemented (CFG-generic first slice, 2026-12-12 — [`../decisions/uninitialized-use-analysis.md`](../decisions/uninitialized-use-analysis.md)) | All eight languages via `reaching_definitions`; self-scan baseline ~188 findings/80 files dominated by documented lowering gaps (destructuring `let` + `?`, token-tree closures, match def propagation) | None — same shape as existing analyses; per-language lowering ×8 |
| X2 | Project-level dead-code/orphan detection | Breadth | Implemented (function-level first slice, 2026-12-12 — [`../decisions/dead-code-entry-points.md`](../decisions/dead-code-entry-points.md); attribute-marked test roots, 2026-12-19; direct-marker/gate distinction, 2026-12-19) | `core::deadcode::dead_functions` + `strata dead-code <db> [--store]` reachability over `call_edge`+`call_candidate` facts; roots = `main` + test-attributed entities (path/name heuristics + `symbol_attribute` direct test markers — `cfg(...)` gates excluded) + `public`/`protected` `symbol_visibility` facts; unreachable functions → `strata-dead-code` diagnostics | File-level orphanage; `#[no_mangle]`/exported-symbol and `pub use` re-export roots remain |
| X3 | Finding baselines ("new findings only" CI gate) | Lifecycle | Implemented (first slice, 2026-12-12 — [`../decisions/finding-baselines.md`](../decisions/finding-baselines.md); two-live-store diff via `strata findings --compare <db>` same-day) | `strata findings <db>` list + `--record`/`--baseline` over `core::findings` `FindingKey`/`strata-findings-baseline/1`; nonzero exit on new findings; `--compare` diffs two live stores | Fact-store diff machinery (landed); `analyze`/`corpus`-integrated gating deferred (X34) |
| X4 | SARIF export for findings | Lifecycle | Implemented (first slice, 2026-12-12 — [`../decisions/sarif-export.md`](../decisions/sarif-export.md)) | `core::sarif::sarif_log` + `strata findings --sarif` over finding + `diagnostic` facts; `FindingKey` → `partialFingerprints` | Diagnostics v2 `rule_id` preferred when it lands |
| X5 | External-finding ingestion (rustc JSON / ruff / eslint → `diagnostic` facts) | Lifecycle | Implemented (rustc + ruff + eslint slices, 2026-12-12 — [`../decisions/external-finding-ingestion.md`](../decisions/external-finding-ingestion.md)) | `core::ingest` parsers + `strata ingest <tool> <file> [--db]` → `diagnostic` facts (producer per tool, certainty `Certain` for rustc / `Likely` for linters, per-input replace-on-rerun) | Diagnostics model; rustc `children`/labels and column-unit drift deferred |
| X6 | Variant-differential analysis (same code, different config → different facts) | Depth | Implemented (first slice, 2026-12-12 — [`../decisions/variant-differential-findings.md`](../decisions/variant-differential-findings.md)) | `FactStore::query_by_type_with_variants` + `core::findings::variant_diff`; `strata findings --variant-diff` groups finding keys by stored variant and reports config-conditional findings | Per-variant scheduler runs (deferred — slice works over recorded variant tags) |
| X7 | Model consistency oracles (contradictory facts → diagnostics) | Breadth | Implemented (first slice + `--root` file-existence + spec-sanity slices, 2026-12-12 — [`../decisions/model-consistency-oracles.md`](../decisions/model-consistency-oracles.md)) | `core::oracles::run_oracles` + `strata oracles <db> [--store] [--root <dir>]` — entity/call-edge file-anchor, build-edge endpoint, `dependency_spec_sanity` (per-ecosystem plausible-spec check on `dependency_version` facts), and (with `--root`) file-existence checks → `strata-oracles` diagnostics | Import-resolution and build-target path checks deferred |

## Keystone complex extensions

L–XL complexity; each unlocks a cluster of dependent ideas:

| ID | Direction | Cluster | Status | Cheapest probe | Hard dependency / main risk |
|---|---|---|---|---|---|
| X8 | Bounded points-to/alias analysis | Depth | Speculative | Andersen-lite over resolved call graph on Rust | Call-graph resolution rates (~10–26% self); D2 scoped identity |
| X9 | Error/exception-flow CFG edges (`?`, Go `error`, Java checked, JS `throw`) | Depth | Proposed (annotation + consumer slices landed 2026-12-14 — [`../decisions/error-flow-edges.md`](../decisions/error-flow-edges.md), [`../decisions/error-path-analysis.md`](../decisions/error-path-analysis.md); producer coverage extended 2026-12-15; `propagation_exits` markers + `reaches_exit` refinement landed 2026-12-17 — [`../decisions/uncaught-propagation-exits.md`](../decisions/uncaught-propagation-exits.md); statement-level variant envs for panic suppression landed 2026-12-18) | `FunctionGraph::error_edges` parallel annotation; Rust `?`→exit + diverging-macro (`panic!`/`todo!`/`unimplemented!`/`unreachable!`)→exit + panic-method (`.unwrap()`/`.expect()`/`.unwrap_err()`/`.expect_err()` may-panic)→exit + `assert!`/`debug_assert!`-family conditional-panic→exit edges; Python/Java/JS+TS/C+C++ catch-handler edges tagged; `error-path` analysis classifies each edge (`reaches_exit` via `propagation_exits` markers, `error_only_blocks`) as `error_path` facts; panic-method edges carry `panic_calls` provenance (incl. call positions) and are suppressed when variant state proves every call safe — block-entry envs folded through same-block defs preceding the call | Go error-idiom recognition needs a non-CFG mechanism; error-only uses/taint deferred; propagation through `finally` approximate |
| X10 | Loop induction-variable → trip-count inference | Depth | Proposed (annotation + consumer slices landed 2026-12-14 — [`../decisions/loop-induction-bounds.md`](../decisions/loop-induction-bounds.md), [`../decisions/induction-bounds-analysis.md`](../decisions/induction-bounds-analysis.md); Go clause-producer slice landed 2026-12-18; Rust `while` producer landed 2026-12-18; C/C++ `for`-clause producer landed 2026-12-18; JS/TS three-clause `for` producer landed 2026-12-18; Python `range` producer landed 2026-12-18; Java `for`-clause producer landed 2026-12-18; descending-induction slice landed 2026-12-18; descending producers completed across JS/TS, Java, Go, Python `range` 2026-12-18; Python `while` producer + augmented-assignment values landed 2026-12-18; `while`-style producers for C/C++/JS/TS/Java/Go landed 2026-12-18; `induction-exit` analysis landed 2026-12-18; flipped-comparison producers landed 2026-12-18; `trip-count` analysis landed 2026-12-18; trip-count `exact` early-exit flag landed 2026-12-18) | `FunctionGraph::inductions` records Rust `for i in a..b` bounds + Go `for i := a; i <cmp> b; i++`-style clause bounds + Rust `while i <cmp> end { ...; i = i + k / i += k }` bounds (single constant-step update exiting only to the header, no post-update uses) + C/C++/Java `for (init; var <cmp> end; step)` + JS/TS three-clause `for` + Python `for i in range(...)` bounds + region ids; `descending` flag inverts bound roles (`start` upper, `end` lower) for `>`/`>=` + decrement-step loops across all clause producers (Rust/Python `while`, C/C++/JS/TS/Java/Go `for`, Python `range` negative step); `induction-bounds` analysis reports refined per-use intervals as `interval_bound` facts (header block excluded — the condition use legitimately exceeds the bound); `induction-exit` analysis reports post-loop exit-value intervals from `LoopRegion::exit` for constant-step producers; `trip-count` analysis reports iteration counts (`ceil(span/step)`, `+1` inclusive, 0 empty) as `trip_count` facts when bounds const-evaluate and step is constant — `LoopInduction.step` (serde-defaulted) carries producer-recorded magnitudes for Python `range`/Rust `for` where no region def exists; an `exact` flag distinguishes guard-only loops (exact count) from early `break`/`return`/`throw`/`goto` exits (upper bound) via an edge-scan of the `LoopRegion` body; flipped comparisons (`n > i`, `0 < i`) normalize via `swap_cmp`/`flip_cmp_text` with both-variable conditions resolved by the in-region def checks | Non-constant/non-affine step forms (`*=`, bitwise ops, `k - var`), `!=` conditions, mid-body/post-update-use shapes, and non-constant-bound trip counts unmodeled |
| X11 | Flow-sensitive nullness lattice (maybe-null) | Depth | Implemented (first slice, 2026-12-14 — [`../decisions/maybe-null-analysis.md`](../decisions/maybe-null-analysis.md)) | `maybe_null_analysis` may-lattice reports join-discarded maybe-null uses as `null_use` facts under `analysis="maybe-null-analysis"`, disjoint from `null-analysis`; `ConstValue::Undefined` distinguishes JS/TS `undefined` | `null-analysis` first slice (landed); call/parameter/`Option`-return sources need X12 interprocedural summaries |
| X12 | Enum/variant-state tracking (`Option`/`Result`/unions) | Depth | Implemented (first + `Result` + narrowing slices, 2026-12-15 — [`../decisions/option-state-analysis.md`](../decisions/option-state-analysis.md), [`../decisions/result-err-analysis.md`](../decisions/result-err-analysis.md), [`../decisions/variant-pattern-narrowing.md`](../decisions/variant-pattern-narrowing.md)) | `DefValue::Variant`/`Expr::Variant` + Rust `None`/`Option::None`/`Some(_)`/`Ok(_)`/`Err(_)`/`Result::*` lowering; `option-none-analysis`/`result-err-analysis` must + `maybe-*` may pairs report `none_use`/`err_use` facts over predicate-parameterized variant state, disjoint by construction | Variant-symbol extraction landed 2026-12-14 (`SEMANTIC_SCHEMA_VERSION` now 5); user enums, TS-union extraction, payload state, interprocedural return summaries deferred; Rust `match`/`if let`/`while let`/`let ... else` + `if let`-else complement + `match` catch-all complement narrowing landed 2026-12-15 via `FunctionGraph::variant_refinements` (non-catch-all fallthrough arms beyond same-variant or-patterns (landed 2026-12-17), payload bindings remain) |
| X13 | Resource typestate (acquire→release, open→close) | Depth | Speculative | File-handle typestate on C | X8 + LT2 effect/resource model |
| X14 | Concurrency reasoning (happens-before, lock ordering) | Depth | Speculative | Go channel/goroutine slice | X8 + new concurrency representation |
| X15 | Macro/template expansion model | Breadth | Speculative | `macro_rules!` expansion-tree spike on Rust | LT1 compiler-backed producers likely required |
| X16 | Test-impact mapping (tests → exercised entities) | Breadth | Implemented (first slice, 2026-12-13; `call_candidate` hints, 2026-12-18; attribute-marked test roots, 2026-12-19; `cfg_attr` applied-attribute markers + direct-marker/gate distinction, 2026-12-19) | `core::testimpact::test_coverage` reuses `deadcode::entry_point` test markers + `symbol_attribute` facts carrying direct test-marker attributes (`#[test]`/`@Test`/decorators, incl. `cfg_attr`-applied forms; `cfg(...)` gates mark test-only code but do not root coverage) + `reachable` callee walks; `strata test-impact <db> [--entity SUBSTR] [--depth N] [--limit N] [--candidates] [--json]` — `--candidates` reports low-confidence `call_candidate` hints one hop from the exercised set in a separate `candidates` list (never merged into `exercised`) | `reference`-fact joins, transitive candidate traversal, per-language test conventions beyond shared markers (pytest fixtures, C#/Go test attrs) |
| X17 | Churn × complexity risk scoring | Breadth | Research needed | Git churn joined to entity metrics on corpus | LT6 temporal identity; metric validation |
| X18 | Workaround/suppression archaeology (`TODO`/`FIXME`/`allow`/`nolint`) | Breadth | Implemented (comment-fact slice, 2026-12-12 — [`../decisions/workaround-comment-facts.md`](../decisions/workaround-comment-facts.md); attribute-level suppression consumer, 2026-12-19 — [`../decisions/attribute-level-suppressions.md`](../decisions/attribute-level-suppressions.md)) | `comment` facts from `SemanticFile.comments` via `strata entities --db` (entity-attributed); `core::workarounds` marker taxonomy + `strata workarounds <db> [--kind/--entity]`; `core::semantic_model::suppresses_finding` maps `symbol_attribute` texts to finding `rule_id`s — `deadcode` drops `deadcode.unreachable-function` findings on Rust `allow`/`expect` (`dead_code`/`unused`/`unused_functions`), Java `@SuppressWarnings("unused")`, and C/C++ `[[maybe_unused]]`/`__attribute__((unused))` | `cfg_attr`-wrapped + scope-level attribute inheritance; comment-directive suppressions (`nolint`/`eslint-disable`/`type: ignore`); age needs LT6 |
| X19 | Public API/ABI surface per variant | Breadth | Implemented (visibility extraction + `strata api` surface listing, 2026-12-19 — [`../decisions/symbol-visibility.md`](../decisions/symbol-visibility.md)) | `Symbol::visibility` canonical vocabulary + `symbol_visibility` facts across all eight frontends; `deadcode` treats `public`/`protected` as entry-point roots; `strata api <db>` lists the stored visibility surface (`--entity`/`--visibility`/`--variant` filters, offset pagination) + `--variant-diff` groups the surface by variant (shared vs conditional entities — presence- and value-level) | ABI-level diffs; member-visibility inheritance, `pub use` surface |
| X20 | Clone/bag-of-patterns detection (CFG fingerprints × finding signatures) | Breadth | Speculative | Fingerprint normalization + self-bug signature match | Normalization scheme; precision unknown |
| X21 | Bounded symbolic execution (D6 item 6) | Depth | Proposed | Solver spike on recorded `Expr` trees | Solver choice (research backlog); path explosion bounds |
| X22 | Path-sensitive/predicate-aware joins | Depth | Speculative | Correlated-guard join on small CFGs | X21 ordering; XL risk |
| X23 | Numeric domain tower (sign → bitvector → octagon → value-set) | Depth | Speculative | Sign domain after interval narrowing lands | Interval analysis extensions |
| X24 | Build-script/build-time computation analysis | Breadth | Speculative | `build.rs`/`try_compile` semantics doc + spike | Build models; security posture on build scripts |
| X25 | Serialization/schema model (serde/protobuf/OpenAPI → wire entities) | Breadth | Speculative | Serde-derive extraction on Rust | LT5 boundary model |
| X26 | Doc-claim extraction & drift | Breadth | Research needed | Parse `///` claims into checkable facts on Rust | Claim representation (new contract) |
| X52 | Layered concept recognition (classifications as evidence) | Breadth | Proposed ([`../decisions/concept-evidence-layers.md`](../decisions/concept-evidence-layers.md)) | `EntityProfile::classifications` channel + predicate vocabulary v5 `concept_verdict` op + topologically ordered layered `classify` pass; `concept_override`s feed premise verdicts | Vocabulary v5 + `PredicateSpec` arm; cycle handling (hard error v1); precision debt cascades from leaf verdicts |

## Finding lifecycle and explanation

| ID | Direction | Status | Cheapest probe | Dependency |
|---|---|---|---|---|
| X27 | `strata explain <finding>` derivation-tree endpoint | Implemented (2026-12-12 — [`../decisions/finding-explanation-surfaces.md`](../decisions/finding-explanation-surfaces.md), remainder [`../decisions/finding-derivation-links.md`](../decisions/finding-derivation-links.md)) | `strata explain <db> [--type/--function/--subject]` renders each matching finding's provenance envelope plus `derived_from` link resolution (`fact:{type}:{key}` refs via `core::explain::fact_ref`/`block_ref`/`resolve_links`) | Oracle diagnostics + use-def-chain/`uninitialized_use`/`dead_store`/`unused_variable`/`tainted_use`/`null_use` producers populate premise links; `unreachable_block`/`dead_branch` link to same-function `available_variables`/`available_definitions` block facts via `block_ref` (resolve only when those analyses were stored); transitive expansion deferred |
| X28 | Suppression mechanism (`strata.toml` rule/entity suppressions + expiry) | Implemented (first slice + path scoping + diagnostics surface/`rule_id` + dead-code listing, 2026-12-13/18 — [`../decisions/finding-suppressions.md`](../decisions/finding-suppressions.md)) | `[[suppress]]` in `strata.toml` (`finding`/`kind`/`rule_id`/`entity`/`path`/`until`/`note`) parsed by `core::config` → `core::suppress` conjunctive matching incl. `path` globs over provenance `source` relativized to the config root and `rule_id` exact-match on `Diagnostic.rule_id`; `strata findings` filters list + `--baseline`/`--compare`/`--base` gates per-side config, `strata diagnostics` partitions suppressed diagnostics *during* keyset pagination via `collect_filtered` (`--limit` counts active rows; `coverage.suppressed` covers all consumed rows), `strata dead-code` partitions suppressed findings (`rule_id = "deadcode.unreachable-function"` + `entity` on the `fact:symbol:` premise ids); `--record`/`--store`/`--sarif`/`--variant-diff` stay raw | Diagnostics-v2 `evidence`-keyed suppression; `dossier`/`bundle` stay raw (per-entity evidence surfaces, same posture as export) |
| X29 | Finding clustering by root cause | Implemented (2026-12-12 — [`../decisions/finding-explanation-surfaces.md`](../decisions/finding-explanation-surfaces.md)) | `core::findings::finding_clusters` + `strata clusters <db>` union-find findings by shared cause: taint sources (`(function, def_id)`), `(function, variable)` across variable-finding families, and function for CFG-structure findings | Cross-function cause identity (module/file-level) deferred |
| X30 | Coverage maps as facts (`CoverageGap` per scope) | Proposed | Emit coverage diagnostics on one frontend | diagnostics-model decision acceptance |
| X31 | Finding calibration labels → per-analysis precision | Research needed | Label 50 corpus findings by hand | Corpus baselines (landed) |
| X32 | Counterfactual impact query (signature change → affected set) | Implemented (first slice, 2026-12-13) | `strata impact <db> <entity> [--depth N] [--limit N] [--json]` — transitive callers via `reachable(callers=true)` + covering tests via `test_coverage`; entity resolution shared with `strata dossier` | Variant-differential impact; signature-level diffing |
| X33 | Watch/incremental daemon mode | Speculative | File-watcher → `delete_for_source` re-run loop | Scheduler; invalidation granularity |
| X34 | PR/CI integration (`diff --base`, findings-delta comments) | Implemented (first slice + analyze-option forwarding, 2026-12-12) | `strata findings <db> --base <git-ref> [--with-dataflow] [--with-callgraph] [--variant JSON] [--profile NAME] [--definitions DIR]...` — temp `git worktree` + `analyze` produces the base store, `diff_findings` reports new/resolved with the CI-gate exit semantics | Findings-delta PR comments |
| X35 | Finding "explanation debt" metric | Implemented (first slice + link resolution, 2026-12-13 — [`../decisions/finding-explanation-surfaces.md`](../decisions/finding-explanation-surfaces.md)) | `core::explain::provenance_debt` + `strata explain-debt <db>` count populated provenance fields per fact family via `export_facts`; `core::explain::link_debt` + the same command's second section resolve every `derived_from` link (`resolve_links`) and report resolved/dangling counts per owning family with samples | Assumption/certainty *quality* unmeasured |

## Evaluation harnesses

| ID | Direction | Status | Cheapest probe | Dependency |
|---|---|---|---|---|
| X36 | Planted-bug/mutation corpus | Implemented (eval + generation slices, 2026-12-13 — [`../decisions/planted-bug-eval.md`](../decisions/planted-bug-eval.md), [`../decisions/corpus-mutation.md`](../decisions/corpus-mutation.md)) | `core::planted` expectation manifests (`[[expect]]`: file/analysis/fact/contains) + `strata eval <expect.toml> [--root/--min-recall/--json]` scoring each `(file, analysis)` pair through the real `dataflow::run` pipeline into per-file temp stores; `core::mutate` operator table + `strata corpus mutate <file-or-dir> [--out/--operators/--json]` generate one-defect-per-file mutants plus a ready-to-score `expect.toml` (23 mutants over the 5 fixture languages, eval recall 23/23); `tests/fixtures/planted-bugs` ships 22 hand-planted defects across 5 languages (baseline recall 22/22 — 100% since the 2026-12-13 `Definition::uninitialized` + dead-code-lowering fixes closed both measured gaps; the JS `let x;` expectation was dropped since `undefined`-initialization is not a bug) | CFG-space mutation (literal A16); in-place operator/constant flips; cpp/java/ts operator coverage; precision needs external ground truth |
| X37 | Cross-revision finding churn | Speculative | Analyze corpus project at 3 revisions | LT6 partial; corpus baselines |
| X38 | Adversarial corpus (macro-heavy/dynamic/generated) | Implemented (first slice, 2026-12-13) | `tests/fixtures/adversarial-sample` vendored hostile fixture (rust macro/include/cfg, python exec/getattr/`__getattr__`, js eval/dynamic import, go reflect/interface dispatch, c computed-goto/`_Generic`/statement-exprs) + enabled `path` entry in `corpus/manifest.toml`; `strata corpus` validates clean, `analyze --with-dataflow` runs all files | Recall/robustness metrics against planted findings (pairs with X36) |
| X39 | Inter-analyzer disagreement corpus | Implemented (agreement-report + rule-id + semantic-family slice, 2026-12-13 — [`../decisions/inter-analyzer-agreement.md`](../decisions/inter-analyzer-agreement.md)) | `core::disagree::agreement` + `strata disagree <db> [--json]` — positional `(file, row)` matching between Strata-produced `diagnostic` facts and ingested `rustc`/`ruff`/`eslint` diagnostics; per-side totals, matched counts, strata-only/external-only lists, per-side `rule_id` histograms; `Diagnostic.rule_id` landed serde-additive (`SEMANTIC_SCHEMA_VERSION` 3) with both sides populated; `RULE_FAMILIES`/`semantic_agreement` report per-family same-file position-agnostic agreement across the two vocabularies | Typed finding families outside scope; disagreement *corpus* fixtures deferred |

## Agent and surface extensions

| ID | Direction | Status | Cheapest probe | Dependency |
|---|---|---|---|---|
| X40 | Budgeted evidence bundles (`strata bundle <entity>`) | Implemented (first slice, 2026-12-13 — [`../decisions/evidence-bundles.md`](../decisions/evidence-bundles.md)) | `strata bundle <db> <entity> [--limit N] [--out FILE]` — `strata-bundle/1` doc: identity, call edges + candidates, findings with provenance/`derived_from`, classifications/overrides, observed variants; export-format fact rows, per-section budgets | Section pagination for huge bundles; `derived_from` link resolution |
| X41 | MCP server over query API | Speculative | search/reach/facts as MCP tools | Query service; plugin trust model |
| X42 | Semantic merge preview (fact-level 3-way diff) | Speculative | ≈ P3; entity-identity matching + per-entity fact diff | LT6 identity |
| X43 | Entity-card auto-dossier | Implemented (first slice, 2026-12-13) | `strata dossier <db> <entity> [--limit N] [--json]` — identity, resolved callers/callees + `call_candidate` hints, findings, concept classifications/overrides, observed variants | Role/history enrichment needs LT6 |
| X44 | NL → structured query layer | Speculative | NL question → `strata-result/1` on fixture | Query API stability; eval harness |
| X45 | Change-plan payload v1 (evidence-typed change proposals) | Speculative | Read-only precursor to write-capable fork | X32 + LT6; change-plan contract |

## Wild cards (recorded, heavily gated)

| ID | Direction | Note |
|---|---|---|
| X46 | Whole-program shape analysis / recursive points-to | Research program; revisit only if X8 insufficient |
| X47 | Concolic execution over recorded tests | Requires LT7 runtime-evidence gate |
| X48 | Learned bug-pattern model (CFG embeddings) | Must stay advisory-only per statistical-ranking rule |
| X49 | Self-hosting analysis (Strata analyzes its own fact store) | Cheap meta-probe; dogfooding precedent exists |
| X50 | Cross-repo/polyrepo federation with trust tiers | LT8/LT12 territory |
| X51 | Formal verification of analysis soundness on documented subsets | LT10 territory |

## Overlap map (do not double-commit)

| This catalog | Existing entry |
|---|---|
| X32 counterfactual impact | P2 breakage surface (dreaming run 7) |
| X42 semantic merge | P3 semantic merge preview |
| X16/B16 test mapping | S2 zombie tests (partial) |
| X18 workaround archaeology | S4 workaround archaeology |
| X26 doc-claim drift | G4 spec-anchored drift |
| X33/X41/X45 surfaces | LT9 product surfaces; M1/Q1 contracts |
| X21/X22/X23 deep engines | LT4 ordering; D6 items 5–6 |
| X47 concolic | LT7 runtime evidence |
| X50 federation | LT8 ecosystem / LT12 trust |
| X51 verification | LT10 assurance |
| X37/X39 calibration | E1/E3 dreaming calibration directions |

## Prerequisite chain

```text
D2 scoped variable identity ──► X8 points-to ──► X12/X13/X14/deep taint
D6 item 5 effect summaries ───► X13 typestate
D6 item 6 symbolic exec ──────► X22 path sensitivity ──► X21 concolic-lite
Variant dimension (landed) ───► X6 variant-differential
LT6 temporal identity ────────► X17 churn, X37, X42, X45
LT1 compiler producers ───────► X15 macros/templates, X46
LT7 runtime evidence ─────────► X47, P5 runtime-informed
Diagnostics v2 (rule_id) ──────► X28/X29/X30/X34 finding lifecycle
Corpus baselines (landed) ────► X36–X39 evaluation harness
```

## Strategic questions surfaced

1. **Finding-volume governance:** is the next bottleneck *more* findings
   or *fewer, better-triaged* findings? X3/X4/X28–X30 argue the latter
   should land before new finding classes.
2. **Composition vs. depth:** the substrate favors composition
   extensions (X1–X7); deep engines (X8–X15) need the evaluation
   harness (X36) first to earn trust.
3. **Per-language multiplication:** every CFG-level extension costs
   ~8 lowerings; a cost model for "which languages justify which
   analysis" may be needed before X8+.

## Promotion rule

A direction leaves this catalog only through a bounded probe (see the
brainstorm report §6 for the recommended first six) followed by a
decision record. Statuses here are ideation labels, not commitments.

## Related documents

- [`../reports/capability-extension-brainstorm-2026-12-12.md`](../reports/capability-extension-brainstorm-2026-12-12.md) — full brainstorm
- [`project-dreaming-synthesis.md`](project-dreaming-synthesis.md) — prior ideation catalog
- [`near-term-phase-2.md`](near-term-phase-2.md) §2D — committed analysis roadmap
- [`long-term-vision.md`](long-term-vision.md) — LT gates
- [`../architecture/detection-capabilities.md`](../architecture/detection-capabilities.md) — current detection catalog

## Evidence basis

Distilled 2026-12-12 from the capability-extension brainstorm report,
`core/src` inventory, architecture/planning/decision docs, and the
dreaming synthesis. No new external research; external-evidence items
inherit prior research notes.

## Last updated

2026-12-19
