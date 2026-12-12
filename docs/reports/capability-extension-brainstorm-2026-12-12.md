# Capability Extension Brainstorm — 2026-12-12

**Date:** 2026-12-12
**Type:** Exploratory report (not a roadmap, decision record, or commitment)
**Scope:** Wild brainstorming on *more complex but still useful* ways to extend Strata — new analytical powers, representations, finding classes, and interaction modes. Deliberately technical-capability-focused rather than product/pain-focused.
**Relationship to prior work:** The eight `project-dreaming` runs (2026-12-09) explored product identity, developer pain, ecology, and civilization-scale directions; [`project-dreaming-synthesis.md`](../planning/project-dreaming-synthesis.md) catalogs them (D/E/G/I/L/N/P/S IDs). This run asks a narrower question: **given the substrate that exists today (eight CFG lowerings, 15 data-flow analyses, fact store with provenance/variants, call graphs for 7 languages, build models for 9 systems, concept engine, plugin runtime v1), what analytical superpowers could be added — including ones too complex for the current roadmap?** Ideas that duplicate existing catalog entries are marked with their prior IDs rather than re-developed.

## 1. Framing

Two extension axes were brainstormed:

- **Depth axis** — make existing analyses more precise (points-to, SSA, path sensitivity, typestate, numeric domains).
- **Breadth axis** — analyze new *kinds* of things (tests, build scripts, macros, protocols, churn, external tool findings, project-level dead code).

The recurring constraint from `evidence-first.md` and the LT4 ordering: every extension must produce explainable, uncertainty-aware facts — precision claims are earned by the substrate, not asserted by the engine.

## 2. Idea ledger (raw)

Ideas are grouped by theme; `~` marks the wilder entries. Complexity is rough: S (weeks), M (months), L (year+), XL (research program).

### A. Deeper static reasoning (precision upgrades to the CFG/dataflow core)

| # | Idea | What it finds/enables | Complexity | Gate |
|---|---|---|---|---|
| A1 | **Points-to / alias analysis** (bounded Andersen-style over resolved call graph + allocation sites) | The missing prerequisite for interprocedural taint, effect summaries, call-target-aware reaching definitions, "does this call mutate shared state" | L | D2 identity + call-graph resolution rates (currently ~10–26% on self-analysis) |
| A2 | **SSA conversion** as an internal analysis IR | Sparse dataflow (only touched defs), standard algorithms, better precision for free; architecture doc already anticipates it | M | none — pure refactor of `core::dataflow` internals |
| A3 | **Flow-sensitive nullness lattice** (definitely-null / maybe-null / non-null) | Extends `null-analysis` to maybe-null uses — the highest-value generalization of the newest analysis | M | null-analysis first slice (landed) |
| A4 | **Enum/variant-state tracking** (Rust `Option`/`Result`, Java enums, TS unions) | "`unwrap()` on a maybe-`None`", "match arm unreachable because variant already excluded", error-path reasoning | L | A3 + enum facts in semantic model |
| A5 | **Definite-assignment / uninitialized-variable analysis** | Classic bug class currently *absent* — a must-analysis over CFG defs reaching uses without an initializer | S–M | none — cheap win, natural next D6-style item |
| A6 | **Numeric domain tower**: sign domain → bitvector domain → octagon/difference-bound matrices (`x − y ≤ c`) → value-set for enum/tag values | Overflow-adjacent reasoning, relational bounds (`i < j` loop reasoning), tag-state machines | L | interval-analysis widening/narrowing first |
| A7 | **Path-sensitive / predicate-aware joins** (correlate `x > 0` with `y > 0` only on paths where both hold) | Kills false positives that path-insensitive joins create; prerequisite for credible symbolic execution | XL | bounded symbolic execution decision (D6 item 6) |
| A8 | **Bounded symbolic execution** for user-selected questions | Feasibility of branches, constraint violations, "can this argument be negative" — already D6 item 6; extension: concolic-lite over recorded `Expr` trees | L | A7-lite + solver choice (research backlog) |
| A9 | **Exception/error-flow edges** as first-class CFG edges | Rust `?`/`unwrap`, Go `error` returns, Java checked exceptions, JS `throw` — currently approximated or absent; enables "error path never handled" and "error swallowed" findings | M | per-language error-model docs |
| A10 | **Typestate/protocol analysis** — resource lifecycle state machines (open→closed, acquire→release, connect→auth) | Leak/double-free/use-after-close findings; the classic typestate bug class | L | A1 + effect/resource representation (LT2) |
| A11 | **Concurrency reasoning**: happens-before approximation over goroutines/channels/`Arc`/async | Data-race candidates, deadlock potential via lock-order graphs, "shared state without sync" findings | XL | A1 + concurrency representation (new) |
| A12 | **Loop analysis**: induction-variable recognition → trip-count inference; loop-invariant detection | `interval_bound` facts become exact for `for i in 0..n`; LICM candidates; non-terminating-loop findings | M | interval analysis + loop structure in CFGs |
| A13 | **Redundant-condition / subsumption detection** | `if (x > 0)` nested inside `if (x > 5)`; guards implied by dominating guards — extends branch-pruning beyond single-guard constants | M | branch guards + interval refinement (landed) |
| A14 | **Assertion/contract checking**: parse `assert!`/`debug_assert`/doc `requires`-style claims; check reachability and call-site consistency | "assertion always false" (dead check), "assertion violated by constant-propagation evidence", contract drift between doc and code | M | constant propagation + doc-comment model |
| A15 | **~ Differential analysis across variants**: run analyses per variant, diff the fact sets | "Code correct under `cfg(windows)` but `null_use` fires only under `cfg(unix)`" — variant-conditional bugs, a genuinely novel finding class enabled by the Variant dimension | M | variant-tagged facts (landed) + scheduler to run per-variant |
| A16 | **~ Semantic mutation testing**: inject operator/constant/boundary mutations into CFG space, measure which analyses detect them | Analyzer self-evaluation — "would `taint-analysis` catch an off-by-one here?" — plus a planted-bug corpus generator | M | analyses as pure functions over `FunctionGraph` (true today) |
| A17 | **~ Shape analysis / recursive data structures** | List/tree invariants — probably too far; noted for completeness | XL | — |

### B. New things to analyze (breadth axis)

| # | Idea | What it finds/enables | Complexity | Gate |
|---|---|---|---|---|
| B1 | **Project-level dead-code analysis** — entities with zero incoming call edges, no imports, not entry points, not referenced | Orphaned functions/modules/targets across the *whole project* — current analyses are strictly intraprocedural | M | call graphs + `reference` facts (landed) + entry-point model |
| B2 | **Circular dependency detection** — import cycles, build-edge cycles, package cycles | Architecture findings: cyclic module/package dependencies, build-system cycles | S–M | `import`/`build_edge`/`package_dependency` facts (all landed) |
| B3 | **Layer/rule-violation engine** — user-declared dependency-direction rules ("UI must not import DB") evaluated over import/call graphs | Architecture fitness functions made executable; concept system generalized to *forbidden* relationships | M | LT3 declarative rules or a narrow rule-pack format |
| B4 | **Fan-in/fan-out god-object findings** — entity metrics: huge fan-in, many concepts matched, high churn × complexity | "This file is a god object" architecture findings with evidence | S–M | entity profiles + call graph (landed) |
| B5 | **Consistency oracles / model self-checks** — facts that contradict: symbol declared but file missing, import resolves nowhere, build target references absent source, `dependency_version` spec unsatisfiable | Cheap high-precision findings about the *model itself* — catches frontend/resolution bugs as user-visible diagnostics | S | fact store queries (landed) |
| B6 | **Test-coverage proxy & test-impact mapping** — map `#[test]`/`describe`/`func Test` entities to the entities they reference; "which tests exercise function X" | Test-selection/blast-radius: "change to X → run tests {a,b,c}"; feeds breakage-surface (P2) and zombie-test (S2) directions | M | test-entity recognition per language + `reference` facts |
| B7 | **Churn × complexity risk scoring** — git-history change frequency joined with entity metrics | Bug-prone-code findings (well-established research area); feeds estimation (P1) and triage | M | LT6 temporal identity (partial) + `core::vcs` |
| B8 | **Workaround/fixme archaeology** — `TODO`/`FIXME`/`HACK`/`XXX` comments + suppression comments (`#[allow]`, `nolint`, `@ts-ignore`) as first-class facts | "Known-bad spots" inventory with age; suppression-comment auditing (is this `allow` still needed?) | S | comment facts already in `SemanticFile` |
| B9 | **Error-handling convention drift** — mixed error styles per module (exceptions vs error codes vs `Option`/`Result` vs sentinel returns) | Convention-consistency findings; onboarding/architecture signals | M | error-model facts (A9) + module boundaries |
| B10 | **Serialization/schema model** — derive macros, serde attributes, protobuf/OpenAPI definitions → wire-format entities | Connects types to wire contracts; enables "schema drift" findings across languages | L | boundary model (LT5) + per-language derive knowledge |
| B11 | **Build-script/build-time computation analysis** — `build.rs`, CMake `try_compile`, npm `preinstall`, codegen inputs | "What does the build compute?" — generated-code provenance deepening; security-relevant (build scripts are currently untrusted-skipped) | L | build models + generated-artifact tracking (landed) |
| B12 | **Macro/template expansion model** — `macro_rules!`, C preprocessor (partial), C++ templates, Rust proc macros | Expansion trees with provenance; currently macros are token trees — the single biggest semantic blind spot for Rust/C++ | XL | compiler-backed producers (LT1) likely required for real depth |
| B13 | **Doc-claim extraction & drift** — doc comments parsed into checkable claims ("panics if", "O(n)", "thread-safe") | Doc-vs-code drift findings; feeds spec-anchored drift (G4) | L | doc comments (landed) + claim representation (new) |
| B14 | **Public API/ABI surface extraction** — exported symbols per entity per variant | API-compatibility diffs, "is this function part of the public surface" for all analyses | M | symbol visibility (partial per language) + variants (landed) |
| B15 | **~ Clone/bag-of-patterns detection** — normalized CFG/AST fingerprints + known-finding signatures | "Function B has the same shape as function A where we found a bug" — bug-pattern propagation; also code-clone architecture findings | M | analyses + normalization scheme |

### C. Finding lifecycle and explanation (make findings actionable)

| # | Idea | What it finds/enables | Complexity | Gate |
|---|---|---|---|---|
| C1 | **Finding baselines** — record findings to a file, diff across runs, "new findings only" CI gate | Turns analyses into CI-usable gates without drowning users in known noise — the missing productization step | S–M | fact store + diff machinery (landed) |
| C2 | **Finding clustering by root cause** — group findings sharing a source (same unmodeled def, same pattern, same file region) | Noise reduction: 40 tainted uses from one parameter → 1 cluster finding | M | taint `DefId` sources + shared-root detection |
| C3 | **`strata explain <finding>`** — materialized derivation tree for a finding (which defs/paths/guards proved it) | The explanation endpoint the evidence model promises; prerequisite for LSP `strata/explain` | M | `derived_from` links + pass contract |
| C4 | **Suppression mechanism** — `strata.toml` per-rule/per-entity suppressions with justification + expiry | Industry-standard triage; pairs with C1 baselines | S–M | config system (landed) + diagnostics v2 `rule_id` |
| C5 | **SARIF export** — emit findings in OASIS SARIF | Interop with every existing SAST dashboard/IDE — cheap, high-leverage | S | diagnostics v2 `rule_id` |
| C6 | **External-finding ingestion** — import clang-tidy/ruff/eslint/rustc/clippy output as `diagnostic` facts with mapped certainty | Strata becomes the *aggregation layer* across analyzers — dedup, correlate with its own facts, unified evidence | M | diagnostics model + per-tool parsers |
| C7 | **Coverage maps as facts** — per-file/function "analyzed / skipped / failed" coverage | The D2 `CoverageGap` proposal made real; "what fraction of this repo did the analysis actually see" | M | diagnostics-model decision acceptance |
| C8 | **Finding calibration labels** — human true/false-positive labels on corpus findings → per-analysis precision metrics | Evidence for "which analyses are trustworthy on real code" — feeds corpus baselines (2H) | M | corpus infrastructure (landed) + labeling UI/format |
| C9 | **Counterfactual impact query** — "what breaks if signature of f changes" = call graph × variants × tests × concepts × build graph | The breakage-surface product (P2) as a single query — mostly composition of landed pieces | M | B6 test mapping + reach (landed) |
| C10 | **Watch/incremental daemon mode** — file-watcher → invalidation-scoped reanalysis → live findings | Editor/CI responsiveness; builds on `delete_for_source` invalidation | L | incremental invalidation (partial) + scheduler |
| C11 | **PR/CI integration surface** — `strata diff --base`, findings-delta comments, risk report | The distribution channel that makes findings reach developers | M | C1 + structured results (landed) |
| C12 | **~ Finding "explanation debt" metric** — track how much provenance is missing per finding family; prioritize instrumentation where explanations are weakest | Meta-analysis of Strata's own explainability — self-improving evidence quality | S | provenance envelope (landed) |

### D. Corpus, evaluation, and calibration (measure whether extensions work)

| # | Idea | What it finds/enables | Complexity | Gate |
|---|---|---|---|---|
| D1 | **Planted-bug/mutation corpus** — inject known defect patterns into corpus checkouts, measure recall/precision per analysis | The evaluation harness every deeper engine needs; run-7 already flagged "planted-bug corpora" | M | corpus manifest (landed) + A16 mutation machinery |
| D2 | **Cross-revision finding churn** — analyze corpus projects at N revisions, track finding birth/death | "Did this refactor introduce findings?" — longitudinal evaluation of analysis quality | M | LT6 partial + corpus baselines |
| D3 | **Adversarial corpus** — projects designed to break analyses (macro-heavy, dynamic dispatch, generated code) | Stress-tests the documented `*_CFG_ASSUMPTIONS`; finds where claims overreach | S–M | corpus manifest format (landed) |
| D4 | **~ Inter-analyzer disagreement corpus** — run Strata + external analyzers on same code, measure agreement | Calibration data for certainty labels; producer-disagreement metric (E1/E3 dreaming directions) | M | C6 ingestion + corpus |

### E. Agent and surface extensions

| # | Idea | What it finds/enables | Complexity | Gate |
|---|---|---|---|---|
| E1 | **Budgeted evidence bundles** — `strata bundle <entity>` emits a self-contained provenance+facts package for an agent | Agent-facing context contract (integration-contracts §10) made concrete | M | structured results (landed) |
| E2 | **MCP server over the query API** — expose search/reach/facts/explain as MCP tools | Agents query Strata natively; transport-independent per agent-facing research | M | query service + plugin trust model |
| E3 | **Semantic merge preview** — fact-level three-way diff across branches (P3 already cataloged; technical mechanism: entity-identity matching + per-entity fact diff) | Semantic conflict findings — overlaps P3, listed for completeness | L | LT6 identity + diff machinery |
| E4 | **"Entity card" auto-dossier** — one command emitting role/concept/callers/callees/findings/variants/history for an entity | The explainability product in microcosm; powers hover docs, review comments, onboarding | S–M | most inputs landed; history needs LT6 |
| E5 | **Natural-language query layer** — NL → structured `strata-result/1` query (long-term vision already lists this) | Accessibility of the whole substrate; must render inspectable structured results | L | query API stability + eval harness |
| E6 | **Change-plan payload v1** — evidence-typed "proposed change → predicted affected set → verification steps" export for coding agents (contract already sketched in `integration-contracts.md` §10/agent-facing research) | The write-capable fork's read-only precursor | L | C9 impact query + LT6 |

### F. Wild cards (recorded for completeness; likely gated hard)

| # | Idea | Note |
|---|---|---|
| F1 | **~ Whole-program shape/points-to with recursive structures** | Research program; only if A1 proves insufficient |
| F2 | **~ Concolic execution over recorded tests** | Needs runtime evidence (LT7 gate) |
| F3 | **~ Learned bug-pattern model** (embeddings over CFG fingerprints) | Conflicts with "statistical ranking never sole evidence" unless strictly advisory |
| F4 | **~ Self-hosting analyzer** — Strata analyzes its own fact store as a project | Meta but cheap; dogfooding already produces audits |
| F5 | **~ Cross-repo/workspace federation** — facts spanning monorepo/polyrepo boundaries with trust tiers | LT8/LT12 territory |
| F6 | **~ Formal verification of the analyses themselves** — prove `null_analysis` soundness on its documented subset | LT10 territory; high assurance for the substrate |

## 3. Synthesis — what the ledger says

**The highest-leverage near-term extensions** (mostly composition of landed pieces, S–M complexity):

1. **A5 definite-assignment analysis** — a real missing bug class, cheap, same shape as existing analyses.
2. **B1 project-level dead code** — extends dead-code reasoning from function scope to project scope; all inputs exist.
3. **C1 finding baselines + C5 SARIF export** — productizes findings into CI/IDE workflows; unblocks every downstream consumer.
4. **C6 external-finding ingestion** — turns Strata into the cross-analyzer evidence layer; high unique value.
5. **A15 variant-differential analysis** — uniquely enabled by the Variant dimension; no other tool does "same code, different config, different bugs."
6. **B5 consistency oracles** — cheap, high-precision, improves trust in the model itself.

**The keystone complex extensions** (L–XL, gated):

- **A1 points-to/alias** unlocks A4, A10, A11, deeper taint, and effect summaries — the single highest-leverage deep investment.
- **A9 error-flow edges** unlock B9 and better taint/null precision for Rust/Go/Java.
- **A12 loop induction** upgrades interval facts from bounds to trip counts — feeds overflow/bounds findings.
- **B12 macro/template expansion** is the largest semantic blind spot; realistically requires LT1 compiler-backed producers.
- **D1 planted-bug corpus** is the evaluation harness that should precede most L+ engines — without it, precision claims are vibes.

**Cross-cutting observation:** the substrate is unusually well-positioned for *composition* extensions (C1/C5/C6/C9, B1, A15) because facts are typed, provenance-carrying, variant-tagged, and queryable. The risk is not capability but **finding volume without triage** — C1/C2/C4 (baselines, clustering, suppression) are arguably prerequisites for any expansion of finding classes.

## 4. Prerequisite chain (what blocks what)

```text
D2 CFG identity (scoped vars) ──► A1 points-to ──► A4/A10/A11/deep taint
                                └─► effect/resource model (LT2)
D6 item 5 effect summaries ─────► A10 typestate
D6 item 6 symbolic execution ───► A7 path sensitivity ──► A8 concolic-lite
Variant dimension (landed) ─────► A15 variant-differential
LT6 temporal identity ──────────► B7 churn, E3 merge, D2 churn, E6 change-plan
LT1 compiler producers ─────────► B12 macros/templates, A17 shapes
LT7 runtime evidence ───────────► F2 concolic, P5 runtime-informed
Diagnostics v2 (rule_id/evidence) ► C1/C4/C5/C6 finding lifecycle
Corpus baselines (landed) ──────► D1–D4 evaluation harness
```

## 5. Risks and honest caveats

- **Finding-volume risk:** each new analysis multiplies output; without C1–C4 triage machinery, more analyses = more noise, not more value. The self-analysis audit already showed noise problems at 3 analyses.
- **Precision-overclaim risk:** A7/A8/F2-style engines produce the most impressive-sounding results and the easiest overclaims. The LT4 gate exists for exactly this reason.
- **Duplicate-catalog risk:** several ideas overlap existing entries (E3≈P3, B7 feeds P1/S4, C9≈P2, F5≈LT8/LT12, F6≈LT10). The planning synthesis marks overlaps rather than re-committing them.
- **Maintenance risk:** per-language error models (A9), macro expansion (B12), and concurrency (A11) each multiply per-frontend work — the eight-lowering pattern means every CFG-level extension is ~8 implementations.
- **This document is ideation, not commitment.** Every "Proposed" item needs a bounded probe and a decision record before roadmap promotion, per the dreaming-synthesis promotion rule.

## 6. Recommended probes (cheapest first)

1. **A5 spike:** implement definite-assignment on the Rust lowering only; measure findings on self + corpus pilot. (Days.)
2. **B1 spike:** project-level orphan detection over `strata entities` + call graphs on one corpus project. (Days.)
3. **C5 spike:** SARIF emitter over existing `diagnostic` + analysis facts. (Days.)
4. **A15 spike:** run `null-analysis` + `branch-pruning` per variant on a `#[cfg]`-heavy fixture; diff fact sets. (Week.)
5. **D1 spike:** hand-inject 20 known bugs into a corpus checkout; measure current recall. (Week — establishes the evaluation baseline everything else needs.)
6. **C6 spike:** parse one external tool's output (rustc JSON or ruff) into `diagnostic` facts. (Week.)

## 7. Relation to existing catalogs

- Overlaps marked inline: P2 (breakage surface ≈ C9), P3 (semantic merge ≈ E3), S2 (zombie tests ≈ B6/B8), S4 (workarounds ≈ B8), G4 (spec drift ≈ B13), LT1–LT13, D6, E1–E6.
- Net-new candidates not in any prior catalog: A5, A9, A12, A13, A15, B1, B2, B5, B9, B10, B14, B15, C1, C2, C3, C4, C5, C6, C7, C8, C10, C11, C12, D1–D4, E1, E2, E4, E5, E6, F1–F6.

## Related documentation

- [`../planning/project-dreaming-synthesis.md`](../planning/project-dreaming-synthesis.md) — prior ideation catalog (product/pain/ecology lens)
- [`../architecture/detection-capabilities.md`](../architecture/detection-capabilities.md) — current detection catalog this extends
- [`../planning/long-term-vision.md`](../planning/long-term-vision.md) — LT1–LT13 workstreams and gates
- [`../planning/near-term-phase-2.md`](../planning/near-term-phase-2.md) §2D — D6 analysis roadmap
- [`../decisions/analysis-orchestration.md`](../decisions/analysis-orchestration.md) — engine ordering rationale

## Evidence basis

Brainstorm conducted 2026-12-12 from `core/src` inventory (ANALYSES,
Fact variants, profiles, summaries), `docs/architecture/*`,
`docs/planning/*`, `docs/decisions/*`, and the dreaming reports.
No external research was conducted for this run; external-evidence
items are inherited from prior research notes and marked where relevant.
All ideas are speculative pending bounded probes.

## Last updated

2026-12-12
