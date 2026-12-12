# Long-Term Vision: Semantic Platform

This document plans Strata's post-Phase-4 direction. It is intentionally broader than the implementation roadmap: the roadmap tracks concrete work, while this document identifies the capabilities, research questions, product options, and integration contracts that should be prepared before ambitious features are attempted.

The long-term goal is not to make Strata "analyze everything." It is to make Strata a trustworthy, explainable platform for understanding how software is structured, configured, evolved, and—where evidence permits—how it behaves.

## Status labels

This document uses the planning labels from [`README.md`](README.md):

- **Implemented:** exists in the workspace today.
- **Planned:** intended work with a concrete prerequisite or next step.
- **Proposed:** direction worth considering, not yet committed.
- **Research needed:** requires external evidence or a focused spike before a decision.
- **Speculative:** exploratory; valuable only if it survives validation.

Most of this document is **Proposed**, **Research needed**, or **Speculative**. Nothing here should be read as a claim that the capability exists.

## Preconditions

Long-term work should not start merely because the calendar says Phase 4 ended. It should start when the prerequisites for the specific track are met.

Global prerequisites:

- Phase 2 contracts are stable: entity identity, provenance/evidence, fact schema versioning, semantic-model extensions, diagnostics, variants, build-model canonicalization, and analysis-pass metadata.
- Phase 3 interfaces consume structured query contracts rather than CLI text.
- Phase 4 corpus, performance, reliability, security, and release baselines exist for the supported language families.
- Public schemas have migration and compatibility policies.
- Plugin and build execution trust boundaries are explicit.

Track-specific prerequisites are listed under each direction below.

## North-star capabilities

If Strata succeeds long-term, it should be able to answer questions such as:

- What does this entity mean in this repository, under which configuration, and with what confidence?
- Why did Strata reach this conclusion, and what evidence would change it?
- What changes if this file, symbol, schema, build option, dependency, or configuration changes?
- Which workflows, services, artifacts, or external systems does this code participate in?
- How has this architecture, contract, or behavior evolved across revisions?
- Which claims are proven, inferred, assumed, or simply unknown?
- What should a developer or coding agent inspect before making a change?

The differentiator is not raw parser coverage. It is the combination of:

- evidence and provenance
- explicit uncertainty
- configuration variants
- cross-language relationships
- explainable concepts
- bounded but deep reasoning
- longitudinal comparison
- safe extensibility

## Long-term workstreams

### LT1 — Semantic depth through compiler-backed producers

**Status:** Research needed / Proposed.

Current state:

- Rust, Python, Go, C, C++, JavaScript, TypeScript, and Java have tree-sitter-based Tier 1–3-lite frontends.
- Canonical `SemanticFile` exists, but types, references, overloads, macros, templates, and compiler-backed semantics are mostly unmodeled.
- [`../research/compiler-backed-semantic-extraction.md`](../research/compiler-backed-semantic-extraction.md) recommends tiered compiler-backed producers rather than mandatory compiler dependencies.
- [`../research/code-intelligence-interchange-schemas.md`](../research/code-intelligence-interchange-schemas.md) recommends optional SCIP/Glean/Kythe-inspired boundaries, not external schemas as canonical models.

Proposed direction:

- Keep tree-sitter/syntax frontends as the universal baseline.
- Add build-evidence producers before expensive semantic extraction.
- Add optional compiler-backed producers per language where APIs are stable enough.
- Normalize compiler output into Strata entity, reference, type, diagnostic, variant, and provenance facts.
- Treat every backend as replaceable and provenance-tagged.

Candidate producer order, based on current research:

1. **Go:** `go/types`, `go/packages`, and `go/analysis`-style APIs are promising because package/type/analysis APIs are first-class.
2. **C/C++:** `compile_commands.json` first, then libclang-backed translation-unit extraction.
3. **Rust:** rustdoc JSON for public API/type/documentation facts; rust-analyzer-style internals only through a replaceable adapter if needed.
4. **TypeScript/JavaScript:** TypeScript Compiler API/VFS behind an optional adapter with explicit version pinning.
5. **Python:** Pyright/ty-style producers as optional semantic layers, not prerequisites for baseline analysis.
6. **Java/.NET:** JavaParser/JDT/javac or Roslyn-style APIs only after build-model support exists.

Prerequisites:

- Entity identity and semantic-model schema are versioned.
- Build models can represent toolchain/version/variant inputs.
- Corpus evidence shows which language gaps block useful analyses.
- Diagnostics can express "backend unavailable," "backend failed," and "backend approximation."

First useful spike:

- Pick one language with a stable API and a corpus pilot. Go or C/C++ compile-database extraction is the most plausible first spike because build evidence is already a near-term priority.
- Produce resolved references and type facts for a bounded subset, persisted as Strata facts with toolchain provenance.
- Compare against tree-sitter-only output on the same corpus pilot.

Success criteria:

- Compiler-backed facts coexist with syntax-only facts without silently replacing them.
- Results are reproducible for the same toolchain/version/configuration.
- Missing dependencies and backend failures produce structured diagnostics.
- At least one analysis or UI feature becomes materially more useful because of the backend.

Risks:

- Compiler APIs are version-sensitive and may be unstable.
- Build-integrated extraction may be expensive or impossible on incomplete projects.
- Public API exports may omit private/body-level details.
- Backend-specific facts can leak into the canonical model if boundaries are weak.

### LT2 — Representations for behavior, effects, and workflows

**Status:** Proposed / Research needed.

Current state:

- Implemented representations are primarily source, canonical semantic model, CFG/data-flow subset, build models, concepts, and semantic diff.
- Resource/effect, workflow, ecosystem, and historical models are proposed in [`../architecture/representations.md`](../architecture/representations.md) and [`../architecture/cross-language.md`](../architecture/cross-language.md).
- Cross-language boundary modeling is still vocabulary-level, not an implemented fact family.

Proposed direction:

Expand the semantic fabric only where a concrete question requires it:

1. **Effect/resource model**
   - Track I/O, allocation, locks, state mutation, network/file/process effects, and resource lifetimes.
   - Start with intraprocedural summaries, then bounded interprocedural summaries.
   - Distinguish explicit effects from inferred effects.
   - Use for leak detection, side-effect explanation, taint-like tracking, and architecture review.

2. **Workflow model**
   - Model cross-file, cross-language, cross-process, and cross-tool sequences.
   - Start with build/generated-code workflows, request handling, data pipelines, and deployment/config workflows.
   - Distinguish inferred workflows from observed/runtime workflows.

3. **Boundary model**
   - Represent artifacts, schemas, commands, environment variables, config keys, file formats, messages/events, generated source, external dependencies, and deployment units.
   - Connect source entities to boundary objects through typed mappings.

4. **Ecosystem model**
   - Model frameworks, libraries, protocols, package versions, service contracts, and common conventions.
   - External models must be versioned, sourced, and confidence-tagged.

Prerequisites:

- Analysis-pass contract exists.
- Interprocedural summary contract exists.
- Structured diagnostics and known-unknowns exist.
- Build model can represent commands, artifacts, environments, and generated outputs.
- Query layer can traverse typed relationships with bounds.

First useful spikes:

- **Effect spike:** choose one language and one resource class, such as file handles in C or goroutine/channel effects in Go, and produce explainable summaries.
- **Workflow spike:** model the vertical-slice-like generated-code pipeline or a small HTTP request path across two languages.
- **Boundary spike:** connect a schema/config file to generated code and downstream consumers with provenance.

Success criteria:

- New representations preserve language-specific detail in extensions rather than forcing a universal IR.
- Every inferred workflow/effect has evidence, assumptions, and known unknowns.
- At least one user-facing query can traverse from source to boundary/workflow and back to evidence.

Risks:

- Effect and workflow models can become vague ontology projects if not tied to concrete analyses.
- Runtime behavior cannot always be inferred statically; pretending otherwise would violate evidence-first principles.
- Ecosystem models require curation and versioning; stale models can mislead.

### LT3 — Declarative rules and custom analysis

**Status:** Research needed / Proposed.

Current state:

- Analyses are implemented in Rust.
- Concept definitions are executable TOML predicate tables, but they are not a general analysis language.
- Glean/Angle and CodeQL/Joern are important prior art for declarative fact/query systems.
- The research backlog asks what rule language can express analyses without becoming a DSL trap.

Proposed direction:

Before adding many hardcoded analyses, evaluate a declarative rule/query layer with these properties:

- Queries over canonical facts, entities, variants, and evidence.
- Recursive graph traversal with explicit bounds.
- Joins across fact families.
- Derived facts with provenance and invalidation dependencies.
- Clear separation between query logic and host-side validation.
- Versioned rule packages with tests and fixtures.

Candidate approaches to evaluate:

- **Datalog-like internal rule engine:** closest to Glean/Angle and recursive graph reasoning; risk is performance and complexity.
- **SQL/recursive-CTE queries:** pragmatic for SQLite-backed facts; weaker for rich graph semantics.
- **Domain-specific rule DSL:** easier UX but risks becoming a DSL trap.
- **Plugin/query hybrid:** keep trusted rules internal and expose plugin APIs for custom producers.

Prerequisites:

- Fact envelope and schema versioning are stable.
- Analysis-pass contract exists.
- Query API is structured and versioned.
- Provenance can represent derived facts and premise dependencies.

First useful spike:

- Implement one bounded recursive query, such as transitive callers/importers/build dependents, through the structured query API.
- Then express one simple custom analysis as data rather than Rust code.
- Measure readability, performance, and explainability before committing to a language.

Success criteria:

- Users can write or configure analyses without modifying Strata source.
- Every rule result carries evidence and assumptions.
- Rules are versioned, testable, and migratable.
- Performance is acceptable on corpus pilots.

Risks:

- A poor rule language can become unmaintainable or unsound.
- Recursive queries can explode without bounds and indexes.
- Declarative rules may be less precise than hand-written analyses; that must be explicit.

### LT4 — Deeper reasoning portfolio

**Status:** Proposed / Research needed.

Current state:

- Implemented analyses are intraprocedural CFG/data-flow analyses over documented subsets — thirteen engines including unused-variable/unreachable-block detection, branch pruning, interval analysis, and a documented-subset taint analysis.
- Remaining planned richer analyses: bounded interprocedural summaries, optional/null reasoning, resource/effect summaries, and bounded symbolic execution.
- Abstract interpretation beyond intervals, model checking, theorem proving, and statistical ranking remain proposed in [`../architecture/analysis-engines.md`](../architecture/analysis-engines.md).

Proposed direction:

Add deeper engines only after the evidence substrate can explain their results. Recommended order:

1. ~~**Unused/unreachable diagnostics** from existing CFG facts.~~ — landed (`unused-variables`, `unreachable-blocks` analyses).
2. ~~**Taint-like source-to-sink tracking** over a documented subset.~~ — landed (`taint-analysis`, `call_context` sink attribution on Rust `CallRecord`s only).
3. **Bounded interprocedural summaries** for constants, effects, and value provenance.
4. **Abstract interpretation** with named domains and explicit widening/precision reports.
5. **Bounded symbolic execution** for user-selected questions or high-value findings.
6. **Model checking/protocol analysis** only where an explicit finite model exists.
7. **High-assurance verification** only for selected contracts and critical components.
8. **Statistical ranking** only as prioritization, never as sole evidence.

Prerequisites:

- Stable function/variable/statement identity.
- Analysis profiles (`editor`, `cli`, `ci`, `corpus`, `deep`).
- Provenance that can express premises and confidence.
- Corpus baselines for false-positive/known-limitation tracking.
- Resource limits and cancellation.

First useful spikes:

- Taint-style tracking over a narrow source/sink definition in one language.
- Unreachable/unused diagnostics with evidence chains.
- A bounded interprocedural summary for one fact family.

Success criteria:

- Every deep result states precision, assumptions, and limitations.
- Approximate results are never presented as proofs.
- Performance is measured before enabling expensive modes by default.
- Diagnostics include evidence and suggested next inspection.

Risks:

- State explosion and false precision.
- Users may trust deep-sounding labels over evidence quality.
- Analysis cost can exceed value if introduced before corpus measurement.

### LT5 — Cross-language workflow and boundary intelligence

**Status:** Proposed.

Current state:

- Build models, generated-artifact mappings, call graphs, and concepts provide pieces of cross-language understanding.
- [`../architecture/cross-language.md`](../architecture/cross-language.md) proposes boundary vocabulary and workflow modeling, but it is mostly unimplemented.

Proposed direction:

Build a boundary/workflow fact layer that connects:

- source entities
- build targets and commands
- generated artifacts
- schemas/config files
- external dependencies
- services/processes
- messages/events
- deployment/runtime units where evidence exists

Example workflows to model first:

- schema/config → generator → generated code → consumers
- HTTP request → router → handler → service call → data store
- build target → artifact → container/package → deployment config
- CI job → build command → test artifact → report

Prerequisites:

- Canonical build-project model.
- Generated-artifact mappings beyond line heuristics.
- External dependency/version facts.
- Boundary vocabulary schema.
- Bounded graph queries and UI/LSP projections.

First useful spike:

- Model one generated-code workflow end-to-end with provenance and change impact.
- Then model one request/data workflow across two languages.

Success criteria:

- Users can ask "what depends on this schema/config/artifact" and receive evidence-backed answers.
- Boundary uncertainty is visible.
- Workflow inference is distinguishable from observed/runtime evidence.

Risks:

- Workflow inference can overclaim runtime behavior.
- External systems may be opaque; models must represent unknowns.
- Boundary vocabulary can become a taxonomy project unless tied to queries.

### LT6 — Longitudinal intelligence and historical identity

**Status:** Research needed / Proposed.

Current state:

- `core::diff` compares semantic snapshots between two revisions.
- Entity identity is currently snapshot-local (`file`/`function` style IDs).
- `integration-contracts.md` already separates entity keys from durable entity UIDs.
- [`../research/historical-entity-identity.md`](../research/historical-entity-identity.md) recommends a confidence-scored, phased entity-match model rather than guaranteed identity.
- [`../research/temporal-knowledge-graphs-and-longitudinal-software-intelligence.md`](../research/temporal-knowledge-graphs-and-longitudinal-software-intelligence.md) recommends separating source revision, valid time, system/recorded time, and inference/produced time.
- The research backlog asks what historical identity/rename/change-tracking model is durable enough for longitudinal queries.

Proposed direction:

Long-term history should support:

- semantic diffs across many revisions
- entity rename/move tracking
- architectural drift detection
- concept evolution
- regression and change-impact analysis
- historical queries such as "when did this contract first appear?"
- agent-facing change planning with evidence

Candidate identity signals:

- entity key within a snapshot
- content/context fingerprints
- symbol path and qualified name
- signature/type shape
- call/reference neighborhood
- file history and move detection
- human-confirmed renames

The historical identity research recommends treating entity UIDs as inferred, confidence-scored links rather than guaranteed identities. Exact entity-key matches are the strongest automatic signal; file moves, Git rename detection, structural/content hashes, qualified names, and reference neighborhoods are supporting signals; human confirmation can strengthen or override a match. Names alone and content hashes alone are never sufficient.

Long-term history should store explicit entity-match facts with:

- source and target entity keys
- match type (`unchanged`, `modified`, `renamed`, `moved`, `split`, `merged`, `added`, `deleted`, or `ambiguous`)
- confidence/score
- feature evidence used
- counterevidence and ambiguity notes
- revision pair and configuration context
- matcher name/version and cache/invalidation inputs
- provenance linking to the snapshots and matcher inputs
- valid-time and system-time/recorded-time metadata where facts can be corrected, backfilled, or superseded

Prerequisites:

- Entity identity contract is stable.
- Provenance supports derivation links and confidence.
- Semantic snapshots are versioned.
- Storage/query supports historical comparisons without excessive duplication.

First useful spike:

- Extend `strata diff` beyond two arbitrary directories to a small revision chain.
- Track one entity family across a rename and a signature change.
- Store match confidence, evidence, counterevidence, and matcher version for each historical link, using a future `entity_match`/`entity_uid` fact family only after the entity-key schema is stable.
- Represent ambiguous, split, and merged candidates explicitly rather than forcing one-to-one links.

Success criteria:

- Ambiguous matches are explicit.
- Historical queries are bounded and explainable.
- Entity UIDs never silently merge unrelated entities.
- Longitudinal results distinguish observed history, inferred continuity, corrected/backfilled facts, and external evidence.
- Temporal queries expose valid time, system/recorded time, and inference time rather than collapsing them into one timestamp.
- Matcher versioning participates in cache keys and fact provenance.

Risks:

- Identity matching is inherently approximate.
- Storing every revision can become expensive; materialized projections need careful invalidation.
- Rename/refactor inference can mislead if confidence is hidden.
- Reference/call-neighborhood similarity can reinforce earlier wrong matches if used iteratively without safeguards.
- Git rename detection, structural hashes, and fuzzy similarity are heuristic inputs, not identity authorities.

### LT7 — Optional runtime and dynamic evidence

**Status:** Deferred / Speculative.

Current state:

- Strata is static-analysis-first.
- Generated-artifact mappings are heuristic and not runtime-verified.
- The master plan asks how much runtime evidence, if any, should enter the model.

Proposed direction:

Treat runtime evidence as an optional, explicitly separated evidence class—not as ground truth and not as a default dependency.

Possible evidence sources:

- user-supplied traces or test outputs
- coverage data
- observability spans/logs where privacy permits
- sanitizer or dynamic-analysis reports
- controlled benchmark runs
- explicit user contracts and environment assumptions

Potential uses:

- validate static workflow hypotheses
- distinguish observed behavior from inferred behavior
- improve taint/effect precision for selected questions
- support change-impact analysis for operational behavior

Prerequisites:

- Privacy/security model for runtime data.
- Provenance that distinguishes runtime-observed, user-supplied, inferred, and static facts.
- Runtime evidence must not leak secrets or proprietary data into durable artifacts.
- Clear consent and redaction policies.

First useful spike:

- Ingest one privacy-safe, user-supplied trace format for a fixture project.
- Compare static workflow predictions against observed events.
- Record mismatches as diagnostics/unknowns, not silent corrections.

Success criteria:

- Runtime facts are optional and provenance-tagged.
- Redaction and privacy controls are explicit.
- Runtime evidence improves at least one analysis without making static mode dependent on it.

Risks:

- Privacy and data-retention complexity.
- Runtime traces may be unrepresentative or incomplete.
- Dynamic evidence can create false confidence if treated as complete.
- Operational integration can balloon scope.

### LT8 — Ecosystem models and external dependencies

**Status:** Proposed / Research needed.

Current state:

- External dependencies are mostly unresolved call targets or manifest metadata.
- Cross-language boundary modeling is proposed.
- Prior research identifies package ecosystems, external index formats, and library/framework models as future concerns.
- [`../research/ecosystem-dependency-and-supply-chain-modeling.md`](../research/ecosystem-dependency-and-supply-chain-modeling.md) recommends layered dependency facts: declared requirements, resolved versions, PURL package identity, project usage, and external evidence.

Proposed direction:

Build versioned external models for:

- standard libraries and common frameworks
- package registries and version compatibility
- protocols and schemas
- service/API contracts
- security advisories or deprecation data where appropriate
- generated-code toolchains
- SBOM/license/provenance evidence where useful

Dependency facts should distinguish declared requirements from resolved lockfile/vendor versions, direct/transitive/bundled relations, PURL-compatible package identity, and external advisory/license/SBOM evidence. PURL should be the preferred external package identity boundary; CycloneDX/SPDX should be versioned import/export adapters rather than canonical models; OSV/deps.dev-style advisories and scores are evidence with provenance, not vulnerability verdicts.

External models should include:

- source and version
- applicability constraints
- confidence/certainty
- known limitations
- relationships to Strata entities

Prerequisites:

- Variant/toolchain/version model is mature.
- Entity identity can reference external symbols.
- Provenance can represent third-party/community/user-authored models.
- Trust levels distinguish official, community, inferred, and user-supplied models.

First useful spike:

- Model one external dependency family, such as Cargo/npm/Go package boundaries with declared-vs-resolved facts and one PURL mapping.
- Use it to resolve currently unresolved calls, improve concept evidence, or produce a dependency evidence report.

Success criteria:

- External models are versioned and sourced.
- Declared requirements are never confused with resolved versions or actual project usage.
- Missing/stale models produce unknowns rather than guesses.
- At least one analysis becomes more precise without hardcoding project-specific assumptions.

Risks:

- Ecosystem models require maintenance.
- External data may be incomplete, proprietary, or rapidly changing.
- Over-reliance on external models can hide Strata's own uncertainty.

### LT9 — Product surfaces and agent-facing interfaces

**Status:** Proposed.

Current state:

- CLI is the only user-facing interface.
- LSP and graph explorer are planned but not implemented.
- Plugin protocol v1 exists for trusted-local plugins.
- `strata-result/1`/`strata-error/1` structured envelopes cover every `--json` command, but they are not yet the universal query API (no general entity lookup, diagnostics, or change-impact result models).
- [`../research/agent-facing-semantic-interfaces.md`](../research/agent-facing-semantic-interfaces.md) identifies MCP, repo maps, code-graph context engines, and budgeted agent tools as the relevant external pattern space.
- [`../research/automated-refactoring-and-change-planning.md`](../research/automated-refactoring-and-change-planning.md) recommends that Strata plan, evidence, and verify changes while specialized codemod/language tools perform syntax-directed edits.

Proposed direction:

Long-term product surfaces should consume the same structured model:

- CLI for batch and scripting
- LSP/editor for interactive navigation and diagnostics
- graph explorer/web UI for architecture and evidence exploration
- query API/service for integrations
- plugin/agent APIs for coding agents and external tools
- possible hosted/read-only project reports if privacy/security justify them

Agent-facing interfaces should be transport-independent first, with MCP as an optional transport rather than the canonical model. The surface should provide:

- context resources: project overview, budgeted repository map, entity cards, concept evidence, diagnostics, coverage, and semantic diffs
- agent tools/queries: `explain_entity`, `entity_impact`, bounded callers/callees/neighbors, `concept_evidence`, `coverage_report`, `semantic_diff`, `change_plan`, `verify_change`, `history_query`, `generated_code_trace`, and `external_dependency_context`
- workflow prompts/templates for pre-change impact review, evidence-backed refactoring, generated-code navigation, architecture drift, and PR/change summaries
- explicit context modes: pinned snapshot, live workspace, and labeled hybrid results

Agent-facing opportunities:

- impact analysis before edits
- evidence-backed refactoring and change plans
- generated-code navigation
- architecture drift reports
- test/verification suggestions
- semantic diff summaries for PR review
- budgeted repo-map/context bundles for coding agents
- MCP-compatible tools/resources for hosts that support the protocol

Prerequisites:

- Structured query/result contracts.
- Stable entity IDs and evidence links.
- Agent context contract covering modes, budgets, citations, and trust.
- Performance budgets.
- Security/privacy model for any hosted, remote, or agent-facing use.
- Clear product wedge: documentation, bug finding, refactoring, architecture review, or change planning.

First useful spike:

- Expose a bounded `explain_entity` or `entity_impact` query as structured JSON and optionally as a plugin payload.
- Prototype a minimal MCP resource/tool wrapper only after the underlying query contract is stable.
- Validate whether agents need pinned snapshot context, live buffer context, or both.
- Measure whether budgeted entity cards/repo maps reduce context use versus raw file snippets.

Success criteria:

- External consumers never parse human-readable CLI text.
- Agent-facing answers include evidence, confidence, variants, context mode, and limitations.
- Agent context is budgeted, ranked, and citation-linked rather than an unbounded dump.
- MCP annotations or host trust are never treated as enforcement.
- Product surfaces do not become the canonical data model.

Risks:

- Product scope can expand faster than semantic depth.
- Hosted/service modes introduce privacy, auth, and operational complexity.
- Agent integrations may encourage overconfident automation unless evidence is mandatory.
- Context bundles can leak sensitive source text or amplify prompt-injection content if not redacted and provenance-labeled.
- MCP/tool ecosystems evolve quickly; Strata must keep canonical schemas independent of any one transport.

### LT10 — Assurance, formal methods, and high-confidence analysis

**Status:** Deferred / Speculative.

Current state:

- Static analyses are heuristic or bounded.
- No contracts, theorem proving, model checking, or formal verification exists.
- Architecture docs explicitly warn against universal theorem proving and unsound claims.

Proposed direction:

Explore high-assurance analysis only for selected domains:

- user-supplied preconditions/postconditions/invariants
- critical algorithms and protocols
- state machines with explicit finite models
- memory/resource safety in supported language subsets
- transformations that preserve declared semantics

Candidate external ecosystems to evaluate later:

- deductive verifiers and contract languages
- bounded model checkers
- SMT/constraint solvers
- language-specific verifiers such as Rust-focused tools
- proof assistants for extracted critical components

Prerequisites:

- User-supplied contract model.
- Strong provenance and certainty labels.
- Clear distinction between proof, bounded check, inference, and heuristic.
- Corpus or domain where assurance value justifies cost.

First useful spike:

- Pick one tiny critical component and one externally maintained verifier.
- Ingest its results as Strata facts with tool/version/proof-status provenance.
- Do not attempt to build a verifier inside Strata initially.

Success criteria:

- Strata can distinguish proven, bounded-checked, inferred, and unknown claims.
- External verifier failures and assumptions are visible.
- No high-assurance label is applied to heuristic results.

Risks:

- Formal methods are expensive and language/domain-specific.
- Overclaiming assurance would damage trust.
- Toolchain integration can be brittle.

### LT11 — Interoperability and external evidence boundaries

**Status:** Proposed / Research needed.

Current state:

- Strata has canonical `SemanticFile`/fact models and JSON fact export/import.
- No SCIP/Glean/Kythe import or export adapter exists.
- [`../research/code-intelligence-interchange-schemas.md`](../research/code-intelligence-interchange-schemas.md) recommends optional interchange boundaries rather than adopting external schemas as canonical.
- [`../research/historical-entity-identity.md`](../research/historical-entity-identity.md) shows external symbol identity needs its own rules.

Proposed direction:

- Keep Strata schemas authoritative.
- Add versioned adapters for external code-intelligence formats only when a concrete consumer or evidence source exists.
- First candidates:
  - `scip-export` to project Strata entities/references for SCIP-compatible tools
  - `scip-import` to ingest external definitions/references as evidence-bearing facts
  - Glean-inspired predicate/fact-family naming and query design
  - Kythe-style anchor/node/edge vocabulary for source locations, semantic entities, and typed relationships
- Represent external symbols, unresolved references, and imported facts with explicit provenance, trust level, schema version, and coverage limits.
- Use external indexes to fill gaps, not to silently override Strata's own evidence.

Prerequisites:

- Semantic-model schema versioning is stable.
- Declarations, references, diagnostics, and external/unresolved symbols are first-class.
- Provenance can represent third-party/imported evidence.
- Entity identity distinguishes local, generated, external, and imported symbols.
- A concrete consumer or corpus need justifies each adapter.

First useful spike:

- Map one bounded Strata fixture project into a SCIP-compatible document.
- Import one small external SCIP index as reference facts and compare coverage against Strata's native frontends.

Success criteria:

- External formats never become the canonical model.
- Imported facts carry source, version, trust, and uncertainty.
- Round-trip or import/export tests preserve evidence and coverage limits.
- At least one real workflow benefits from interoperability.

Risks:

- External schemas evolve and may not map cleanly to variants/provenance.
- Imported indexes can create false precision if coverage is hidden.
- Adapter maintenance can exceed value without a concrete consumer.
- Entity identity mismatches can corrupt references if external symbols are forced into local rules.

### LT12 — Trust, sandboxing, and secure extensibility

**Status:** Proposed / builds on mid-term M7.

Current state:

- Plugin protocol v1 is trusted-local process isolation, not a security boundary.
- Build-model parsing is static; optional build execution does not exist.
- [`../research/plugin-and-build-sandboxing.md`](../research/plugin-and-build-sandboxing.md) recommends `trusted-local`, `sandbox-required`, and `remote-untrusted` trust tiers.
- WASM/WASmtime is the preferred near-term mechanism for sandbox-required plugins; gVisor/container isolation fits remote workloads or native build execution.

Proposed direction:

- Evolve plugin and tool execution along explicit trust tiers rather than treating all plugins alike.
- Keep protocol v1 trusted-local.
- Add capability-limited WASM/WASmtime plugins before downloaded/community plugins.
- Add isolated build execution only as an explicit opt-in with audit records.
- Defer remote-untrusted plugin services until a concrete use case and privacy/security model exist.
- Apply the same trust model to external indexes, remote caches, hosted services, and agent-facing APIs.

Prerequisites:

- Trust taxonomy and capability vocabulary are documented.
- Payload validation, provenance, resource limits, and audit logging exist.
- Security tests cover malicious fixtures.
- Mid-term M7 gates are met before non-local execution is advertised.

First useful spike:

- Implement one WASM/WASmtime plugin behind the same payload concepts as a trusted-local example plugin.
- Prove capability imports can provide facts/query access without ambient filesystem or network access.

Success criteria:

- Untrusted plugins cannot run under trusted-local semantics.
- Every executable payload declares trust level, capabilities, resource limits, and provenance.
- Build execution is opt-in, isolated, network-denied by default, and auditable.
- Remote execution remains deferred until privacy, auth, retention, and incident response are designed.

Risks:

- WASM adds dependency/build complexity and may not fit every plugin language.
- Capability design can become either too weak to be useful or too broad to be safe.
- Sandboxed execution can still produce malicious or misleading outputs; validation remains host-side.
- Remote services introduce privacy, auth, abuse, and operational risk.

### LT13 — Storage, indexing, and analytics at scale

**Status:** Proposed / Research needed.

Current state:

- `FactStore` is SQLite-backed with typed facts, provenance, variants, export/import, content-addressed command caches, normalized lookup columns/indexes, an FTS5 `search_fts` index (`strata search`), and bounded recursive-CTE call-graph reachability (`strata reach`).
- Architecture docs propose immutable content-addressed artifacts, normalized relational storage, graph indexes, search indexes, analytics storage, object storage, and a logical fact-store routing layer.
- SQLite FTS5 and recursive CTEs are implemented for search/reach; corpus baselines exist for nine pilots but do not yet prove where they stop being sufficient at larger scale.

Proposed direction:

- Preserve one logical fact/query model while allowing physical storage projections to evolve.
- Prefer measured transitions:
  1. normalized tables and indexes inside SQLite
  2. FTS5/search projections for identifiers, paths, docs, and content
  3. materialized graph/reachability projections for hot traversals
  4. content-addressed snapshot/artifact storage for history and reproducibility
  5. columnar/analytics storage only for cross-project or longitudinal metrics
- Treat every projection as rebuildable and invalidatable; canonical facts remain authoritative.
- History storage should be append-only/supersession-based, with current and time-window views materialized only as rebuildable projections.
- Temporal indexes should support bounded valid-time and system-time queries without making every historical fact a separate heavyweight artifact.
- Add history storage only after entity-match and temporal fact contracts exist.

Prerequisites:

- Fact/schema versioning and migration policies are stable.
- Structured query contracts exist.
- Corpus benchmarks define latency, memory, and coverage budgets.
- Invalidation dependencies are explicit for every materialized projection.

First useful spike:

- Benchmark SQLite FTS5 plus recursive CTEs against a corpus pilot for symbol/path/content search and bounded graph traversal.
- Add one normalized entity/reference table or materialized projection only if measurements justify it.

Success criteria:

- Editor, CLI, CI, and corpus profiles have measured budgets.
- Large queries are bounded and report truncation.
- Projections can be rebuilt from canonical facts.
- No graph database, search service, or analytics warehouse is added without a measured bottleneck.

Risks:

- Premature distributed systems can dwarf the actual query problem.
- Materialized projections can drift if invalidation is incomplete.
- Storage duplication can make migration and export semantics harder.
- Analytics features can encourage aggregate overclaims if provenance is lost.

## Cross-cutting long-term contracts

The following contracts must mature before or alongside the workstreams above:

1. **Entity identity:** snapshot-local keys plus optional durable UIDs backed by confidence-scored, evidence-bearing entity matches.
2. **Evidence envelope:** certainty, provenance, assumptions, derivation links, trust level.
3. **Fact schema versioning:** migrations, export/import, unknown-field policy.
4. **Semantic model extensions:** references, types, diagnostics, qualified names, language-specific payloads.
5. **Variant model:** platform, toolchain, feature, environment, generated-code, and user configuration dimensions.
6. **Build-project model:** canonical targets/artifacts/commands/variants across build systems.
7. **Analysis-pass contract:** inputs, outputs, precision, cost, cache key, invalidation, determinism.
8. **Query/result schemas:** structured, bounded, versioned, transport-independent.
9. **Diagnostic model:** stable IDs, severity, certainty, evidence, related entities, limitations.
10. **Plugin payload catalog:** versioned schemas and trust levels.
11. **Corpus/evaluation format:** comparable baselines and known limitations.
12. **History model:** revision snapshots, bitemporal fact metadata, confidence-scored entity matching, rename/move/split/merge evidence, ambiguity, and human overrides.
13. **Runtime evidence contract:** optional, privacy-safe, provenance-separated dynamic facts.
14. **External model contract:** versioned third-party knowledge with source/confidence.
15. **Interchange adapter contract:** external index formats remain versioned adapters with provenance, trust, and coverage limits.
16. **Trust/security contract:** explicit trust tiers, capabilities, sandbox requirements, resource limits, and audit provenance.
17. **Storage/scale contract:** one logical fact model over rebuildable physical projections with measured invalidation.

See [`integration-contracts.md`](integration-contracts.md) for the detailed contract list.

## Suggested long-term sequencing

This is not a fixed phase plan. It is a dependency-informed order of tracks:

```text
Contract maturity + corpus baselines
        |
        +--> semantic depth via compiler-backed producers
        |
        +--> analysis orchestration + richer data-flow/effects
        |
        +--> declarative rules/custom analyses
        |
        +--> workflow/boundary/ecosystem models
        |
        +--> longitudinal history and semantic diff at scale
        |
        +--> storage/index/query scale as benchmarks require
        |
        +--> interoperability adapters when concrete consumers appear
        |
        +--> secure extensibility before non-local plugins/build execution
        |
        +--> optional runtime evidence and agent-facing APIs
        |
        +--> high-assurance verification for selected domains
```

Recommended principles:

- Do not add a new representation until a concrete query or analysis needs it.
- Do not add a compiler backend until build evidence and identity contracts are stable.
- Do not add a rule language until derived-fact provenance and invalidation are proven.
- Do not add runtime evidence until privacy and trust boundaries are explicit.
- Do not add formal-method claims until the certainty model can distinguish proof from inference.
- Do not add external index schemas as dependencies until canonical provenance and coverage can preserve them.
- Do not add non-local plugin/build execution before trust tiers, capabilities, limits, and audit logs exist.
- Do not add physical storage engines until logical contracts and corpus benchmarks justify them.
- Prefer one excellent deep capability over many shallow integrations.

## Ambitious but plausible ideas

These are speculative directions that could differentiate Strata if validated:

- **Semantic change planner for coding agents:** answer "what will this edit affect?" with evidence-backed blast radius, variant coverage, generated-code impact, and suggested verification.
- **Architecture fitness functions:** define executable architecture rules over concepts, dependencies, variants, and boundaries; track drift over time.
- **Generated-code round-trip navigator:** move from generated artifact to generator input, configuration, schema, and downstream consumers with full provenance.
- **Contract inference and verification:** infer candidate contracts at module/service boundaries, let users confirm them, and check them where possible.
- **Semantic supply-chain diff:** compare dependency, protocol, schema, and API changes across versions with evidence.
- **Bitemporal code memory:** answer "what did the code say at revision X?" separately from "what did Strata believe or infer at time Y?" with valid-time, system-time, confidence, and provenance.
- **Verified change orchestrator:** combine impact analysis, codemod/assist execution, tests, builds, and semantic diff checks into approval-gated migration workflows.
- **Semantic context server for agents:** expose budgeted repo maps, entity cards, evidence bundles, and change plans through MCP-compatible tools/resources while keeping Strata schemas canonical.
- **Ecosystem evolution atlas:** track dependency, advisory, license, protocol, and API drift across versions and projects with provenance and confidence.
- **Architecture immune system:** combine fitness functions, drift detection, blast-radius analysis, and verified refactoring suggestions into continuous architecture health signals.
- **Counterfactual explorer:** answer bounded "what breaks if this dependency/API/entity changes?" questions using evidence and explicit unknowns.
- **Why-does-this-fail explainer:** connect build failure, analysis finding, runtime trace, or test failure back to source/config/generated-code causes where evidence exists.
- **Cross-repository workflow model:** model monorepo/polyrepo boundaries, package versions, and service contracts without pretending to own runtime truth.
- **Natural-language-to-structured-query layer:** let users ask questions, but always render inspectable structured results and evidence.

Each idea needs a small spike, a user need, and a clear evidence model before becoming a roadmap item.

## Exploratory directions from project dreaming

The eight 2026-12-09 dreaming reports are synthesized in [`project-dreaming-synthesis.md`](project-dreaming-synthesis.md). They do not add committed workstreams; they identify candidate clusters that map onto the LT tracks above:

- **Epistemic honesty:** coverage maps, calibration, freshness/decay, producer disagreement, self-health, and unknown-unknown reports (D2, E1, E4, E6, P2, P6, S2).
- **Agent-facing evidence and decision support:** evidence brokers, estimation inputs, semantic merge preview, AI-code triage, and budgeted context (D1, P1, P3, P4, S6).
- **Change safety and verification:** semantic diff/referee, evidence-typed change plans, folds, spec drift, and loss accounting (D5, G1–G4, I2, I6, P2).
- **Longitudinal and ecological memory:** paleontology, intent, epidemiology, sediment/fire/sandpile framings, shearing layers, and knowledge ark (D4/D6, E2/E5, L1/L2/L6, N2/N3).
- **Boundary, ecosystem, and compliance:** holobiont/hidden coupling, general substrate, CRA/SSDF mapping, dark matter, and business rules (G5, L3/L5, N4–N6, S3/S5).
- **Translation and heritage:** subtitles, transcreation, back-translation, false friends, language nests, loss ledger, distillate, and post-source authorship (I1–I6, G6, N1/N2).
- **Latent and behavioral needs:** behavioral surface, proprioception, runtime-informed semantics, comprehension illusion, zombie tests, workarounds, and ready-to-resume context (L3/L4, P5, S1–S6).

Promotion rule: a direction leaves this section only through a decision record after a bounded probe; the synthesis catalogs probes and dependencies.

A second ideation pass on 2026-12-12 focused on *analytical capability extensions* (deeper reasoning engines, new analysis targets, finding lifecycle, evaluation harnesses) rather than product/pain directions; its distilled catalog is [`capability-extensions.md`](capability-extensions.md) (brainstorm report: [`../reports/capability-extension-brainstorm-2026-12-12.md`](../reports/capability-extension-brainstorm-2026-12-12.md)). Same promotion rule applies.

## Product strategy questions

Long-term ambition needs a focused wedge. Candidate minimum useful products:

- **Architecture review:** explain roles, boundaries, variants, and drift.
- **Change planning:** impact analysis and evidence-backed refactoring/migration plans.
- **Bug/risk triage:** prioritize findings with provenance and uncertainty.
- **Documentation generation:** produce navigable, evidence-linked documentation.
- **Developer knowledge graph:** symbol/reference/concept exploration across languages.
- **Agent semantic API:** machine-readable project understanding for coding agents.

The dreaming reports sharpen two product forks: whether the first wedge is understanding/explanation or decision support/change planning, and whether Strata remains read-only evidence or eventually plans/verifies changes. These should be decided before promoting P1–P4, G1–G2, or D1 beyond research.

These are not mutually exclusive, but trying to make all of them first-class too early will dilute the semantic substrate.

## Decision gates

### Gate LT-A: before compiler-backed producers

- Entity identity and semantic schema versions exist.
- Build evidence can supply toolchain/version/variant inputs.
- Corpus pilot demonstrates the need.
- Diagnostics express backend availability/failure/approximation.

### Gate LT-B: before declarative rules

- Fact envelope, provenance, and invalidation dependencies are stable.
- Structured query API exists.
- Derived facts can record premises.
- Performance bounds are defined.

### Gate LT-C: before workflow/boundary/ecosystem models

- Canonical build-project model exists.
- Generated-artifact mappings are more than line heuristics.
- External dependency/version facts exist.
- Query layer supports bounded typed traversal.

### Gate LT-D: before runtime evidence

- Privacy/security model exists.
- Runtime facts have a separate provenance/trust class.
- Redaction and retention policies are documented.
- A concrete static-analysis question benefits from observed evidence.

### Gate LT-E: before high-assurance claims

- User contracts exist.
- Certainty/proof labels exist.
- External verifier integration is isolated.
- The domain is small enough to validate.

### Gate LT-F: before hosted/service/agent platform

- Public schema/version policies exist.
- Security sandboxing is proven for untrusted workloads.
- Privacy model for proprietary code exists.
- Product wedge is chosen.
- Operational costs are justified by measured demand.

### Gate LT-G: before external index import/export

- Semantic-model schema versioning is stable.
- Declarations, references, diagnostics, and external/unresolved symbols are first-class.
- Provenance can represent imported/third-party evidence and coverage limits.
- Adapter fixtures and round-trip/import tests exist.
- A concrete consumer or corpus need justifies the adapter.

### Gate LT-H: before non-local plugin/build/remote execution

- Trust taxonomy, capability vocabulary, payload validation, resource limits, and audit logging exist.
- Security tests cover malicious fixtures.
- A WASM/WASmtime spike exists for sandbox-required plugins.
- Container/gVisor/VM isolation is designed for remote-untrusted workloads.
- Network/filesystem policy and privacy model are explicit.

## Open questions

- Which language/backend should receive the first compiler-backed producer spike?
- Should Strata's first declarative layer be Datalog-like, SQL/recursive-CTE, or a narrower rule format?
- Which workflow family is most valuable: generated code, request handling, data pipelines, build/deploy, or service contracts?
- How much runtime evidence is enough to be useful without compromising privacy or static reproducibility?
- Which historical identity signals are reliable enough across renames, moves, and refactors is partially answered; matcher implementation and corpus validation remain open.
- Which high-assurance domain, if any, justifies external verifier integration?
- What is the minimum useful product that justifies long-term investment?
- Should Strata remain primarily local-first, or is there a real need for hosted/shared indexes?
- Which external code-intelligence format has a concrete consumer first: SCIP export/import, Glean-inspired predicates, or Kythe-style vocabulary?
- At what corpus size or query latency does SQLite/FTS5/recursive-CTE stop being sufficient?
- Which trust tier should the first non-local plugin or build workload require?
- Should LT6 temporal identity be treated as a foundation for storage/schema decisions now rather than a later feature?
- How far should the analysis boundary extend beyond the repository: dependencies, runtime behavior, issue trackers, production telemetry, or non-code domains?
- Should write-capable change planning remain evidence-only, or is execution a strategic direction?

## Non-goals

Unless explicitly revisited, long-term planning should not assume:

- a universal IR
- mandatory compiler/toolchain dependencies for baseline analysis
- replacement of mature language servers or compilers
- unsandboxed plugin or build execution
- write-capable code modification without explicit trust/sandbox decision records
- runtime tracing as a default requirement
- cognitive/behavioral surveillance or hosted agent memory without a privacy/consent model
- formal proofs for arbitrary source code
- hosted multi-tenant analysis before privacy/security are solved
- natural-language answers without inspectable evidence

## Related documents

- [`master-plan.md`](master-plan.md) — cross-horizon sequencing and principles
- [`near-term-phase-2.md`](near-term-phase-2.md) — current expansion contracts and sequencing
- [`mid-term-phase-3-4.md`](mid-term-phase-3-4.md) — editor/UI, corpus, scale, reliability, security, release
- [`integration-contracts.md`](integration-contracts.md) — contracts required across horizons
- [`research-backlog.md`](research-backlog.md) — open research questions
- [`project-dreaming-synthesis.md`](project-dreaming-synthesis.md) — exploratory far-future directions and probes
- [`../development/implementation-roadmap.md`](../development/implementation-roadmap.md) — canonical task queue
- [`../architecture/overview.md`](../architecture/overview.md) — intended architecture
- [`../architecture/analysis-engines.md`](../architecture/analysis-engines.md) — analysis portfolio
- [`../architecture/cross-language.md`](../architecture/cross-language.md) — workflow/boundary direction
- [`../architecture/storage-and-query.md`](../architecture/storage-and-query.md) — storage/query direction
- [`../research/compiler-backed-semantic-extraction.md`](../research/compiler-backed-semantic-extraction.md) — compiler-backed producer research
- [`../research/code-intelligence-interchange-schemas.md`](../research/code-intelligence-interchange-schemas.md) — SCIP/Glean/Kythe research
- [`../research/frontend-and-search-substrate-options.md`](../research/frontend-and-search-substrate-options.md) — frontend/search substrate research
- [`../research/lsp-and-editor-integration.md`](../research/lsp-and-editor-integration.md) — editor/LSP research
- [`../research/historical-entity-identity.md`](../research/historical-entity-identity.md) — longitudinal identity and entity-match research
- [`../research/plugin-and-build-sandboxing.md`](../research/plugin-and-build-sandboxing.md) — trust/sandbox model

## Evidence basis

Created 2026-12-08 from the existing planning documents, architecture docs, implementation roadmap, research notes, decisions, audits, and repository status. Long-term directions are planning hypotheses; they are not implementation claims.

## Last updated

2026-12-12
