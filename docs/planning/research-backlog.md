# Research Backlog

This document tracks external research questions that should be answered before Strata makes durable architectural or product decisions. It complements [`../research/README.md`](../research/README.md), which indexes completed notes, and [`integration-contracts.md`](integration-contracts.md), which records the contracts those answers should inform.

## Status labels

- **Answered:** a research note exists and the conclusion is recorded.
- **Partially answered:** useful evidence exists, but a decision still needs a focused follow-up.
- **Open:** no sufficient evidence has been gathered yet.
- **Deferred:** intentionally postponed until a later horizon or trigger.

> **Reconciliation note (2026-12-09):** statuses below were refreshed against
> the shipped workspace. Several questions previously marked Open or Partially
> answered are now resolved or advanced by *implementation* rather than a
> research note — the status reflects the remaining open decision, not whether
> related code exists.

## Near-term research

### Contract and schema questions

| Question | Status | Why it matters | Expected output |
|---|---|---|---|
| How should Strata represent entity identity, declarations, references, and unresolved/external symbols? | Partially answered | SCIP/Glean/Kythe research confirms the conceptual split, but Strata still needs its own canonical schema. | Entity/reference schema decision record and semantic-model fields. |
| How should provenance, assumptions, certainty, and derivation chains be represented in fact payloads? | Partially answered | The `Provenance` envelope now carries source_kind/revision/certainty/producer_version/derived_from plus `schema_version` and `FACT_SCHEMA_VERSION`; [`provenance-evidence-envelope.md`](../decisions/provenance-evidence-envelope.md) proposes the producer policy and deferrals; `evidence-first` promotion awaits acceptance. | Promote `evidence-first` once the envelope decision is accepted. |
| How should fact families be versioned and migrated? | Partially answered | `FACT_SCHEMA_VERSION`, a per-fact `schema_version` column, and the `PRAGMA user_version` migration registry exist; per-family payload migration rules and old-version fixture databases do not. | Migration framework completion and fixture strategy. |
| How should variants represent platform, toolchain, feature, generated-code, and user configuration dimensions? | Partially answered | Interchange schemas do not fully solve configuration sensitivity; compile DB/build manifests are key evidence. | Variant schema decision record. |
| What should the analysis-pass contract include for inputs, outputs, precision, cost, caching, and invalidation? | Answered | `core::passes` defines the full metadata contract (name/version, inputs, outputs, scope, precision, assumptions, budget, cache keys, invalidation deps, determinism, limitations) with the in-process `PASSES` registry; a scheduler is separate future work. | — (scheduler contract is the remaining piece) |
| How should diagnostics and known-unknowns be modeled? | Partially answered | `core::diagnostics::Diagnostic` and `diagnostic` facts exist; [`diagnostics-model.md`](../decisions/diagnostics-model.md) proposes payload v2 (rule IDs, evidence refs, coverage gaps); awaiting acceptance and producer rollout. | Diagnostic/explanation schema. |

### Frontend and language questions

| Question | Status | Why it matters | Expected output |
|---|---|---|---|
| Should TypeScript use tree-sitter-only, TypeScript Compiler API, language service, or a hybrid? | Answered | [`typescript-semantic-producer.md`](../research/typescript-semantic-producer.md): hybrid — tree-sitter baseline plus an optional compiler-backed producer hosted as a plugin subprocess on the TypeScript 7 API client (`typescript/sync`), emitting `strata-facts/1` with plugin provenance; TS 6/`tsserverlibrary` is a later fallback adapter only. Node remains opt-in. | [`typescript-semantic-producer.md`](../decisions/typescript-semantic-producer.md) (Proposed) |
| Should C/C++ prioritize compile DB import before parser expansion? | Answered | `compile_commands.json` parsing landed first (`strata compile-commands`, compile-command variant consumption); [`cpp-libclang-semantic-tier.md`](../research/cpp-libclang-semantic-tier.md) completes the libclang evaluation — viable optional producer via `clang-sys` runtime loading, corpus-gated spike per [`next-frontend-depth.md`](../decisions/next-frontend-depth.md), with documented C++ coverage ceilings (no template-instantiation traversal, thin non-type template args). | C++ tiering per `next-frontend-depth.md` (Proposed) |
| When should Java be added, and should it use tree-sitter plus optional JavaParser/JDT/javac semantics? | Answered by implementation | [`next-frontend-depth.md`](../decisions/next-frontend-depth.md) sequencing applied: Java landed as tree-sitter Tier 1–2 + `JavaProject` call graph + `java::cfg` CFG lowering (fixture `tests/fixtures/java-sample/`); optional compiler-backed semantics remain a corpus-gated spike candidate alongside the C++ libclang path. | — |
| Which package-manager/lockfile formats deserve first-class version facts? | Partially answered | `strata deps` covers Cargo.lock/poetry.lock/uv.lock/package-lock/yarn.lock-classic/pnpm-lock.yaml/bun.lock(JSONC)/Pipfile.lock/requirements.txt/go.sum; binary bun.lockb remains unsupported. | Lockfile parser priority list. |
| How should generated code and vendored dependencies be detected and excluded? | Answered | Header markers (`@generated`/`DO NOT EDIT`/`AUTOGENERATED`), `[scan] generated_dirs`, and `include_generated` are implemented; vendored-dir policy remains a corpus-manifest concern. | — |

### Storage, search, and query questions

| Question | Status | Why it matters | Expected output |
|---|---|---|---|
| Should entity/reference/search data be normalized tables, JSON facts, or both? | Partially answered | [`storage-normalization.md`](../decisions/storage-normalization.md) proposes JSON-canonical + per-query-pattern columns with corpus-measurement revisit triggers; awaiting acceptance. | Storage schema decision. |
| Is SQLite FTS5 sufficient for symbol/path/content search? | Partially answered | `search_fts` FTS5 + bm25 `strata search` is implemented with sanitized fallback; tokenizer choice and corpus-scale benchmarks remain. | Search benchmark plan and tokenizer choice. |
| What query API should CLI, plugins, LSP, and UI share? | Answered | [`structured-query-results.md`](../decisions/structured-query-results.md) (Accepted): `strata-result/1` envelope wraps all `--json` output with schema/params/snapshot/status/limitations/coverage/pagination; `strata-error/1` for failures; `--format json|text`; cursor pagination on `facts`/`callers`/`callees`/`search`/`reach`. | — |
| When is a materialized graph projection justified versus on-demand traversal? | Partially answered | `strata reach` (bounded recursive-CTE traversal) and endpoint indexes exist; materialized projections await corpus measurements. | Projection/invalidation policy. |
| Should Strata import/export SCIP, Glean-like facts, or other index formats? | Partially answered | External formats are useful adapters, not canonical models. | Interchange adapter design if a concrete consumer appears. |

### Plugin and execution questions

| Question | Status | Why it matters | Expected output |
|---|---|---|---|
| What trust levels and sandbox mechanisms are required before non-local plugins? | Partially answered | Protocol v1 is trusted-local only; research recommends WASM/WASmtime for sandbox-required plugins and container/gVisor for remote workloads. | Plugin trust model and WASM sandbox spike. |
| Should plugins run as subprocesses, WASM, containers, or a service? | Partially answered | Subprocesses remain trusted-local; WASM is preferred for sandbox-required plugins; containers/services are for remote-untrusted workloads. | Runtime isolation decision. |
| How should plugin-produced facts record inputs, versions, and trust? | Partially answered | [`plugin-payload-catalog.md`](../decisions/plugin-payload-catalog.md) proposes the provenance contract (`SourceKind::Plugin`, `plugin:<name>` producer, certainty reset, `trust:` assumption tag); awaiting acceptance. | Plugin provenance contract. |

## Mid-term research

### Editor and UI questions

| Question | Status | Why it matters | Expected output |
|---|---|---|---|
| Should Strata expose LSP first, a query service first, or both? | Partially answered | LSP research supports a project-aware `strata-lsp` over a structured query/fact service, complementing language servers rather than replacing them. | Interface decision record. |
| Which language servers/frontends should Strata complement rather than replace? | Open | rust-analyzer, clangd, tsserver, gopls, and JDTLS already solve editor navigation. | Interop strategy. |
| What graph projections and evidence views are useful at editor latency? | Open | UI must consume structured facts, not CLI text. | UI projection contracts. |
| How should uncertainty, unsupported constructs, and stale analysis be displayed? | Open | Strata's differentiator is explainability; UI must preserve it. | UX/diagnostic presentation model. |

### Corpus, scale, and reliability questions

| Question | Status | Why it matters | Expected output |
|---|---|---|---|
| What corpus manifest and benchmark format should be canonical? | Answered | [`corpus-manifest.md`](../decisions/corpus-manifest.md) is Accepted; `core::corpus` + `strata corpus`/`corpus run` implement the format, and `corpus/manifest.toml` pins nine enabled pilots plus three disabled candidates with baselines under `corpus/baselines/`. | — |
| Which real projects should be pilot targets per language? | Partially answered | Nine pilots cover all eight frontend families (ripgrep/redis/caddy/postgres Rust+Go+C, pytest Python, vscode TS, fmt C++, axios JS, gson Java); baselines recorded; corpus-scale search/perf benchmarks remain. | Corpus pilot plan + `corpus run` benchmark execution. |
| What are acceptable latency/memory budgets for editor, CLI, CI, and corpus profiles? | Partially answered | [`scale-budgets-and-large-project-handling.md`](../research/scale-budgets-and-large-project-handling.md) records peer-anchored order-of-magnitude budgets (corpus build minutes-scale, CLI sub-minute interactive, editor/ci deferred until a service surface exists). | `corpus run` measurements against the anchors; performance budget document. |
| How should indexing handle very large files, generated code, and monorepos? | Partially answered | [`scale-budgets-and-large-project-handling.md`](../research/scale-budgets-and-large-project-handling.md) records convergent peer rules: ~1–2MiB file-size cap with override, per-file analysis budget, generated-preamble detection beyond `DO NOT EDIT`, gitignore-syntax exclusions (Strata has `generated_dirs`/nested `strata.toml` but no size cap — `size_bytes` is recorded, unused). | `[scan] max_file_bytes` + skip-visibility diagnostic; generated-preamble patterns. |
| When should Strata add graph indexes, materialized projections, or analytics storage beyond SQLite/FTS5? | Partially answered | [`scale-budgets-and-large-project-handling.md`](../research/scale-budgets-and-large-project-handling.md) adds peer sizing anchors; explicit projection trigger criteria (deep/unbounded traversals, cross-family graph queries, measured corpus latency) are recorded in the search-substrate research note landing alongside this change. | Corpus measurements against the recorded triggers. |
| What failure/recovery semantics should long-running analysis services have? | Deferred | No daemon/service mode exists; recovery design is premature until an L5/service surface enters scope. | Revisit when service mode is proposed. |

### Security and release questions

| Question | Status | Why it matters | Expected output |
|---|---|---|---|
| How should build-script evaluation, plugin execution, and remote indexes be sandboxed? | Partially answered | Plugin research separates trusted-local subprocesses, WASM sandbox-required plugins, and container/gVisor remote workloads; build execution needs its own opt-in sandbox. | Security model decision. |
| What release/versioning policy should public payloads, schemas, and plugins follow? | Open | Needed before external consumers depend on Strata. | Compatibility policy. |
| Should Strata support signed plugins/packages or just local manifests? | Deferred | Depends on plugin ecosystem demand. | Packaging/security decision. |

## Long-term research

### Semantic platform questions

| Question | Status | Why it matters | Expected output |
|---|---|---|---|
| Which languages justify compiler-integrated frontends versus syntax/build evidence? | Partially answered | [`compiler-backed-semantic-extraction.md`](../research/compiler-backed-semantic-extraction.md) recommends tiered optional producers; corpus value still determines order. | Compiler-backend selection criteria. |
| Should Strata ingest external index formats as first-class evidence? | Partially answered | SCIP/Glean/Kythe are useful boundaries but not canonical models. | Interchange roadmap. |
| Which external code-intelligence adapter should be implemented first? | Open | Determines whether the first adapter is SCIP export/import, Glean-inspired predicates, or Kythe-style vocabulary. | Adapter selection decision. |
| What declarative rule language should express analyses without becoming a DSL trap? | Open | Needed for multi-hop/custom analysis at scale. | Rule-language design study. |
| How should workflow, resource, effect, and temporal behavior be modeled? | Open | Moves Strata from static structure to system behavior. | Representation research. |
| How much runtime evidence should enter the model, and how should it be privacy-safe? | Deferred | Could dramatically improve precision but changes trust/privacy assumptions. | Runtime-evidence feasibility study. |
| What historical identity/rename/change-tracking model is durable enough for longitudinal queries? | Partially answered | [`historical-entity-identity.md`](../research/historical-entity-identity.md) recommends confidence-scored entity-match facts; [`temporal-knowledge-graphs-and-longitudinal-software-intelligence.md`](../research/temporal-knowledge-graphs-and-longitudinal-software-intelligence.md) adds bitemporal fact metadata requirements. Matcher implementation remains open. | History/identity model. |
| What fact-level temporal schema should Strata use for valid time, system time, corrections, backfills, and matcher inference time? | Partially answered | Temporal KG research supports separating source revision, valid time, recorded/superseded time, and produced/matcher time. | Temporal fact schema decision. |
| Which high-assurance analyses are feasible without becoming unsound? | Deferred | Formal methods must preserve evidence and avoid overclaiming. | Formal-analysis boundary document. |

### Ecosystem and product questions

| Question | Status | Why it matters | Expected output |
|---|---|---|---|
| Should Strata become a CLI, service, editor platform, or library? | Answered | [`product-direction.md`](../decisions/product-direction.md): all surfaces — CLI first, LSP most long-term useful, library later, service on demand. | — |
| What is the minimum useful product: docs, bug finding, refactoring, architecture review, or change planning? | Partially answered | [`product-direction.md`](../decisions/product-direction.md) sets the wedge sequence (understanding → agent-facing → memory → change); the concrete first product surface still follows the query-contract and corpus gates. | Product strategy decision. |
| What agent-facing context surface should Strata expose first: query API, MCP tools/resources, repo-map payloads, or plugin payloads? | Partially answered | [`agent-facing-semantic-interfaces.md`](../research/agent-facing-semantic-interfaces.md) recommends transport-independent versioned tools/resources with MCP optional, but the product wedge remains open. | Agent API decision record. |
| What should Strata's first change-planning payload contain, and which codemod/refactoring systems should it interoperate with first? | Partially answered | [`automated-refactoring-and-change-planning.md`](../research/automated-refactoring-and-change-planning.md) recommends a structured change-plan/verification contract over a universal rewrite engine. | Change-plan schema and interoperability decision. |
| How should Strata handle proprietary code, secrets, and customer data? | Open | Important before hosted/service modes. | Privacy/security model. |
| Which external ecosystems should Strata integrate with first? | Open | Git/GitHub exists conceptually; LSP, SCIP, package registries, CI, and issue trackers are candidates. | Integration priority list. |
| How should Strata represent declared requirements, resolved lockfile/vendor dependencies, PURL package identity, SBOM imports/exports, and advisory evidence? | Partially answered | [`ecosystem-dependency-and-supply-chain-modeling.md`](../research/ecosystem-dependency-and-supply-chain-modeling.md) recommends layered package/dependency facts with PURL/SBOM/advisory adapters. | Package/dependency schema and adapter decisions. |

## Exploratory questions from project dreaming

The eight dreaming reports surfaced questions that are not yet roadmap commitments. They are tracked here so future probes have a research home; see [`project-dreaming-synthesis.md`](project-dreaming-synthesis.md) for the direction catalog and probe list.

| Question | Status | Why it matters | Expected output |
|---|---|---|---|
| How should coverage, unknowns, freshness/decay, calibration, and producer disagreement be represented in structured query results? | Open | D2/E1/E4/E6/P2/P6/S2 all depend on honest machine-readable uncertainty. | Coverage/diagnostics schema extension. |
| Can producer agreement/disagreement be measured reliably across frontends and analysis passes? | Open | Calibration and stereoscopic semantics are cheap only if disagreement is measurable. | Calibration/provenance schema. |
| What change-plan/fold/crease schema can make evidence-typed refactors reviewable without becoming a universal rewrite engine? | Open | G1/G2/I2 sit between understanding and write-capable change. | Change-plan contract decision. |
| How should spec/prose claims be represented as provenance-carrying facts and checked for drift? | Open | G4 links documentation intent to code without overclaiming. | Spec-claim fact family. |
| What loss-accounting schema best captures translation/distillation fidelity? | Open | I1–I6/G6/N2 need explicit loss budgets rather than vague quality claims. | Loss ledger schema. |
| Which AI-authorship/authorship-provenance signals are reliable enough for triage without overclaiming? | Open | N1/P4 timing depends on lower-bound, provenance-tagged signals. | Authorship provenance contract. |
| How should CRA/SSDF/AI-Act-style compliance evidence be mapped to Strata facts without becoming a compliance dossier prematurely? | Open | N5 is time-sensitive but evidence requirements are unsettled. | Compliance evidence mapping note. |
| Can anomaly/unknown-unknown reports be validated without drowning users in false positives? | Open | P6/N6 need anomaly baselines and precision discipline. | Anomaly evaluation method. |
| How should test intent, semantic rot, and fault-enforcing tests be represented and audited? | Open | S2 is grounded in real test-rot evidence but needs Strata-native facts. | Test-intent fact family. |
| What privacy-preserving boundary exists for behavioral, cognitive, runtime, hosted-memory, and business-rule directions? | Open | L3/P5/S1/S3/S5/S6 are high-value but easy to over-infer or surveil. | Privacy/consent model. |
| Which latent developer needs—workarounds, hidden coupling, zombie tests, ready-to-resume—are real enough to justify product work? | Open | S1–S6 require user research before technical commitment. | User-research protocol. |
| Can Strata model non-code substrates such as org processes, regulatory text, or knowledge artifacts without diluting the code core? | Open | N4 tests whether the substrate generalizes or remains code-specific. | Domain pilot decision. |
| How should corpus-scale dark matter and unknowns be surfaced responsibly? | Open | N6 risks aggregate overclaims and privacy leaks. | Corpus unknowns policy. |
| How should semantic merge/change-impact claims report precision, recall, and coverage rather than overclaiming? | Open | P2/P3 must respect CIA accuracy limits. | CIA evaluation method. |
| How should agent-facing context be budgeted, cited, and kept transport-independent across MCP/plugin/query surfaces? | Partially answered | D1/P1–P4/S6 extend the existing agent-interface research; product wedge remains open. | Agent context contract extension. |

## Completed or in-progress research notes

| Research note | Question | Status |
|---|---|---|
| [`../research/prior-art-open-source-projects.md`](../research/prior-art-open-source-projects.md) | Which mature systems map to Strata's milestones? | Answered |
| [`../research/programming-language-landscape.md`](../research/programming-language-landscape.md) | Which languages matter for implementation and frontend targets? | Answered |
| [`../research/real-world-corpus-projects.md`](../research/real-world-corpus-projects.md) | Which large projects should be corpus/benchmark targets? | Answered |
| [`../research/per-project-config-files.md`](../research/per-project-config-files.md) | Should Strata have project-local config files? | Answered |
| [`../research/git-github-integration.md`](../research/git-github-integration.md) | How should Strata integrate git/GitHub/CI/release workflows? | Answered |
| [`../research/code-intelligence-interchange-schemas.md`](../research/code-intelligence-interchange-schemas.md) | Should Strata align with SCIP, Glean/Angle, or Kythe? | Answered |
| [`../research/frontend-and-search-substrate-options.md`](../research/frontend-and-search-substrate-options.md) | Which frontend/search technologies should near-term work prioritize? | Answered |
| [`../research/lsp-and-editor-integration.md`](../research/lsp-and-editor-integration.md) | How should Strata expose editor functionality without duplicating language servers? | Answered |
| [`../research/plugin-and-build-sandboxing.md`](../research/plugin-and-build-sandboxing.md) | What sandboxing model should Strata use for untrusted plugins/build execution? | Answered |
| [`../research/compiler-backed-semantic-extraction.md`](../research/compiler-backed-semantic-extraction.md) | Which compiler-backed semantic extraction paths should Strata evaluate? | Partially answered |
| [`../research/historical-entity-identity.md`](../research/historical-entity-identity.md) | What identity model should Strata use across revisions, renames, and moves? | Partially answered |
| [`../research/agent-facing-semantic-interfaces.md`](../research/agent-facing-semantic-interfaces.md) | How should Strata expose semantic context to coding agents and MCP/LLM tools? | Partially answered |
| [`../research/automated-refactoring-and-change-planning.md`](../research/automated-refactoring-and-change-planning.md) | How should Strata support codemods/refactoring without becoming an unsafe universal rewriting engine? | Partially answered |
| [`../research/temporal-knowledge-graphs-and-longitudinal-software-intelligence.md`](../research/temporal-knowledge-graphs-and-longitudinal-software-intelligence.md) | How should Strata model time, history, and longitudinal software intelligence? | Partially answered |
| [`../research/ecosystem-dependency-and-supply-chain-modeling.md`](../research/ecosystem-dependency-and-supply-chain-modeling.md) | How should Strata model packages, dependencies, advisories, licenses, provenance, and supply-chain evidence? | Partially answered |
| [`../research/agent-development-support.md`](../research/agent-development-support.md) | What mechanisms should support AI agents developing the Strata repo itself (skills, hooks, permissions, subagents, env setup)? | Answered — first batch implemented 2026-12-11 (`.devin/` skills/hooks/config/agents + `environment.yaml`); deferred items tracked in the note's Project consequence |
| [`../research/typescript-semantic-producer.md`](../research/typescript-semantic-producer.md) | Which optional TypeScript semantic producer shape should Strata use (TS 6 API/tsserver vs TS 7 native API vs LSP vs tree-sitter-only)? | Answered — hybrid; plugin-subprocess producer on the TS 7 API client |
| [`../research/cpp-libclang-semantic-tier.md`](../research/cpp-libclang-semantic-tier.md) | Is libclang a viable optional C/C++ semantic producer for a Rust host, and what are its coverage limits? | Answered — viable, corpus-gated spike; coverage ceilings documented |

## Research sequencing rules

1. Answer questions that unblock the next implementation gate before starting speculative research.
2. Prefer primary sources: official docs, specifications, source code, and benchmark data.
3. Record uncertainty and date-sensitive facts in research notes.
4. Convert research conclusions into decision records when they change architecture.
5. Do not let research become a substitute for a small implementation spike when the question is mostly internal.
6. Revisit Deferred items when their trigger arrives; do not research them merely because they are interesting.

## Related documents

- [`master-plan.md`](master-plan.md)
- [`near-term-phase-2.md`](near-term-phase-2.md)
- [`mid-term-phase-3-4.md`](mid-term-phase-3-4.md)
- [`long-term-vision.md`](long-term-vision.md)
- [`integration-contracts.md`](integration-contracts.md)
- [`../research/README.md`](../research/README.md)

## Last updated

2026-12-11
