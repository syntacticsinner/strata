# Mid-Term Plan: Phases 3–4

This document expands roadmap Phases 3–4 into an implementation-ready plan for making Strata usable interactively and trustworthy at real-project scale. It assumes near-term Phase 2 contracts are at least stabilizing: entity identity, provenance/evidence, fact versioning, semantic-model extensions, build-model coverage, diagnostics, and structured query output.

The mid-term goal is not "add a UI." It is to turn Strata's semantic fabric into a responsive, explainable product surface while establishing the corpus, performance, reliability, and security baselines required for larger ambition.

## Mid-term objectives

1. Provide structured, versioned query/result APIs before building visual interfaces.
2. Add an LSP/editor surface that complements language servers instead of replacing them.
3. Add a graph explorer/web UI only after query projections and UX contracts are proven.
4. Establish real-project corpus pilots and measurable performance baselines.
5. Harden reliability, resource limits, invalidation, and failure behavior.
6. Define plugin/build security trust tiers before accepting untrusted code.
7. Stabilize release/versioning/compatibility policies for schemas, payloads, and plugins.

## Preconditions

Do not start major Phase 3/4 work until these near-term gates are met or explicitly waived:

- Entity identity and semantic-model schema version are decided.
- Fact/provenance schema has a migration path.
- Diagnostics and known-unknowns have a structured model.
- At least one corpus pilot exists per major language family.
- Structured command/query output exists independent of text rendering.
- Analysis passes declare inputs, outputs, assumptions, precision, and invalidation scope.

If these are not ready, Phase 3 work will calcify temporary shapes and create integration debt.

## Workstream map

```text
M1 Query/service contracts
        |
        +--> M2 LSP/editor integration
        |
        +--> M3 Graph explorer/web UI
        |
        +--> M4 Corpus and benchmarks
        |
        +--> M5 Performance and incremental scale
        |
        +--> M6 Reliability and resource limits
        |
        +--> M7 Security hardening
        |
        +--> M8 Release/versioning/packaging
```

M1 and M4 are foundational. M2 and M3 should not bypass them. M5–M8 run continuously but become release gates before broad adoption.

## Progress since this plan (through 2026-12-19)

Dated addendum — the "Current state"/"Planned work" sections below
reflect 2026-12-12; landed deltas since then:

- **M1 (query/service contracts):** substantially advanced. Every
  `--json` command emits `strata-result/1`; `strata-error/1` on
  stderr; keyset+offset pagination across ~15 list commands; new
  query surfaces landed: `strata api` (X19 visibility surface),
  `dossier` (X43 entity card), `bundle` (X40 evidence export),
  `impact` (X32 counterfactual), `test-impact` (X16), `clusters`
  (X29), `workarounds` (X18), `disagree` (X27), findings lifecycle
  (`--sarif`, `--compare`, `--variant-diff`, `--base`, baselines),
  `dead-code`, `oracles`, `eval`, `ingest`, `mutate`,
  `explain`/`explain-debt`, `passes`, `build-model`, `entities`,
  `search`/`reach`. Still open: unified entity/symbol lookup API,
  graph-traversal beyond `reach`/`callers`/`callees`, unified
  diagnostics/change-impact model, run status/progress.
- **M4 (corpus/benchmarks):** manifest + `strata corpus run` landed
  with nine enabled pilots covering **all eight languages** plus a
  polyglot entry (three disabled candidates); baselines refreshed
  2026-12-14; `corpus run --with-*` metric collection, digest-skip
  incremental reruns, `strata eval` expectation harness, and
  mutation/planted-bug evaluation exist. The "one corpus pilot per
  major language family" precondition is **met**.
- **M5 (performance):** the B1–B8 lossless plan landed except B6,
  re-scoped to "only if a measured consumer needs it"
  (`planning/performance-and-efficiency.md` landed-status log
  through the eleventh batch): WAL+`synchronous=NORMAL`,
  `transact`/`prepare_cached`, rayon parallelism across entities/
  callgraph/concepts/dataflow, completed `ContentCache`, digest-skip
  incremental for all `analyze` passes.
- **M6 (reliability):** `diagnostic` fact family + `DiagnosticKind`
  model, `[[suppress]]` config with `path` globs, corpus-run
  entry-failure surfacing, oracle consistency checks landed;
  finer resource limits remain open.
- **M7 (security):** input-hardening slices (roadmap 4.4) + plugin
  env scrubbing/POSIX rlimits landed; trust-tier sandboxing for
  untrusted plugins remains gated (decision
  `plugin-env-and-rlimits.md` — v1 is not a security boundary).
- **M8 (release):** release-plz automation landed (release PRs →
  tags/releases per `decisions/release-process.md`), conventional
  PR-title CI, `cargo deny`; formal versioning/compatibility
  policy for payloads remains open.

**Precondition check (2026-12-19):** entity identity + schema
versioning (semantic schema v7, fact schema versioning, cache v13),
fact/provenance migration path, structured diagnostics model,
corpus pilots per language family, structured query output, and
analysis-pass contracts (`core::passes`) are all in place — the
Phase 3 entry preconditions are met; per-workstream decision gates
(Gate A–D) still apply.

## M1 — Query/service contracts

### Goal

Make Strata's model accessible to CLI, LSP, UI, plugins, and future services through one structured query layer.

### Current state

- `strata-result/1` structured result envelopes wrap every `--json` command (schema/request/snapshot/status/results/limitations/coverage/page); `strata-error/1` structured errors go to stderr on `--json` failures; `--format json|text` is accepted everywhere `--json` is.
- Facts can be exported/imported as JSON (`strata-facts/1`).
- `strata concepts --export` emits `strata-entities/1`.
- `strata facts`/`callers`/`callees` support keyset cursor pagination; `strata search`/`reach` support keyset cursors (`sk:`/`rk:` tokens; legacy integer offsets still accepted).
- Plugin protocol v1 has command schemas but no general query service.
- No general entity/symbol lookup API, graph-traversal query beyond `reach`/`callers`/`callees`, or unified diagnostics/change-impact result model exists.

### Planned work

#### Q1. Structured result envelopes

Define versioned result payloads for:

- entity lookup
- symbol/reference search
- graph traversal
- fact queries
- diagnostics
- concept classifications
- semantic diff/change impact
- build/variant summaries
- analysis run status/progress

Each result should include:

- schema name/version
- query/request identity
- produced-at or snapshot identity where relevant
- entity/fact references
- evidence/provenance links
- certainty/precision labels
- limitations and unsupported areas
- pagination/truncation metadata

#### Q2. Query request model

Support bounded queries with explicit limits:

- project/repository root
- snapshot/revision/configuration
- variant constraints
- entity kind/language/location filters
- max depth/node/edge/result count
- producer/analysis profile filters
- evidence/detail level

Queries must be deterministic for the same snapshot and inputs.

#### Q3. CLI as a renderer

Convert existing commands incrementally:

- add `--format json` or equivalent structured output
- keep text output as a human renderer over the same result model
- standardize error objects and exit codes
- add pagination/limits for large outputs

#### Q4. Service boundary decision

Start with an in-process query library used by CLI/LSP/UI. Do not build a network daemon until a concrete consumer needs one. The contract should be transport-independent so a daemon can be added later.

### Acceptance criteria

- CLI, LSP, UI, and plugins can consume the same query result schemas.
- No UI or plugin parses human-readable CLI text.
- Large queries are bounded and report truncation.
- Results expose provenance, certainty, variant context, and limitations.
- Query schemas are versioned and migration-tested.

## M2 — LSP/editor integration

### Goal

Provide editor-native access to Strata's cross-language semantic fabric without replacing mature language servers.

### Research basis

See [`../research/lsp-and-editor-integration.md`](../research/lsp-and-editor-integration.md). LSP requires mandatory document lifecycle/synchronization, supports full/incremental sync, and uses capability negotiation. rust-analyzer demonstrates the value of separating input/ground state from derived semantic state, computing lazily, and keeping syntax useful independent of full semantics.

### Recommended product shape

Build `strata-lsp` as a **project-aware semantic server**, not a full replacement for rust-analyzer, tsserver, clangd, gopls, pyright, or JDTLS.

Strata-owned capabilities:

- cross-language entity/reference navigation where Strata has resolved facts
- concept classifications and evidence
- variant/configuration context
- provenance/derivation explanations
- diagnostics for Strata analyses and unsupported constructs
- bounded graph/impact queries through custom requests
- semantic diff/change-impact views

Delegated capabilities:

- completions
- signature help
- formatting
- rename/refactoring
- language-native diagnostics
- deep type-aware navigation that only the language server can provide reliably

### Planned work

#### L1. LSP lifecycle and document sync

Implement:

- `initialize`/`initialized`/`shutdown`/`exit`
- `textDocument/didOpen`, `didChange`, `didClose`
- full sync first if simpler; incremental sync once query invalidation is proven
- workspace/project root and configuration discovery
- capability negotiation that honestly advertises only implemented features

#### L2. Standard LSP projections

Initial standard features:

- `textDocument/documentSymbol`
- `workspace/symbol`
- `textDocument/definition` where Strata has resolved references
- `textDocument/references` where facts support it
- `textDocument/hover` for entity profiles, variants, evidence summaries
- diagnostics for Strata findings and unsupported constructs

Every result must carry or link to tier/precision information. A syntax-only hit must not look like compiler-resolved truth.

#### L3. Strata custom requests

Define custom methods for capabilities LSP does not model well:

- `strata/explain` — evidence and derivation chain for a diagnostic/classification
- `strata/concepts` — classifications for an entity/file/project
- `strata/variants` — applicable configurations and fact coverage
- `strata/graph` — bounded typed traversal
- `strata/diff` — semantic change impact between revisions or buffers
- `strata/coverage` — analyzed/unknown/unsupported areas

Custom payloads should reuse query-service schemas rather than inventing LSP-only shapes.

#### L4. Incremental invalidation

Document sync must invalidate only affected analyses:

- syntax-level changes update symbols/CFG candidates
- semantic changes invalidate references/call targets in dependent scopes
- build/config changes trigger broader invalidation
- stale results must be marked or suppressed, never silently presented as current

#### L5. Editor coexistence

Document how Strata works beside language servers:

- which server owns which feature
- how users invoke Strata-specific commands
- how diagnostics are distinguished by source/rule ID
- how to avoid duplicate/conflicting navigation results

### Acceptance criteria

- `strata-lsp` implements mandatory LSP lifecycle and document sync.
- At least definition/references/symbols/hover/diagnostics work on fixture projects.
- Custom Strata requests expose concepts, evidence, variants, and bounded graph queries.
- Editor latency targets are measured on corpus pilots.
- Unsaved-buffer and stale-analysis behavior is explicit.
- No claim of completeness beyond the frontend/analysis tier that produced the result.

## M3 — Graph explorer and web UI

### Goal

Provide visual exploration of entities, relationships, evidence, variants, and change impact without making the UI the canonical data model.

### UX direction

The UI should answer questions such as:

- What is this entity and why was it classified this way?
- What calls/imports/build-depends on it?
- Which facts apply under which variants?
- What changed semantically between revisions?
- What could not be analyzed, and why?

Core UX principles:

- **Evidence first:** every node/edge/result can reveal provenance and assumptions.
- **Uncertainty visible:** approximate, unresolved, unsupported, and conflicting states are first-class visuals.
- **Variants are filters:** users select or compare configurations rather than browsing duplicated graphs.
- **Bounded exploration:** graph queries have depth/node/edge limits and clear truncation.
- **CLI/LSP parity:** UI consumes the same query contracts, not a separate backend.

### Planned work

#### U1. UI projection contracts

Define projections for:

- entity nodes with kind/language/location/tier/verdict overlays
- typed edges for calls, imports, build deps, generation, concept evidence, variants
- evidence panels with derivation chains
- variant/config filters
- uncertainty/unsupported overlays
- diff/change-impact views
- coverage and diagnostics dashboards

#### U2. Graph explorer first

Build a local graph explorer before a full web app if feasible:

- load a facts/query export or local project index
- filter by entity kind, language, variant, producer, confidence
- inspect node/edge evidence
- traverse bounded neighborhoods
- compare two snapshots or configurations

This validates UX and query contracts with less infrastructure than a hosted web UI.

#### U3. Web UI optional

Only after the graph explorer proves useful:

- dashboard for project overview
- corpus comparison views
- shareable/read-only project reports
- possibly collaborative review workflows

Do not build a hosted multi-tenant service until privacy, auth, and data-handling decisions exist.

### Acceptance criteria

- UI consumes structured query projections only.
- Users can inspect evidence for any displayed fact/classification.
- Variant and uncertainty filters work on real corpus data.
- Graph exploration is bounded and responsive on pilot projects.
- Text/CLI output is not parsed by the UI.

## M4 — Corpus and benchmark program

### Goal

Replace fixture-only confidence with measurable real-project coverage, performance, and limitation tracking.

### Research basis

See [`../research/real-world-corpus-projects.md`](../research/real-world-corpus-projects.md) and [`../research/frontend-and-search-substrate-options.md`](../research/frontend-and-search-substrate-options.md). The canonical manifest and runner now exist (landed 2026-12-10/11): `core::corpus` parses versioned TOML manifests, `strata corpus <manifest>` validates/lists entries, and `strata corpus run` executes pinned checkouts collecting scan/semantic/callgraph/dataflow metrics, timings, and peak RSS with `--baselines` persistence — `corpus/manifest.toml` pins nine enabled pilots plus three disabled candidates and `corpus/baselines/` holds first measurements (see near-term 2H).

### Planned work

#### C1. Corpus manifest format

Each corpus entry should record:

- project name and pinned revision
- license
- languages and approximate composition
- build systems and available build evidence
- generated/vendor exclusions
- expected capabilities and known unsupported areas
- runtime/memory/index-size baselines
- privacy/security constraints
- frontend tiers and analysis profiles used

#### C2. Pilot corpus

Start with small-to-medium pilots, not only flagship repositories:

- Rust: ripgrep or a smaller crate first
- Go: a medium service or Kubernetes subset
- C: PostgreSQL/Redis subset or smaller C project
- JavaScript/TypeScript: VS Code subset or a small TS app once TS frontend exists
- Python: CPython/Django subset or a smaller package
- Cross-language: vertical-slice-like fixture plus one real polyglot project

#### C3. Benchmark metrics

Measure at minimum:

- scan/index wall time
- peak memory
- fact counts by family/variant
- query latency for representative editor queries
- invalidation time for file/config changes
- coverage: analyzed vs. unsupported vs. unknown
- diagnostic counts and false-positive/known-limitation notes

#### C4. Regression baselines

Store baselines so changes can be compared across revisions. Do not commit huge repositories; pin external revisions and record content hashes/manifests.

### Acceptance criteria

- Corpus manifest schema exists and is versioned.
- At least one pilot per implemented language family has a recorded baseline.
- Performance bottlenecks are documented with measurements.
- Phase 3 latency/scale targets are derived from real data.
- Corpus runs are repeatable and comparable.

## M5 — Performance and incremental scale

### Goal

Make Strata responsive enough for editor use and efficient enough for corpus-scale batch analysis.

### Planned work

#### P1. Analysis profiles

Formalize profiles:

- `editor`: low latency, partial results, conservative assumptions
- `cli`: balanced completeness
- `ci`: reproducible, baseline-comparable
- `corpus`: maximum measurable coverage
- `deep`: expensive path/context sensitivity on demand

Profiles should select analyses, precision, caching, and resource budgets explicitly.

#### P2. Scheduler and dependency graph

Evolve the in-process analysis registry into a dependency-aware scheduler:

- pass dependencies
- fact inputs/outputs
- invalidation scopes
- parallelism where safe
- cancellation/resource limits
- progress reporting for long runs

Do not build a distributed scheduler yet.

#### P3. Caching and artifacts

Extend content-addressed caching to:

- semantic files
- CFGs
- call graphs
- analysis results
- corpus outputs
- query projections

Cache keys must include content, producer version, config, variant, toolchain, and dependency facts.

#### P4. Incremental invalidation

Support scopes:

- keystroke/syntax updates
- file semantic updates
- module/dependency invalidation
- configuration/build changes
- repository-wide reindex
- historical comparison

#### P5. Profiling-driven optimization

Profile before optimizing:

- parse/lower hotspots
- fact-store query plans
- graph traversal costs
- serialization/export costs
- memory retention
- cache hit rates

#### P6. Storage/query substrate decisions

Benchmark SQLite FTS5 plus recursive CTEs for representative editor and corpus queries before adding new storage engines. Decide when normalized entity/reference tables, materialized graph projections, a dedicated search index, or analytics storage are justified by measurements.

Rules:

- canonical facts remain authoritative
- every projection is rebuildable and invalidatable
- query contracts stay transport-independent
- no graph database or search service is added without a documented bottleneck

### Acceptance criteria

- Representative editor queries meet documented latency budgets on corpus pilots.
- Batch corpus runs report time/memory/fact-count baselines.
- Invalidation is scoped and measured.
- Caching is correctness-preserving under version/config changes.
- Storage/query substrate decisions are backed by corpus benchmarks.
- No optimization is accepted without a benchmark or clear algorithmic justification.

## M6 — Reliability and resource limits

### Goal

Make Strata robust against malformed input, huge files, cyclic dependencies, generated code, and long-running analyses.

### Planned work

#### R1. Input robustness

Test and harden against:

- malformed/truncated source
- deeply nested structures
- huge generated files
- unusual encodings
- cyclic imports/dependencies
- hostile filenames and paths
- build files with unsupported constructs

#### R2. Resource limits

Define limits for:

- parse tree size/depth
- file size/count
- query depth/nodes/edges/results
- plugin runtime/output
- analysis time/memory
- concurrent workers
- cache/artifact size

Limits must produce structured diagnostics, not crashes or silent truncation.

#### R3. Failure model

Define behavior for:

- frontend parse failure
- build-model parse failure
- analysis pass failure
- plugin timeout/crash
- stale cache/corrupt artifact
- interrupted indexing
- partial corpus results

Failures should preserve partial results where safe and clearly mark missing coverage.

#### R4. Recovery and resume

For long-running corpus/service modes:

- checkpoint progress
- resume interrupted runs
- isolate failed projects/files
- record deterministic vs. nondeterministic steps

### Acceptance criteria

- Malformed and hostile fixtures do not crash the CLI/server.
- Resource limits are enforced and reported.
- Partial results are explicit and provenance-tagged.
- Interrupted corpus runs can resume or report precise incomplete state.
- Reliability tests cover at least one failure per major subsystem.

## M7 — Security hardening

### Goal

Separate trusted-local convenience from untrusted-code safety before plugins, build execution, or remote services expand the attack surface.

### Research basis

See [`../research/plugin-and-build-sandboxing.md`](../research/plugin-and-build-sandboxing.md). Protocol v1 is trusted-local process isolation, not a security boundary. WASM/WASmtime is the preferred near-term mechanism for sandbox-required plugins; gVisor/container isolation is better suited to remote workloads or native build execution.

### Planned work

#### S1. Trust taxonomy

Use explicit trust levels:

- `trusted-local`
- `sandbox-required`
- `remote-untrusted`

Do not blur these in docs, manifests, or UI.

#### S2. Plugin payload security

- Validate all plugin inputs/outputs against schemas.
- Record plugin identity/version/protocol in fact provenance.
- Bound output size and execution time.
- Treat plugin-produced facts as lower-trust evidence unless independently verified.
- Prevent plugins from silently writing canonical facts outside declared payloads.

#### S3. WASM sandbox spike

Before accepting untrusted plugins:

- prototype a WASM/WASmtime plugin runtime behind the same payload concepts
- define capability imports for facts/query/build-model access
- enforce CPU/memory/output limits
- document WASI/filesystem policy, likely no ambient filesystem access
- compare protocol v1 subprocess plugins and WASM plugins on the same example use case

#### S4. Build execution isolation

If opt-in build execution is added:

- run in a dedicated sandbox profile
- deny network by default
- scope filesystem access to the workspace
- record commands, environment, outputs, and exit status
- support container/gVisor/VM isolation for untrusted repositories
- never execute build scripts implicitly during ordinary analysis

#### S5. Security audit and tests

Audit:

- path handling and symlinks
- archive/import formats
- plugin manifests and payload validation
- build file parsing edge cases
- output escaping in CLI/UI
- dependency confusion risks for future package ecosystems

Add security regression tests for malicious fixtures.

### Acceptance criteria

- Trust levels are documented and enforced in plugin/build paths.
- Untrusted plugins cannot run under protocol v1 semantics.
- A WASM sandbox spike exists before sandbox-required plugins are advertised.
- Build execution is opt-in, isolated, auditable, and network-denied by default.
- Security-sensitive inputs have regression tests.

## M8 — Release, versioning, and packaging

### Goal

Make Strata's interfaces stable enough for users, plugins, corpora, and future services to depend on.

### Planned work

#### V1. Schema/version policy

Define compatibility rules for:

- fact payloads
- semantic model payloads
- concept definitions
- plugin payloads/protocols
- query/result schemas
- corpus manifests
- `strata.toml`
- cache entries

Every durable schema needs version, migration path, export/import behavior, deprecation policy, and fixtures for old versions.

#### V2. Supported interfaces

Decide which surfaces are public:

- CLI commands
- fact export/import format
- plugin protocol/payload catalog
- query service API
- LSP features/custom requests
- corpus manifest format

Internal modules can change faster; public contracts need compatibility discipline.

#### V3. Release automation

Build on existing CI:

- deterministic builds where possible
- release artifacts for CLI/LSP binaries
- plugin examples and schema docs
- corpus baseline reports
- changelog/compatibility notes

#### V4. Documentation maturity

User docs should cover:

- install/run
- supported languages and tiers
- configuration/variants
- plugin development and trust levels
- query/API usage
- known limitations and diagnostics
- corpus/benchmark methodology

### Acceptance criteria

- Public schemas have documented versioning/migration policies.
- Release artifacts are reproducible enough for users to trust.
- Plugin/query/LSP contracts are documented independently of implementation internals.
- Deprecated fields/features have migration paths or loud failures.

## Recommended Phase 3/4 sequence

1. **Query contracts and CLI structured output**
2. **Corpus manifest + first pilots**
3. **LSP lifecycle + standard projections**
4. **Strata custom LSP requests**
5. **Graph explorer prototype**
6. **Performance profiling + scheduler/invalidation improvements**
7. **Reliability/resource limits**
8. **Plugin trust taxonomy + WASM spike**
9. **Release/versioning policy**
10. **Web UI/dashboard only if graph explorer proves value**

This sequence avoids building UI on unstable query shapes and avoids security debt before plugin ecosystem growth.

## Decision gates

### Gate A: before LSP implementation

- Structured query/result API exists
- Diagnostics model exists
- Entity/reference identity is stable enough for navigation
- Corpus baseline exists for at least one medium project
- LSP scope explicitly separates Strata-owned from delegated features

### Gate B: before graph explorer/web UI

- Query projections are versioned
- Evidence/provenance can be displayed for every result
- Variant/uncertainty filters are defined
- Performance budgets for graph queries are measured
- UI does not parse CLI text

### Gate C: before untrusted plugins/build execution

- Trust taxonomy is documented
- Payload validation and provenance rules exist
- WASM sandbox spike or equivalent isolation design is complete
- Resource limits and audit logging exist
- Security tests cover malicious fixtures

### Gate D: before calling Phase 4 complete

- Corpus baselines exist for major language families
- Performance bottlenecks are documented and prioritized
- Reliability/resource limits are enforced
- Public schema/version policies are documented
- Known limitations are visible to users

## Risks specific to Phases 3–4

- **UI-first trap:** building visuals before query contracts produces a pretty shell over unstable data.
- **Language-server duplication:** trying to replace rust-analyzer/tsserver/clangd will lose and distract from Strata's differentiators.
- **False precision:** editor navigation may imply compiler-grade resolution when only syntax/Tier 2 facts exist.
- **Graph overload:** visual graphs become unusable without filters, bounds, clustering, and evidence drill-down.
- **Corpus neglect:** benchmarks may be skipped until scale problems become user-visible.
- **Security drift:** trusted-local plugins or implicit build execution may be mistaken for safe untrusted execution.
- **Service complexity:** adding a daemon too early can create operational burden before query contracts justify it.
- **Scope creep:** web UI, dashboards, and natural-language queries can expand faster than the semantic substrate can support.

## Open questions

- Should `strata-lsp` be a separate binary or a mode of the main CLI?
- Should the query service remain in-process until a daemon has a concrete consumer?
- Should the first UI be a local graph explorer, a web app, or an editor-centric panel?
- Which editor features provide enough unique value to justify implementing before language-server parity?
- What corpus size is "large enough" to justify graph indexes beyond SQLite recursive queries/materialized projections?
- When should Strata support remote plugins or hosted project indexes?
- What privacy model is required before analyzing proprietary repositories in a service?

## Related documents

- [`master-plan.md`](master-plan.md)
- [`near-term-phase-2.md`](near-term-phase-2.md)
- [`long-term-vision.md`](long-term-vision.md)
- [`research-backlog.md`](research-backlog.md)
- [`integration-contracts.md`](integration-contracts.md)
- [`../development/implementation-roadmap.md`](../development/implementation-roadmap.md)
- [`../research/lsp-and-editor-integration.md`](../research/lsp-and-editor-integration.md)
- [`../research/plugin-and-build-sandboxing.md`](../research/plugin-and-build-sandboxing.md)
- [`../research/frontend-and-search-substrate-options.md`](../research/frontend-and-search-substrate-options.md)
- [`../research/real-world-corpus-projects.md`](../research/real-world-corpus-projects.md)
- [`../architecture/storage-and-query.md`](../architecture/storage-and-query.md)

## Evidence basis

Based on `docs/project-status.md`, `docs/development/implementation-roadmap.md`, architecture docs, decisions, plugin decision record, risks, prior research, and new research notes on LSP/editor integration, plugin/build sandboxing, frontend/search substrates, and corpus projects as of 2026-12-08. UI, LSP, corpus, storage, and security details are planned/proposed, not implemented facts.

## Last updated

2026-12-19
