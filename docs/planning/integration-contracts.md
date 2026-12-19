# Integration Contracts

This document defines the contracts Strata should preserve as the platform grows. It is a planning document: most contracts are **proposed**, not implemented. Its purpose is to prevent near-term increments from hard-coding shapes that later languages, analyses, editors, plugins, or corpora cannot consume cleanly.

## Contract lifecycle

Each contract has a maturity label:

- **Implemented:** exists in code today, with known limitations.
- **Stabilizing:** implemented enough to use, but expected to change before external consumers depend on it.
- **Proposed:** designed here as the target contract for future work.
- **Research needed:** requires external investigation before it can be finalized.

A contract should not become a public API until its schema version, compatibility policy, and migration path are documented.

## 1. Entity identity

### Current state

Implemented pieces (updated 2026-12-09):

- `core::entity::EntityKey` is the canonical snapshot-local identity: kind (`file`/`function`/`module`/`class`/other), repo-relative file, `::`-qualified symbol path, optional language tag, and `#`-disambiguator for collisions; it serializes to one canonical string (`function:path/to/file.rs::Container::name`) used by facts, CLI output, plugins, and concept classifications.
- Call-graph entity ids (`call_edge` facts, `CallGraph::functions`) use `function:` canonical ids; `call_edge` rows also carry normalized `caller`/`callee` endpoint columns, and `call_candidate` facts record same-name target hints on unresolved edges.
- Concept classifications, `strata entities`/`symbols`/`diff` entity ids, and semantic-diff comparisons use `EntityKey`-derived ids (qualified names for methods).
- Interchange research shows mature systems distinguish declarations, references, symbol roles, qualified names, disambiguators, and external/unresolved symbols; Strata should adopt the same conceptual split without adopting an external schema as canonical.

Remaining gaps: durable cross-revision identity (entity UIDs). Declaration-vs-reference facts landed 2026-12-12 — `reference` facts persist `SemanticFile::references()` rows with the `external:` identity form per [`references-and-external-symbols.md`](../decisions/references-and-external-symbols.md); `call_candidate` facts cover same-name hints on unresolved edges.

### Problem

Names collide, methods need containers, generated files move, symbols can be renamed, and file paths can change across revisions. A future system needs both a snapshot-local key and a longer-lived identity.

### Proposed contract

Define two related identities:

1. **Entity key** — deterministic within one snapshot/configuration:
   - entity kind
   - repo-relative file path
   - symbol path or qualified name
   - optional language
   - optional container/type namespace
   - optional signature hash when needed for overloads
   - optional variant context where entity existence is configuration-dependent
   - optional declaration role/detail when the same name has declaration, reference, definition, or external-symbol meanings

2. **Entity UID** — stable across revisions only when the history matcher has enough evidence to link entities:
   - content/context fingerprints
   - rename history
   - provenance of the match
   - confidence for ambiguous matches
   - match type (`unchanged`, `modified`, `renamed`, `moved`, `split`, `merged`, `added`, `deleted`, or `ambiguous`)
   - matcher name/version and feature evidence

Historical identity research recommends treating UID links as inferred, confidence-scored matches rather than guaranteed identities. Exact entity-key matches are the strongest automatic signal; file moves, Git rename detection, structural/content hashes, qualified names, and reference neighborhoods are supporting signals; human confirmation can strengthen or override a match. Names alone and content hashes alone are never sufficient.

The entity key should be serialized in one canonical string form for facts, CLI output, plugins, and UI links. The UID should remain internal until history tracking exists.

### Rules

- Do not use bare function names as global identity.
- Do not silently merge same-named functions in different files/modules.
- Preserve unresolved/candidate identities explicitly instead of inventing a target.
- If a symbol moves but its content/context is unchanged, record the move as a historical match, not as a new unrelated entity.
- Record every inferred UID link with matcher version, confidence, evidence, and counterevidence.
- Support ambiguous, split, and merged entity histories explicitly; do not force one-to-one matches.
- Treat file renames, structural hashes, and fuzzy similarity as weak supporting signals, not identity authorities.
- Keep local/generated/external entities on separate identity rules unless evidence justifies otherwise.

### Required decision

Create a decision record for durable entity identity before adding module/class entities, compiler backends, or history queries.

## 2. Provenance and evidence

### Current state (updated 2026-12-09)

`FactStore::Provenance` now carries the evidence-envelope fields:

- `source`
- `source_kind`: `SourceKind` (repository file, generated file, manifest, user input, plugin-adjacent kinds; unknown values tolerated)
- `producer` plus `producer_version` (defaults to the crate version when unset)
- `configuration`
- `variant`
- `assumptions`
- `certainty`: `Certainty` enum (certain/likely/possible/unknown/conflicting/not-analyzed/failed; `Unknown` is the default)
- `revision`
- `derived_from`: entity/fact ids for derivation links
- `created_at`
- per-row `schema_version` (`FACT_SCHEMA_VERSION` = 1 on export/import)

Classifications and concepts already carry useful evidence text, and facts carry variants.

### Proposed contract

Extend provenance into a versioned envelope:

- `schema_version`
- `source_kind`: repository file, generated file, manifest, compiler output, user input, plugin, etc.
- `source_uri` or `source_path`
- `revision` or content hash where available
- `producer`: name, version, analysis pass, frontend tier
- `configuration`: free-form config label
- `variant`: canonical variant string or reference
- `assumptions`: structured assumption keys where possible
- `certainty`: certain / likely / possible / unknown / conflicting / not-analyzed / failed
- `derived_from`: fact/entity IDs or derivation IDs
- `created_at`: deterministic or recorded timestamp

### Rules

- Human-readable evidence should be generated from machine-readable evidence, not stored as the only form.
- Assumptions should distinguish unsupported syntax, approximations, missing dependencies, and user-supplied contracts.
- Derived facts must be invalidatable from their premises.
- Certainty must propagate or be explicitly reset at trust boundaries.

### Required decision

Promote `evidence-first` from Proposed to Accepted only after the schema fields above are implemented or explicitly deferred with rationale.

## 3. Fact envelope and storage

### Current state (updated 2026-12-09)

`FactStore` stores typed facts in SQLite with:

- `fact_type` and JSON `data`
- provenance columns: source, producer, configuration, assumptions, variant, created_at
- evidence-envelope columns: `certainty`, `producer_version`, `revision`, `source_kind`, `derived_from`, `schema_version`
- normalized columns for selected families: `caller`/`callee` (`call_edge`), `function` (all eight analysis fact types), `name` (`symbol` facts), `concept` (`concept_classification`/`concept_override` facts)
- a `search_fts` FTS5 virtual table eagerly indexed on insert and lazily reconciled by `FactStore::search`, backing `strata search` (bm25-ranked MATCH with a sanitized AND-of-terms fallback)
- a `PRAGMA user_version`-tracked migration registry

Export/import preserves rows losslessly including evidence-envelope fields and variants.

### Proposed contract

Every stored fact should be describable by a fact envelope:

- `fact_type` and `schema_version`
- subject entity references
- relation/object or typed payload
- source locations
- producer metadata
- variant
- assumptions/certainty
- derivation links
- invalidation key
- sensitivity/trust level where relevant

Normalized columns should be added only when query patterns justify them. JSON payloads can remain the canonical payload until profiling proves otherwise.

### Migration rules

- Fact schema changes must be versioned.
- Export/import must preserve unknown future fields or refuse loudly.
- Migrations must be deterministic and testable on old fixture databases.
- Deletion/invalidation must be scoped by producer, source, variant, schema version, and dependency key where applicable.

### Near-term candidates

- `symbol` facts for semantic-model entities
- `entity_profile` or `semantic_entity` facts if profiles become durable
- `diagnostic` facts for analysis findings
- `concept_relationship` facts for concept hierarchy
- `build_target`, `build_edge`, `artifact`, and `generation` facts beyond Makefile outputs
- `analysis_result` metadata for scheduler/caching

## 4. Configuration variants

### Current state

`core::variant::Variant` supports:

- `platform`
- `build_type`
- `features`
- `versions`

Facts can be tagged and queried by exact variant or constraint satisfaction. Rust `#[cfg]`, Go build constraints, and C preprocessor regions have partial derivations.

### Proposed contract

Variants should be treated as constraint sets over named dimensions, not as enumerated configurations.

Dimensions to support over time:

- platform/OS/arch
- build type/profile
- feature flags
- language/tool versions
- compiler/toolchain identity
- environment assumptions
- user-supplied configuration keys
- generated-code/generator versions

### Rules

- `agnostic` means "holds under all configurations," not "unknown."
- Unknown constraints must remain distinct from absent constraints.
- Conflicting constraints should produce an explicit unsatisfiable/unknown state, not silent dropping.
- Variant derivation should record its source (`#[cfg]`, `//go:build`, `#ifdef`, CMake condition, package engines, user config).
- Queries should support exact, satisfiability, union, and "facts that may apply" modes without exploding combinations.

### Required research

Investigate how SCIP/Glean/CodeQL represent configuration-sensitive facts before finalizing the variant schema. Initial interchange research indicates SCIP/Glean/Kythe do not provide a complete configuration-variant model for Strata's needs; compile databases and build manifests remain important variant evidence sources.

## 5. Canonical semantic model

### Current state

`core::semantic_model::SemanticFile` is the canonical per-file aggregate:

- symbols (with `container` scope qualifiers and `qualified_name()`)
- imports
- calls and derived `references()` (declaration-vs-reference view)
- comments
- file/symbol docs
- `diagnostics` (structured `core::diagnostics::Diagnostic`s)
- `extensions` namespaced language-specific payloads
- `schema_version` (`SEMANTIC_SCHEMA_VERSION`)

All eight current frontends (Rust, Python, Go, C, C++, JavaScript, TypeScript, Java) lower into it.

### Proposed contract

Add a schema version and extension model before TypeScript, Java, C++, or compiler backends arrive.

Suggested additions, in order of value:

1. `schema_version` on serialized semantic files.
2. Symbol identity fields: qualified name/container path, overload disambiguator, declaration kind detail.
3. References in addition to declarations: resolved/unresolved references with target candidates, declaration/reference roles, and external-symbol candidates.
4. Call-site candidates: possible targets, receiver type hints, dynamic-call flags.
5. Language-specific extension payload under a namespaced `extensions` field rather than widening the core enum.
6. Diagnostics for unsupported or partially parsed constructs.
7. Linkage/import-resolution status separate from raw import syntax.
8. Source ranges for declarations, references, diagnostics, and provenance where available.

### Rules

- Core fields must remain language-agnostic.
- Language-specific facts belong in extensions or side tables, consistent with `no-universal-ir`.
- Every frontend must declare its tier and assumptions for the produced semantic model.
- Serialized forms must be stable enough for plugins and UIs.

### Status (updated 2026-12-19)

Landed: items 1 (`schema_version`, now **7** — per
`SEMANTIC_SCHEMA_VERSION` history: v3 `Diagnostic::rule_id`, v4 `SymbolKind::Variant` (Rust enum
variants, X12), v5 variant extraction across languages (X12),
v6 `Symbol::attributes`, v7 `Symbol::visibility`), 2 (`Symbol.container` +
`qualified_name()`), 5 (`extensions` map), and 6 (`SemanticFile.
diagnostics` carrying frontend `Diagnostic`s; the C frontend emits
`UnsupportedConstruct` for `#include_next` — other frontends do not
yet emit that kind).
Item 3 landed 2026-12-12: the `reference` fact family persists
`SemanticFile::references()` rows (declaration-vs-reference view)
with the `external:` identity form per
[`references-and-external-symbols.md`](../decisions/references-and-external-symbols.md);
`CallEdge.candidates`/`call_candidate` facts continue to record
same-name target hints on unresolved edges. `Symbol` also gained
`attributes` (v6) and `visibility` (v7) fields feeding
`symbol_attribute`/`symbol_visibility` fact families consumed by
`dead-code`, `test-impact`, and `strata api`.
Item 4 is partially landed via `CallEdge.candidates`; receiver type
hints and dynamic-call flags remain. Items 7–8 remain open.

## 6. Control-flow and data-flow model

### Current state

`core::dataflow::FunctionGraph` is shared across all eight frontend CFG lowerings (`cpp::cfg` shares the `c::cfg` builder). It supports 26 named analyses (`core::dataflow::ANALYSES` — reaching definitions, liveness, use-def chains, dead stores, unused variables, available expressions/definitions, constant propagation, branch pruning, interval/induction/trip-count bounds, error-path, taint, null/maybe-null, option-none/maybe-option-none, result-err/maybe-result-err, interprocedural summaries, and cross-function effect summaries) but has documented subset limitations; function identity in CFGs is still display-name based (entity-key wiring is open).

### Proposed contract

Before interprocedural or path-sensitive analyses arrive, CFG facts need stronger identity:

- `FunctionId` tied to entity identity, not just a display name.
- `VariableId` scoped by function/scope when name-only identity becomes insufficient.
- Stable `BlockId`, `StatementId`, `DefId`, `UseId`, and `ExprId` within a function snapshot.
- Source ranges for blocks/statements where available.
- Explicit approximation flags for unmodeled constructs.

Analysis outputs should carry:

- analysis name/version
- precision profile
- input function/entity IDs
- assumptions
- resource budget/cost notes
- result schema version

### Rules

- Do not let analyses depend on display names.
- Do not conflate distinct variables solely because they share a name once scoped identity is available.
- Interprocedural summaries must declare call-target assumptions and context sensitivity.
- Path-insensitive results must not be presented as path-sensitive proofs.

## 7. Build model

### Current state

Strata has parsers for:

- Makefile subset
- Cargo.toml subset
- CMakeLists.txt subset (+ CMakePresets.json)
- meson.build subset
- package.json subset
- compile_commands.json database
- lockfile/toolchain version detection (`core::deps`, `core::versions`)

These produce command-specific models, not yet one canonical build-project model. [`canonical-build-model.md`](../decisions/canonical-build-model.md) proposes the `core::build::project` canonical layer (`BuildProject`/`CanonicalTarget`/`BuildEdge`/`CanonicalPackage`/`BuildCommand`/`VariantSource`) that all parsers lower into.

### Proposed contract

Introduce a canonical `BuildProject`/`BuildTarget` layer that all build frontends lower into:

- project/workspace identity
- targets and artifacts
- dependencies and generated outputs
- package/dependency facts: declared requirements, resolved versions, PURL-compatible identity, direct/transitive/bundled relations, and source provenance
- external evidence links for advisories, licenses, SBOMs, provenance, and registry metadata where available
- commands/tools and versions
- configuration conditions and variants
- environment inputs
- source/generated mappings
- unsupported constructs and diagnostics

### Rules

- Build frontends may preserve native details in extensions.
- Build targets should connect to entity identities where possible.
- Generated artifacts must retain generator, inputs, config, and mappings.
- Declared requirements must not be conflated with resolved lockfile/vendor versions or actual project usage.
- PURL should be the preferred external package identity boundary when ecosystem/type mappings are known.
- CycloneDX/SPDX and advisory/vulnerability services are versioned evidence adapters, not canonical dependency models.
- Security/advisory signals are evidence with provenance and confidence, not vulnerability verdicts.
- A failed or partial build parse must produce diagnostics, not an empty success.
- Execution of build scripts remains opt-in, isolated, and auditable.

## 8. Concept system

### Current state

`core::concepts` supports executable predicates, explainable classifications, versioned TOML definitions, and concept-to-code query.

### Proposed contract

Before concept relationships and discovery arrive:

- definition schema needs versioning and migration
- predicate vocabulary needs a stable catalog/version
- classifications need machine-readable evidence references, not only text
- alternatives/conflicts need structured representation
- human confirmation/override needs provenance separate from inference
- concept test suites need a file format and runner

### Rules

- Concepts are hypotheses, not facts about source truth.
- Counterevidence must be visible even when a match is produced.
- Human corrections should refine models without rewriting source facts.
- Concept definitions must be testable against fixtures and corpus examples.

## 9. Plugin runtime

### Current state

Protocol v1 supports one-shot JSON requests, manifests, command schemas, timeouts, and bounded output. `PluginTrust` is enforced (only `trusted-local` runs; `sandbox-required`/`remote-untrusted` refused), `PluginContext` supplies project/entity/variant/profile/payload/trust context, and `SUPPORTED_PAYLOADS` advertises six payload schemas — `strata-build-model/1`, `strata-diagnostics/1`, `strata-entities/1`, `strata-facts/1`, `strata-semantic-file/1`, `strata-result/1` (updated 2026-12-19; catalog status table in [`plugin-payload-catalog.md`](../decisions/plugin-payload-catalog.md)). Plugin-produced facts persist via `plugin run --db` with plugin-identity provenance, and spawned plugins get a scrubbed environment + POSIX rlimits (`decisions/plugin-env-and-rlimits.md`). [`plugin-payload-catalog.md`](../decisions/plugin-payload-catalog.md) proposes the full payload catalog and plugin-fact provenance rules.

### Proposed contract

Define a payload catalog before adding more plugins:

- `strata-entities/1` — implemented
- `strata-facts/1` — implemented (advertised)
- `strata-query-result/1` — realized as `strata-result/1` (implemented, advertised)
- `strata-diagnostics/1` — implemented (advertised)
- `strata-build-model/1` — implemented (advertised)
- `strata-change-plan/1` — deferred (needs trust tier first)

Plugin requests should eventually include:

- project/repository identity
- selected entity or query context
- requested variant/configuration
- analysis profile
- payload schema versions supported
- trust/sandbox level

### Rules

- Plugins must not depend on undocumented CLI text output.
- Payload schemas must be versioned independently of the transport protocol.
- Host must validate inputs and outputs.
- Plugins must declare and enforce trust levels: `trusted-local`, `sandbox-required`, and `remote-untrusted`.
- Protocol v1 remains trusted-local process isolation; it is not a security boundary against malicious plugins.
- Sandbox-required plugins should use capability-limited isolation such as WASM/WASmtime before downloaded or community plugins are accepted.
- Remote-untrusted plugins/build workloads require stronger container/service isolation and explicit network/filesystem policy.
- Plugin-produced facts must record plugin identity/version, input provenance, and trust level.

## 10. Query and API surfaces

### Current state (updated 2026-12-19)

The CLI is the only user-facing interface. Every `--json` command emits the `strata-result/1` envelope (`core::result::ResultEnvelope` — schema name, normalized request, snapshot identity incl. git-worktree `revision` + `strata.toml` `config_fingerprint`, status, results payload, limitations, coverage, page) wrapping the command's structured payload; `strata facts`/`reach`/`search`/`export`/`import` expose store-level queries (`export`/`import` and `concepts --export` intentionally bypass the envelope — they are file/payload formats), and `strata concepts --export` emits `strata-entities/1`. `strata-result/1` is advertised in `plugin::SUPPORTED_PAYLOADS`. `--json` command failures emit a `strata-error/1` object on stderr (`core::error::ErrorEnvelope` — schema, stable snake-case `code`, kebab-case exit `class` of usage/not-found/analysis-failed/internal, `message`, optional `context`) via the `cli_error` helper; failures before `--json` is parsed and non-`--json` commands keep plain-text errors. Pagination landed across list surfaces: keyset cursors for `facts`/`callers`/`callees`/`search`/`reach` and shared `cli::page::Page` offset cursors for `findings`/`dead-code`/`clusters`/`workarounds`/`overrides`/`api` lists. Remaining gap: per-command payload normalization inside `results`.

### Proposed contract

Introduce machine-readable output before building LSP/UI:

- stable command schemas
- `--format json` or equivalent structured output
- schema versions in payloads
- consistent error objects
- pagination/limits for large results
- provenance/evidence links in results

A future query service should support:

- entity lookup
- symbol/reference search
- graph traversal via bounded recursive queries or materialized projections
- fact queries by type/variant/producer
- full-text/prefix/substring search through SQLite FTS5 where appropriate
- concept query
- diagnostic/explanation retrieval
- semantic diff query
- change-plan query
- post-change verification query

### Rules

- CLI, LSP, web UI, and plugins should consume the same query model.
- UI projections must not become the canonical data model.
- Text output can be a renderer over structured results.
- Editor document state/version is part of query context where results depend on unsaved buffers.
- Stale or unsaved-buffer results must be marked or suppressed rather than presented as current.
- Document sync should invalidate only affected analyses where the analysis-pass contract permits it.

### Agent-facing context contract

Agent consumers should receive structured context bundles and tool results, not parsed CLI text. The contract should define:

- context modes: pinned snapshot, live workspace, and labeled hybrid results
- budgeted repository maps/entity cards ranked by relevance and structural importance
- bounded graph neighborhoods with explicit depth/node/edge limits
- citations resolving to entity keys, source ranges, facts, and provenance
- change plans that separate semantic impact evidence from external codemod/assist execution
- verification plans naming tests, builds, analyses, and semantic-diff checks to run after edits
- evidence, confidence, variants, assumptions, limitations, and known unknowns
- truncation/ranking metadata so agents can request more detail deliberately

MCP is a candidate transport, not the canonical schema. If supported, Strata should expose versioned resources/tools/prompts over MCP while keeping payload schemas authoritative. MCP tool annotations are untrusted hints; read-only context tools should be the default, and mutating/destructive capabilities require separate approval and host/editor controls.

Rules for agent-facing APIs:

- Never expose secrets or source text by default; provide explicit redaction/export controls.
- Distinguish pinned snapshot evidence from live buffer/workspace state.
- Mark stale, approximate, external, or unresolved results explicitly.
- Treat plugin-produced or imported-index context as lower-trust evidence with provenance.
- Agent-facing APIs must not bypass plugin trust levels, filesystem boundaries, or approval flows.

## 11. Analysis orchestration

### Current state (updated 2026-12-09)

Analyses still run independently via CLI commands, but `core::passes` now defines the pass-metadata contract (`AnalysisPass`: name/version, inputs, outputs, scope, precision, assumptions, advisory resource budget, cache-key inputs, invalidation dependencies, determinism, limitations) with an in-process `PASSES` registry covering all `dataflow.*`, `callgraph.*`, `entities`, `concepts`, `diff`, `versions`, and `deps` passes — exposed via `strata passes [--json]`. Caching exists for dataflow CFGs and call graphs (`ContentCache`, version-salted keys), artifact caching covers `strata entities --cache` semantic files, and invalidation is producer/source scoped (`delete_for_source`/`delete_for_source_and_variant` plus replace-on-rerun). `AnalysisPass` also carries `depends_on` ordering edges (pass names) with `core::passes::pass_order` performing the topological sort and rejecting unknown dependencies/cycles as contract errors — today the only edge is `concepts → entities`. No scheduler or cancellation exists yet.

### Proposed contract

Before adding many analyses, define an analysis-pass contract:

- pass name/version
- required inputs
- produced fact types
- entity/function scope
- variant/config requirements
- precision/soundness profile
- resource budget
- cache key inputs
- invalidation dependencies
- ordering dependencies between passes
- determinism level
- limitations/assumptions

The scheduler can start in-process and later become a service. The contract matters more than the deployment shape.

### Profiles

Define explicit profiles instead of a vague fast/slow toggle:

- `editor`: low latency, partial results, conservative assumptions
- `cli`: balanced completeness
- `ci`: reproducible, baseline-comparable
- `corpus`: maximum measurable coverage
- `deep`: expensive path/context sensitivity on demand

## 12. Diagnostics and explanations

### Current state (updated 2026-12-19)

`core::diagnostics::Diagnostic` exists: stable `DiagnosticKind` (parse_error/missing_token/unsupported_construct/analysis_finding/unknown), `Severity` (error/warning/info/unknown), message, file/row/col/end positions, display-only snippet, and producer. All eight frontends extract parse diagnostics into `SemanticFile::diagnostics`; `strata dataflow --db` and `strata entities --db` persist them as `diagnostic` facts with replace-on-rerun, and they appear in `dataflow --json` output. `Diagnostic` now carries a stable `rule_id` (`{area}.{rule}`, attachable via `with_rule_id`) and structured severity/kind, but the wider contract surface remains missing: evidence items with derivation links, certainty labels, variant applicability, related-entity references, and a presentation model shared by CLI/LSP/UI.

### Proposed contract

A diagnostic should include:

- stable diagnostic ID/rule ID
- severity and certainty
- affected entity/location
- message and explanation
- evidence items with derivation links
- related entities/artifacts
- variant/config applicability
- suggested next inspection or fix, if any
- false-positive/known-limitation metadata

Diagnostics should be facts or query results, not only strings.

## 13. Corpus and evaluation

### Current state (updated 2026-12-19)

[`corpus/manifest.toml`](../../corpus/manifest.toml) pins 13 entries covering all eight languages (rust: ripgrep/fd, c: redis/postgres/curl, go: caddy, python: pytest/httpx, typescript: vscode, cpp: fmt, javascript: axios, java: gson, plus a multi-language adversarial sample) with revision, license, build systems, exclusions, expected capabilities, and known limitations per entry; `strata corpus` validates the manifest (`--strict`) and `corpus/baselines/*.json` hold per-project analysis baselines. Fixtures and two vertical-slice revisions also exist. Remaining gap: cross-run/cross-revision comparison and a versioned baseline-diff format.

### Proposed contract

A corpus entry should record:

- project name and pinned revision
- license
- languages and approximate composition
- build systems
- generated-code/vendor exclusions
- expected capabilities and known unsupported areas
- runtime/memory/coverage baselines
- privacy/security constraints

Corpus results should be comparable across runs and revisions.

## 14. UI projection contracts

### Current state

No UI exists beyond CLI text.

### Proposed contract

Future graph explorer/web UI should consume projections such as:

- entity nodes with kind/language/location/verdict overlays
- typed edges for calls, imports, build deps, generation, concept evidence
- evidence panels with derivation chains
- variant/config filters
- uncertainty overlays
- diff/change views

The UI should request structured data; it should not parse CLI output.

## 15. History and longitudinal identity

### Current state

`core::diff` compares semantic snapshots between two revisions. Entity identity is now canonical-but-snapshot-local (`core::entity::EntityKey`), and there is no durable UID, revision-chain store, or entity matcher.

### Proposed contract

Longitudinal history should be represented by explicit match facts rather than by treating path/name similarity as identity. A history record should be able to reference:

- immutable or content-addressed semantic snapshots
- source and target entity keys
- revision pair and configuration/variant context
- match type: `unchanged`, `modified`, `renamed`, `moved`, `split`, `merged`, `added`, `deleted`, or `ambiguous`
- confidence/score
- feature evidence used
- counterevidence and ambiguity notes
- candidate links when the match is not one-to-one
- matcher name/version and cache/invalidation inputs
- human confirmations or overrides
- source revision or content-addressed snapshot identity
- valid-time interval for when the modeled fact was true
- system-time/recorded interval for when Strata learned or superseded the fact
- produced-at/analyzer or matcher version for inference time
- provenance linking back to snapshots, extraction versions, matcher inputs, and external evidence

Longitudinal queries should be bounded by revision range, entity kind, variant/configuration, match confidence, and time window. They should distinguish observed snapshot differences, inferred continuity, corrected/backfilled facts, and external evidence.

### Rules

- Exact entity-key matches are the strongest automatic signal; all other signals are supporting evidence.
- Names alone and content hashes alone are never sufficient for identity.
- Git rename detection, structural hashes, and fuzzy similarity are matcher inputs, not identity authorities.
- Ambiguous, split, and merged histories must remain explicit rather than being forced into one-to-one links.
- Local, generated, external, and variant-specific entities need separate identity rules unless evidence justifies otherwise.
- Matcher versioning participates in cache keys, fact provenance, and invalidation.
- Human-confirmed links have stronger provenance than inferred links but remain revisable.
- Temporal storage should be append-only or supersession-based; current/latest views are rebuildable projections.
- Source revision time, valid time, system/recorded time, and inference/produced time must not be conflated.
- External archives/events/mining outputs are evidence with confidence and provenance, not canonical semantic facts.
- Do not implement rename detection inside ordinary `strata diff` until the entity-key schema and match contract are stable.
- Add a future `entity_match`/`entity_uid` fact family only after the entity-key schema is stable.

### Required decision

Create a decision record for durable entity identity and the history matcher before adding multi-revision queries, rename detection, architectural drift analysis, or concept evolution.

## 16. Interoperability and external evidence

### Current state

Strata has canonical `SemanticFile`/fact models and JSON fact export/import. No SCIP, Glean, Kythe, or other external code-intelligence adapter exists.

### Proposed contract

External code-intelligence formats should be versioned adapters, not canonical models. An adapter contract should define:

- adapter name/version and supported external schema version
- direction: export projection, import ingestion, or both
- entity/reference/diagnostic mapping rules
- provenance for imported facts, including external source, index revision, trust level, and coverage limits
- explicit handling for external, unresolved, generated, and local symbols
- diagnostics for unmapped, lossy, or unsupported constructs
- round-trip or import/export fixtures

Imported facts must remain distinguishable from natively produced facts. External indexes may fill gaps but must not silently override Strata evidence.

### Rules

- Strata canonical schemas remain authoritative.
- External schemas are adapters until a concrete consumer proves otherwise.
- Imported entities/references carry source, version, trust, and uncertainty.
- Lossy mappings must be reported, not hidden.
- Adapter output must be reproducible for the same input index/version.
- Do not force external symbols into local entity identity rules without evidence.

### Required decision

Choose the first concrete interoperability target and mapping scope before implementing SCIP/Glean/Kythe adapters.

## 17. Versioning and migration policy

Every durable schema needs:

- schema name and version
- compatibility rules
- migration path
- export/import behavior
- deprecation policy
- test fixtures for old versions

This applies to:

- fact payloads
- semantic model payloads
- concept definitions
- plugin payloads
- corpus manifests
- interchange adapter schemas
- strata.toml
- cache entries

## Cross-contract dependency order

Recommended order for contract stabilization:

1. Entity identity
2. Provenance/evidence envelope
3. Fact envelope/versioning
4. Variant model refinement
5. Semantic model versioning/extensions
6. Build-project canonical model
7. Query/API structured output
8. Plugin payload catalog
9. Analysis-pass/scheduler contract
10. Diagnostic/explanation model
11. Corpus manifest/evaluation format
12. Interoperability/external-evidence adapter contract
13. History/entity-match model
14. UI projection contracts
15. Versioning and migration policy across all durable schemas

## Related documents

- [`master-plan.md`](master-plan.md)
- [`near-term-phase-2.md`](near-term-phase-2.md)
- [`mid-term-phase-3-4.md`](mid-term-phase-3-4.md)
- [`long-term-vision.md`](long-term-vision.md)
- [`../decisions/no-universal-ir.md`](../decisions/no-universal-ir.md)
- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)
- [`../decisions/variant-dimension.md`](../decisions/variant-dimension.md)
- [`../research/code-intelligence-interchange-schemas.md`](../research/code-intelligence-interchange-schemas.md)
- [`../research/frontend-and-search-substrate-options.md`](../research/frontend-and-search-substrate-options.md)
- [`../research/compiler-backed-semantic-extraction.md`](../research/compiler-backed-semantic-extraction.md)
- [`../research/lsp-and-editor-integration.md`](../research/lsp-and-editor-integration.md)
- [`../research/historical-entity-identity.md`](../research/historical-entity-identity.md)
- [`../research/plugin-and-build-sandboxing.md`](../research/plugin-and-build-sandboxing.md)

## Evidence basis

Based on inspection of `core/src/fact_store.rs`, `core/src/semantic_model.rs`, `core/src/dataflow.rs`, `core/src/concepts.rs`, `core/src/plugin.rs`, `core/src/corpus.rs`, `cli/src/calls.rs`, `cli/src/concepts.rs`, `cli/src/api.rs`, and `frontends/src/model.rs` on 2026-12-08, re-verified against code on 2026-12-19, plus the architecture, roadmap, and research docs.

## Last updated

2026-12-19
