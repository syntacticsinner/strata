# Research Backlog

This document tracks external research questions that should be answered before Strata makes durable architectural or product decisions. It complements [`../research/README.md`](../research/README.md), which indexes completed notes, and [`integration-contracts.md`](integration-contracts.md), which records the contracts those answers should inform.

## Status labels

- **Answered:** a research note exists and the conclusion is recorded.
- **Partially answered:** useful evidence exists, but a decision still needs a focused follow-up.
- **Open:** no sufficient evidence has been gathered yet.
- **Deferred:** intentionally postponed until a later horizon or trigger.

## Near-term research

### Contract and schema questions

| Question | Status | Why it matters | Expected output |
|---|---|---|---|
| How should Strata represent entity identity, declarations, references, and unresolved/external symbols? | Partially answered | SCIP/Glean/Kythe research confirms the conceptual split, but Strata still needs its own canonical schema. | Entity/reference schema decision record and semantic-model fields. |
| How should provenance, assumptions, certainty, and derivation chains be represented in fact payloads? | Open | Every new producer will depend on this envelope. | Versioned provenance/evidence schema. |
| How should fact families be versioned and migrated? | Open | Phase 2 will add many producers; migration debt compounds quickly. | Migration framework and fixture strategy. |
| How should variants represent platform, toolchain, feature, generated-code, and user configuration dimensions? | Partially answered | Interchange schemas do not fully solve configuration sensitivity; compile DB/build manifests are key evidence. | Variant schema decision record. |
| What should the analysis-pass contract include for inputs, outputs, precision, cost, caching, and invalidation? | Open | Needed before scheduler/interprocedural analyses. | Analysis-pass metadata schema. |
| How should diagnostics and known-unknowns be modeled? | Open | UI, CLI, plugins, and concepts all need the same uncertainty vocabulary. | Diagnostic/explanation schema. |

### Frontend and language questions

| Question | Status | Why it matters | Expected output |
|---|---|---|---|
| Should TypeScript use tree-sitter-only, TypeScript Compiler API, language service, or a hybrid? | Partially answered | Determines whether Node tooling is optional or required for high-fidelity TS semantics. | Tiered frontend decision and adapter boundary. |
| Should C/C++ prioritize compile DB import before parser expansion? | Partially answered | Compile commands are the main portable source of flags/includes/defines. | Build-model importer plan and C++ tiering decision. |
| When should Java be added, and should it use tree-sitter plus optional JavaParser/JDT/javac semantics? | Partially answered | Java is valuable but should not precede TypeScript/C++ depth unless corpus evidence changes priority. | Java frontend decision record. |
| Which package-manager/lockfile formats deserve first-class version facts? | Open | Affects dependency/version variants and corpus realism. | Lockfile parser priority list. |
| How should generated code and vendored dependencies be detected and excluded? | Open | Real projects are full of generated/vendor files. | Generated-code policy and fact provenance rules. |

### Storage, search, and query questions

| Question | Status | Why it matters | Expected output |
|---|---|---|---|
| Should entity/reference/search data be normalized tables, JSON facts, or both? | Open | Determines query speed, migration complexity, and export fidelity. | Storage schema decision. |
| Is SQLite FTS5 sufficient for symbol/path/content search? | Partially answered | FTS5 plus recursive CTEs may cover near-term needs without a new service. | Search benchmark plan and tokenizer choice. |
| What query API should CLI, plugins, LSP, and UI share? | Open | Prevents UI/plugin surfaces from depending on text output. | Structured query/result contract. |
| When is a materialized graph projection justified versus on-demand traversal? | Open | Needed for editor responsiveness and corpus-scale analysis. | Projection/invalidation policy. |
| Should Strata import/export SCIP, Glean-like facts, or other index formats? | Partially answered | External formats are useful adapters, not canonical models. | Interchange adapter design if a concrete consumer appears. |

### Plugin and execution questions

| Question | Status | Why it matters | Expected output |
|---|---|---|---|
| What trust levels and sandbox mechanisms are required before non-local plugins? | Partially answered | Protocol v1 is trusted-local only; research recommends WASM/WASmtime for sandbox-required plugins and container/gVisor for remote workloads. | Plugin trust model and WASM sandbox spike. |
| Should plugins run as subprocesses, WASM, containers, or a service? | Partially answered | Subprocesses remain trusted-local; WASM is preferred for sandbox-required plugins; containers/services are for remote-untrusted workloads. | Runtime isolation decision. |
| How should plugin-produced facts record inputs, versions, and trust? | Open | Plugin facts must not bypass provenance rules. | Plugin provenance contract. |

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
| What corpus manifest and benchmark format should be canonical? | Open | Needed for comparable performance and coverage claims. | Corpus/evaluation schema. |
| Which real projects should be pilot targets per language? | Partially answered | Prior corpus research exists; pilots still need selection and baselines. | Corpus pilot plan. |
| What are acceptable latency/memory budgets for editor, CLI, CI, and corpus profiles? | Open | Prevents premature optimization and UI disappointment. | Performance budget document. |
| How should indexing handle very large files, generated code, and monorepos? | Open | Scale failures often come from edge cases, not average projects. | Large-project handling rules. |
| When should Strata add graph indexes, materialized projections, or analytics storage beyond SQLite/FTS5? | Open | Determines whether near-term storage is sufficient and when physical projections are justified. | Storage/scale decision record. |
| What failure/recovery semantics should long-running analysis services have? | Open | Needed before daemon/service mode. | Reliability design. |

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
| Should Strata become a CLI, service, editor platform, or library? | Open | Affects API, packaging, and operational complexity. | Product surface decision. |
| What is the minimum useful product: docs, bug finding, refactoring, architecture review, or change planning? | Open | Long-term ambition needs a focused wedge. | Product strategy decision. |
| What agent-facing context surface should Strata expose first: query API, MCP tools/resources, repo-map payloads, or plugin payloads? | Partially answered | [`agent-facing-semantic-interfaces.md`](../research/agent-facing-semantic-interfaces.md) recommends transport-independent versioned tools/resources with MCP optional, but the product wedge remains open. | Agent API decision record. |
| What should Strata's first change-planning payload contain, and which codemod/refactoring systems should it interoperate with first? | Partially answered | [`automated-refactoring-and-change-planning.md`](../research/automated-refactoring-and-change-planning.md) recommends a structured change-plan/verification contract over a universal rewrite engine. | Change-plan schema and interoperability decision. |
| How should Strata handle proprietary code, secrets, and customer data? | Open | Important before hosted/service modes. | Privacy/security model. |
| Which external ecosystems should Strata integrate with first? | Open | Git/GitHub exists conceptually; LSP, SCIP, package registries, CI, and issue trackers are candidates. | Integration priority list. |
| How should Strata represent declared requirements, resolved lockfile/vendor dependencies, PURL package identity, SBOM imports/exports, and advisory evidence? | Partially answered | [`ecosystem-dependency-and-supply-chain-modeling.md`](../research/ecosystem-dependency-and-supply-chain-modeling.md) recommends layered package/dependency facts with PURL/SBOM/advisory adapters. | Package/dependency schema and adapter decisions. |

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

2026-12-08
