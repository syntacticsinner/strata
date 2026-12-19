# Near-Term Plan: Phase 2 Completion

This document expands roadmap Phase 2 into an implementation-ready plan. It assumes the current workspace state described in [`../project-status.md`](../project-status.md): eight language frontends (Rust/Python/Go/C/C++/JavaScript/TypeScript/Java), shared CFG/data-flow analyses, build-model subsets, variants, fact storage, concepts/query, semantic diff, and plugin protocol v1 exist.

The near-term goal is not merely "more features." It is to finish Phase 2 with contracts strong enough that Phase 3 UIs, Phase 4 scale work, and long-term semantic platforms can build on them safely.

## Near-term objectives

1. Make entity identity, provenance, fact schemas, and variants reliable enough for new producers.
2. Expand semantic coverage without losing explainability.
3. Turn independent CLI commands into composable analysis passes.
4. Improve storage/query enough to support editor-scale and corpus-scale use.
5. Mature concepts, plugins, and CLI output into stable interfaces.
6. Establish the first real-project corpus baseline before adding too much breadth.

## Recommended Phase 2 sequence

```text
2A  Contract/schema hardening
2B  Build-model canonicalization and coverage
2C  Frontend depth and next-language selection
2D  Analysis orchestration and richer data-flow
2E  Storage/query/search improvements
2F  Concept-system maturity
2G  Plugin and CLI interface stabilization
2H  Corpus pilot and performance baseline
```

This order intentionally puts contracts before breadth. Some items can proceed in parallel once their dependencies are clear, but schema changes should land before many new producers depend on them.

## Progress since this plan (through 2026-12-19)

Dated addendum — inline notes below run through 2026-12-14; the
capability-catalog era (X1–X50, `capability-extensions.md`) then
delivered much of the remaining 2D/2E/2F/2G surface:

- **2D:** `core::dataflow::ANALYSES` now lists 26 analyses —
  added since this plan: the null/result/option error-value
  families, `interprocedural-summaries`, `effect-analysis`,
  `uninitialized-uses` (X1), `induction-bounds`/`induction-exit`/
  `trip-count` (X10, all eight frontend producers + descending +
  `exact` early-exit flag), `error-path` (X9 producer slices),
  plus `variant`-aware `interval_bound` facts.
- **2E:** fact families grew to 46 types with per-family schema
  versioning; normalized index columns cover
  caller/callee/function/name/concept/module/ecosystem/diag_kind;
  `strata facts` gained `--name`/`--concept`/`--module`/
  `--ecosystem`/`--diag-kind` filters and keyset pagination;
  `ContentCache` covers dataflow CFGs, project call graphs,
  semantic models, entity variants, and corpus passes; digest-skip
  incremental reruns cover every `analyze` pass.
- **2F:** findings lifecycle landed — baselines (`--record`/
  `--baseline`/`--compare`), SARIF export, `[[suppress]]` with
  `path` globs, `strata explain`/`explain-debt` provenance surfaces,
  `clusters`/`disagree` grouping, `oracles` consistency checks,
  `concept_override` disputes; `dead-code` (X2) + `test-impact`
  (X16) analyses consume `symbol_attribute`/`symbol_visibility`
  facts (X16/X19 semantic-model extensions, schema v7).
- **2G:** ~50 CLI commands, universal `strata-result/1` +
  `strata-error/1`, `Page` offset/keyset pagination across list
  surfaces, `strata analyze` umbrella with profiles, full
  `strata.toml` config (nested configs, engine gating,
  `default_variant`, generated-file tagging), plugin payload
  catalog (`SUPPORTED_PAYLOADS` six `strata-*/1` schemas) +
  `plugin run --db` provenance writes.
- **2H:** corpus manifest + runner with nine pilots across all
  eight languages, refreshed baselines, `corpus run --with-*`
  metrics, `strata eval` expectation harness, planted-bug
  mutation evaluation; performance plan B1–B8 landed except
  re-scoped B6.

**Phase 2 exit assessment (2026-12-19):** every 2A–2H workstream
has landed slices; the honest remainder is depth, not coverage —
type-aware Tier 3, context sensitivity, finer CFG-lowering gaps,
per-command payload normalization, plugin sandboxing v2, and the
deeper per-ecosystem build semantics listed inline below.
Phase 3 entry preconditions (see `mid-term-phase-3-4.md`) are met.

## 2A — Contract/schema hardening

### Goal

Prevent future producers from inventing incompatible identities, provenance, variants, or payloads.

### Planned work

#### A1. Entity identity model

Current IDs are mostly `file:<path>` and `function:<path>::<name>`. That is adequate for fixtures but insufficient for modules, classes, overloads, generated code, renamed symbols, and history.

Plan:

- Define a canonical entity-key representation in `core`.
- Include kind, file path, symbol path/container, language, and optional signature/overload discriminator.
- Keep display names separate from identity.
- Migrate concept entities, call edges, and semantic diff to use entity keys where practical.
- Add tests for duplicate names, methods, nested functions, and generated files.
- Treat any future durable UID as a confidence-scored historical match with evidence, not a guaranteed identity; see [`../research/historical-entity-identity.md`](../research/historical-entity-identity.md).

Progress note (2026-12-11): `call_edge`/`call_candidate` fact endpoints are relativized to the analysis root at store time via `core::entity::relativize_entity_id` (`strata calls --db` uses the canonicalized working directory; `strata analyze --with-callgraph` the canonicalized repo root), so call-graph ids now join with `entities`/`concepts`/`diff` fact ids — closing the absolute-vs-relative path split found in the 2026-12-11 verification audit.

Decision needed: durable entity identity versus snapshot-local entity key. See [`integration-contracts.md`](integration-contracts.md) §1.

#### A2. Provenance/evidence envelope

Current `Provenance` has source/producer/configuration/assumptions. It lacks certainty, derivation links, producer versions, revision/content identity, and structured assumption keys.

Plan:

- Extend provenance additively with optional fields.
- Preserve old databases via migration/defaults.
- Add certainty categories aligned with `evidence-first`.
- Add derivation links for composed analyses.
- Keep human-readable explanations generated from structured evidence.

Decision needed: whether to promote `evidence-first` to Accepted as part of this work.

#### A3. Fact schema versioning

Current facts have `fact_type` and JSON payloads but no per-family schema version in the envelope.

Plan:

- Add schema/family version metadata.
- Define migration rules for JSON payloads.
- Ensure export/import preserves unknown fields or fails loudly.
- Add fixture databases for migration tests.

#### A4. Semantic model versioning and extensions

`SemanticFile` is the right canonical base but needs room to grow.

Plan:

- Add serialized schema version.
- Add namespaced extension payloads for language-specific details.
- Add symbol path/container fields needed by classes/modules/overloads.
- Add qualified-name/disambiguator fields inspired by SCIP-style symbol descriptors.
- Add declaration/reference distinction with resolved, candidate, and unresolved states.
- Add unresolved reference/call-target candidate representation, including external symbols that are referenced but not defined in the indexed project.
- Add structured unsupported-construct diagnostics.
- Preserve source ranges for declarations, references, diagnostics, and generated-code provenance.

Do this before adding TypeScript/Java/C++ frontends or compiler backends.

### Acceptance criteria

- New fact producers can declare schema version, entity references, variant, assumptions, and provenance consistently.
- Old fact databases still open and query correctly.
- Entity IDs are unambiguous for the current eight languages.
- Semantic model serialization has a versioned contract.
- No new language frontend starts before this contract exists.

## 2B — Build-model canonicalization and coverage

### Goal

Move from command-specific build parsers to a canonical build-project model that concepts, variants, generated artifacts, workflows, and UIs can share.

### Current state

Implemented parsers:

- Makefile subset
- Cargo.toml subset
- CMakeLists.txt subset
- CMakePresets.json subset
- meson.build subset
- package.json subset
- compile_commands.json database
- pom.xml subset (Maven)
- build.gradle/build.gradle.kts subset (Gradle)

Also implemented: lockfile/requirements dependency-version detection (`core::deps`, B3 first slice) and expanded language/toolchain version detection (`core::versions` — incl. package.json `engines`/`typescript` spec, pom.xml compiler properties, Gradle toolchain, compile_commands `-std=`, CMake `CMAKE_*_STANDARD`) with the `core::capabilities` feature KB (audit F3).

Known gaps:

- Makefile rejects unsupported constructs such as multi-`%` patterns and `$(shell)` functions (includes/conditionals/single-`%` patterns/order-only prereqs/target-specific vars are modeled).
- Cargo patch/profile semantics are partial (patch compatibility + unused-patch reporting landed).
- CMake does not evaluate configure-time generator expressions or full cache semantics (three-valued `if`, cache vars, subdirectory scopes, and the statically-decidable genex subset are modeled).
- Meson conditionals/loops are over-approximate.
- package.json lacks lockfile, exports-map, lifecycle, and workspace-script semantics (exports/imports conditional maps, workspaces, spec-kind classification, and `pre`/`post` script sequences are modeled; semver resolution needs a registry — out of scope).
- The unified `BuildProject` model now exists: `core::build::project` lowers all decision-scoped surfaces (Makefile, Cargo.toml, CMakeLists.txt, CMakePresets.json, meson.build, package.json, compile_commands.json, pom.xml, build.gradle[.kts]) into `BuildProject`/`CanonicalTarget`/`BuildEdge`/`CanonicalPackage`/`BuildCommand`/`VariantSource` per `decisions/canonical-build-model.md` (now Accepted), with `BuildProject::merge`, `project::lower_manifest`/`MANIFEST_FILE_NAMES` shared dispatch, `strata build-model <path> [--json]`, per-entry compile-command `Artifact` targets, and repo-wide manifest discovery (`cli::buildmodel::discover`). Concept profiles consume canonical build targets for stage evidence (unioned with Makefile recipe-text evidence; `depends_on` closures over canonical edges), and `strata analyze` persists `BuildProject` diagnostics as `diagnostic` facts under the `build-model` producer (2B/B5). Maven/Gradle lowerings landed 2026-12-11 (`lower_maven`/`lower_gradle`: modules and Gradle sourceSets → members/targets, dependency sections → `pkg:maven`/`pkg:gradle` packages, profiles/toolchain → `VariantSource`s, plugin/task declarations → commands/targets); `BuildProject` fact-family persistence landed 2026-12-11: `strata analyze` stores `build_project` summary facts plus canonical `build_target`/`build_edge`/`package_dependency` facts under the `build-model` producer (`cli::buildmodel::store_projects`, one scoped replace covering diagnostics); `build_command`/`build_unit`/`variant_source` fact families landed same-day — every `BuildProject` collection now persists.
- tsconfig `extends`-merged path fields now carry per-field `field_sources` provenance so consumers can resolve inherited relative paths against the originating config's directory (AUDIT-BUILD-002 resolved).

### Planned work

#### B1. Canonical build model

Introduce a build-model layer above individual parsers:

- projects/workspaces
- targets and artifacts
- source/generated edges
- dependencies
- commands/tools
- configuration conditions
- variants
- diagnostics for unsupported constructs

Each existing parser can keep native details in extensions while lowering common facts into the canonical model.

#### B2. `compile_commands.json` importer

For C/C++ projects, `compile_commands.json` is often the highest-value build artifact because it records exact compiler flags, include paths, defines, and standard version.

Plan:

- Parse and normalize compile DB entries.
- Map entries to files, targets, variants, and diagnostics.
- Treat it as a build-model source, not a replacement for CMake parsing.
- Use it to validate C/C++ frontend assumptions later.

#### B3. Lockfile and package-manager awareness

For JavaScript/Python ecosystems, manifests alone are insufficient.

Near-term candidates:

- `package-lock.json` / `pnpm-lock.yaml` / `yarn.lock` detection, at least enough to identify dependency versions and workspace links.
- `uv.lock`, `poetry.lock`, `requirements.txt` version detection.
- `Cargo.lock` version/package identity facts.
- `go.sum`/module version facts where useful.

The first increment should record versions and provenance, not fully resolve dependency graphs.

#### B4. CMake presets and Cargo config

Add support for:

- `CMakePresets.json` and `CMakeUserPresets.json` as variant sources.
- `.cargo/config.toml` features/target flags where they affect analysis.
- `rust-toolchain.toml` already detected; connect it to variant/toolchain facts.

#### B5. Build diagnostics

Every parser should report unsupported constructs rather than silently over-approximating.

Plan:

- Add parse diagnostics with source ranges.
- Distinguish "modeled", "over-approximated", and "unsupported".
- Persist diagnostics as facts when the fact schema supports them.

### Acceptance criteria

- One canonical build model exists and Makefile/Cargo/CMake/Meson/package.json lower into it.
- At least one compile-DB importer exists.
- Lockfile/toolchain versions become facts with provenance.
- Build parses expose diagnostics and assumptions.
- Concept profiles can consume canonical build targets rather than Makefile-only evidence.

## 2C — Frontend depth and next-language selection

### Goal

Increase semantic fidelity for existing languages and choose the next frontend using evidence rather than momentum.

### Current state

Implemented frontends:

- Rust: Tier 1–3-lite, call graph, CFG/data-flow, `#[cfg]` variants
- Python: Tier 1–3-lite, call graph, CFG/data-flow, agnostic variants by decision
- Go: Tier 1–3-lite, call graph, CFG/data-flow, build-tag/filename variants
- C: Tier 1–3-lite, call graph, CFG/data-flow, preprocessor variants
- C++: Tier 1–3-lite, call graph, CFG/data-flow (shared `c::cfg` builder), preprocessor variants
- JavaScript: Tier 1–3-lite, call graph, CFG/data-flow
- TypeScript: Tier 1–3-lite, call graph (shared `ModuleProject`), CFG/data-flow (shared `js::cfg`)
- Java: Tier 1–3-lite, call graph, CFG/data-flow

Major gaps:

- Type information is mostly absent (declared-type signatures only; type-aware resolution unmodeled).
- C++ templates, `new`/`delete`/operator call syntax, and ADL are unmodeled; preprocessor expansion is variant-tagging only.
- Java generics erasure, checked-exception edges, and inner-class `this` capture are approximations.
- Python lacks type hints, decorator semantics, dynamic dispatch, and import-time behavior.
- Rust lacks macro expansion, trait resolution, and compiler-backed semantics.
- Go lacks generics, interface dispatch, and cgo.

### Language prioritization

Existing research suggests the largest usage gaps are JavaScript/TypeScript, Java, and C/C++. Because a JavaScript frontend already exists, the cheapest high-value next step is probably **TypeScript/package-aware JavaScript**, not a brand-new language.

Recommended order (all three landed 2026-12-11 at Tier 1–3-lite; remaining work is depth, not selection):

1. **TypeScript + JavaScript ecosystem depth** — *landed:* `frontends::ts` Tier 1–2 (`.ts`/`.tsx`/`.mts`/`.cts`) + `ts::cfg` + `TsProject` call graph via the shared `ModuleProject`; package.json `exports`/`imports` conditional maps, workspaces, and lockfile version detection modeled. *Landed (2026-12-11): `core::build::tsconfig` — JSONC-tolerant tsconfig/jsconfig parser with `extends` chain merging (cycle-guarded; relative/absolute specs resolved on disk, package specifiers resolved via bounded `node_modules` ancestor lookup per [`../decisions/tsconfig-package-extends.md`](../decisions/tsconfig-package-extends.md) (Proposed, implemented 2026-12-12)), a typed `compilerOptions` model (target/lib/types/module/moduleResolution/paths/baseUrl/rootDirs/strictness/emit flags), effective `include`/`exclude`/`files`/`references`, `strata tsconfig <file|dir>` gated on `build-model`, and `compilerOptions.target`/`lib` wired into `core::versions` detection.* *Remaining:* module-resolution evaluation for import edges, optional compiler-backed TypeScript producer for type-aware resolution (do not make Node/TypeScript tooling a prerequisite), and a TS/JS monorepo fixture.

2. **C/C++ depth** — *landed:* `frontends::cpp` Tier 1–2 + `cpp::cfg` + `CppProject` call graph, `compile_commands.json` import driving preprocessor-variant derivation and include-dir resolution. *Remaining:* optional libclang/Clang-tooling-backed tier evaluation, preprocessor/macro expansion strategy.

3. **Java** — *landed:* `frontends::java` Tier 1–2 + `java::cfg` + `JavaProject` call graph, Maven/Gradle build-model parsers. *Remaining:* JavaParser/JDT/javac-backed adapter evaluation for Tier 3 type/symbol resolution (JVM setup stays optional), enterprise-framework fixtures deferred.

4. **Long-tail languages**
   - Kotlin, Swift, C#, Rust-adjacent ecosystems, Ruby, PHP, Dart, Scala.
   - Only after corpus demand or user need justifies maintenance cost.

The TypeScript and C/C++ choices should remain tiered: syntax/build evidence first, optional compiler-backed semantics second. This preserves Strata's dependency-free baseline while leaving room for higher-fidelity producers.

### Per-frontend requirements

Every new or deepened frontend should provide:

- `semantic_model()` lowering
- project/module resolution
- call graph or explicit unresolved-call report
- CFG lowering for at least one useful analysis
- variant derivation where applicable
- fixtures for positive, negative, ambiguous, malformed, and generated cases
- corpus target and expected limitations

### Type information strategy

Do not attempt full type systems immediately. Near-term type work should be incremental:

- Record declared types already present in signatures.
- Add type annotations where syntactically available.
- Add compiler/toolchain-derived type facts only behind adapters.
- Mark inferred/approximate types with certainty and provenance.

### Acceptance criteria

- The next frontend decision is recorded with evidence.
- TypeScript or C/C++ depth lands before Java unless research changes the priority.
- Every frontend exposes tier, assumptions, and unsupported constructs.
- Semantic model remains canonical across all frontends.

## 2D — Analysis orchestration and richer data-flow

### Goal

Move from independent commands to composable, explainable analysis passes.

### Current state

Implemented analyses:

- reaching definitions
- may-liveness
- dead stores
- use-def chains
- available variables
- available definitions
- available expressions
- constant propagation
- unused variables
- unreachable blocks
- branch pruning (guard-constant and interval-guard folding)
- interval analysis (integer intervals + per-edge guard strengthening)
- taint analysis (documented-subset: `value: None` definitions as
  sources flowing to recorded uses — `tainted_use` facts;
  [`../decisions/taint-analysis.md`](../decisions/taint-analysis.md))
- null analysis (definitely-null uses of `ConstValue::Null` bindings —
  `null_use` facts; maybe-null/`Option` out of scope)
- interprocedural summaries (context-insensitive file-local
  param/return constant summaries — `function_summary` facts)
- effect analysis (file-local call-effect classification into
  Io/Allocation/Lock kinds via per-language callee vocabularies —
  `function_effects` facts; [`../decisions/effect-analysis.md`](../decisions/effect-analysis.md))
- uninitialized-use analysis (uses with no reaching definition —
  `uninitialized_use` facts, definite vs possible; CFG-generic first
  slice of capability X1 —
  [`../decisions/uninitialized-use-analysis.md`](../decisions/uninitialized-use-analysis.md))

Current limitations:

- variable identity is by name
- analyses are intraprocedural, except the file-local
  `interprocedural-summaries` slice (below) and its
  `constant_propagation_interprocedural` consumer under `deep`/`corpus`
  profiles
- no path/context sensitivity
- interprocedural coverage is constant summaries only (context-insensitive,
  file-local; all eight CFG lowerings populate `CallRecord`s/
  `ReturnValue`s/`params`)
- taint tracking covers only the documented unmodeled-source subset
  (`call_context` sink attribution populated by all eight CFG lowerings)
- effect analysis is a file-local name-vocabulary first slice
  (`function_effects` facts are informational, not findings); cross-file
  propagation, state-mutation effects, and resource-lifecycle findings
  (e.g. acquire-without-release) remain open
- no unified scheduler (the `editor`/`cli`/`ci`/`corpus`/`deep` profiles
  first slice landed via `core::profiles` + `strata analyze --profile`;
  pass-set/precision/budget distinctions remain open)

(D3 expression-use recording landed 2026-12-11: `Statement.expr_uses` is populated by all eight CFG lowerings and `available_expressions` reports per-use-site availability.)

### Planned work

#### D1. Analysis-pass contract

Define metadata for each pass:

- name/version
- inputs/outputs
- scope
- precision
- assumptions
- resource budget
- cache key
- invalidation dependencies

Start with an in-process registry; do not build a distributed scheduler yet. *(Landed: `core::passes` `AnalysisPass`/`PASSES` + `strata passes [--json]`; CLI consumers — `dataflow --analysis` validation/usage, `analyze --with-dataflow`, `dataflow --json` `pass` metadata — derive from `core::dataflow::ANALYSES`/`PASSES`, 2026-12-11. Pass-graph slice landed 2026-12-12: `AnalysisPass::depends_on` ordering edges + `core::passes::pass_order` topological sort with `PassGraphError` contract errors — today only `concepts → entities`; the scheduler itself remains open per [`../decisions/analysis-orchestration.md`](../decisions/analysis-orchestration.md) §1.)*

#### D2. CFG identity improvements

Before interprocedural analysis:

- replace function display names with entity/function IDs
- add scoped variable identity where needed
- add stable statement/expression IDs
- preserve source ranges for results
- record unsupported constructs as diagnostics

*(Minimal slice landed 2026-12-12: `FunctionGraph::function_id` carries the
canonical `function:{file}::{entity}` id, stamped by
`FunctionGraph::assign_function_id` in all eight CFG lowerings and
propagated through `interprocedural_summaries` as
`InterproceduralSummary::entity` → `function_summary` fact payloads +
`--json` output. The CLI relativizes `function_id` against the analysis
base (`strata analyze` canonicalized root, current directory for direct
runs) so summary entities join with repo-relative `entities`/`call_edge`
ids (AUDIT-DF-004, resolved 2026-12-12). Statement/expression identity is
positional `(block, statement, def)` — the stability guarantee is now
documented in `core::dataflow`'s module docs, and deferred contexts are
marked structurally via `FunctionGraph::deferred` (AUDIT-DF-005, resolved
2026-12-12). Scoped variable identity, result source ranges, and
unsupported-construct diagnostics remain.)*

#### D3. Expression-use recording

Available expressions currently sees definition RHS expressions only. Extend CFG lowering to record condition/call/index/field expressions enough to improve available-expression and future analyses without exploding fact volume.

#### D4. First interprocedural summaries

Choose one bounded analysis:

- call-target-aware reaching definitions, or
- parameter/return constant summaries, or
- taint-like "value derived from source X" summaries

Requirements:

- explicit call-target assumptions
- context-insensitive first
- unresolved calls produce unknown/overdefined results
- results carry provenance and limitations

*(First slice landed 2026-12-12: `dataflow::interprocedural_summaries` computes
context-insensitive parameter/return constant summaries over a file's
`FunctionGraph` set — `SummaryCell` lattice {unknown, const, overdefined, unit},
call-site evidence joined across resolved callees (exact label then unique-leaf
fallback; ambiguous matches contribute to no function), returns evaluated under
parameter-constant seeds via `const_envs_seeded`. Persisted as `function_summary`
facts by `strata dataflow --analysis interprocedural-summaries [--db]`; registered
as `dataflow.interprocedural-summaries` (`Precision::InterproceduralFlow`, file
scope). Rust-only today — the only frontend populating `params`/`calls`/
`returns`; scope and variant-blindness are stated assumptions. Gaps recorded in
`docs/audits/2026-12-12-night-session-4-batch-audit.md`.)*

*(Frontend coverage landed 2026-12-12: all eight CFG lowerings — Rust, Python,
Go, C, C++, JS/TS (shared), and Java — now populate `params`, `qualifier`,
`Statement.calls`, and `Statement.returns` for interprocedural summaries.
Go records `receiver_param` for declared receivers; Java records
`container::name` qualifiers matching `FunctionCalls` entity ids; C has no
qualifier (free functions only); lambdas/closures record parameters but no
entity qualifier where the call graph has no entity for them. AUDIT-DF-002
resolved: the summaries CLI arm passes graph references, no clones.)*

*(Consumer slice landed 2026-12-12 per
[`../decisions/analysis-orchestration.md`](../decisions/analysis-orchestration.md)
§3: `constant_propagation_interprocedural` seeds `value: None` definitions
flagged `rhs_is_call` (bare-call RHS only, set structurally per lowering —
AUDIT-DF-006) paired with exactly one recorded call and one such def per
statement, from resolved callees' `Const` return cells; seeds key on
`(block, statement, def)` position so cloned defs in branch leaves meet
correctly. `strata analyze --with-dataflow --profile deep|corpus` selects the
mode with an `interprocedural mode` provenance assumption; all other profiles
and direct `strata dataflow` runs stay intraprocedural.)*

#### D5. Path/context profiles

Add named profiles rather than a single deep mode:

- `fast`: current approximations
- `balanced`: bounded context/path sensitivity
- `deep`: user-selected functions or questions only

*(First slice landed 2026-12-12 per
[`../decisions/analysis-orchestration.md`](../decisions/analysis-orchestration.md)
§1: `core::profiles` defines the five named profiles — `editor`, `cli`,
`ci`, `corpus`, `deep` — and `strata analyze --profile <name>` selects
their data-flow analysis set (only `editor` narrows today, to the fast
intraprocedural subset) while recording `analysis-profile=<name>` in
fact provenance `configuration`. Pass-set/precision/budget distinctions
land as expensive passes arrive; path/context sensitivity remains
unimplemented.)*

#### D6. Additional analyses, prioritized

Recommended order:

1. Unused variable/parameter detection from existing liveness/use-def data. (done)
2. Unreachable code/block detection from CFG reachability. (done)
3. Taint-style source-to-sink tracking over a documented subset. (done —
   unmodeled-`DefValue` sources to recorded uses with `call_context`
   sink attribution on recorded `CallRecord`s — populated by all eight
   CFG lowerings as of 2026-12-12; interprocedural summaries remain
   context-insensitive and constant-only)
4. Null/optional-value reasoning where language semantics permit. (done —
   first slice 2026-12-12: `null_analysis` proves definitely-null uses of
   variables bound to `ConstValue::Null` literals (`None`/`null`/`undefined`/
   `nil`/`null_literal`/`null`/`nullptr` across all eight CFG lowerings) and
   persists `null_use` facts; maybe-null tracking and Rust `Option` remain)
5. Resource/effect summaries for I/O, allocation, locks, and state changes.
6. Bounded symbolic execution for selected questions.

Do not add abstract interpretation, model checking, or theorem proving until the fact/identity/evidence substrate can explain their results.

### Acceptance criteria

- Analysis passes declare inputs, outputs, assumptions, and invalidation scope.
- At least one interprocedural summary exists with explicit uncertainty.
- CFG results use stable function/variable identities.
- New analyses persist provenance and limitations.
- Performance is measured on fixtures before corpus scale.

## 2E — Storage/query/search improvements

### Goal

Make the fact store useful beyond batch CLI commands.

### Current state

Implemented (updated 2026-12-11):

- SQLite fact store
- typed facts with provenance and variants
- export/import
- call-edge endpoint indexes
- function index for analysis facts
- producer/configuration/created_at indexes
- variant index
- scoped invalidation (`delete_for_source`/`delete_for_source_and_variant` + replace-on-rerun)
- content-addressed caches for CFGs, call graphs, and semantic files
- versioned `PRAGMA user_version` migration registry (E1 done)
- `semantic_entity`/`symbol`/`import`/`reference`/`call_candidate` facts (E2 done — `reference` facts landed 2026-12-12, completing the candidate families)
- `diagnostic` facts from all eight frontends (E3 done)
- FTS5 `search_fts` index + `strata search` (E4 first slice done)
- bounded recursive-CTE reachability (`strata reach` over `call_edge`, plus `strata reach --build` walking persisted `build_edge` facts — E5 first slice, extended 2026-12-12)

Remaining gaps:

- no general normalized entity/symbol *table* (facts exist; a dedicated table is still open)
- no materialized graph projections (query-time traversal only — call CTE plus in-memory build-edge BFS)
- finer invalidation scopes beyond file/producer
- corpus-scale search benchmarks (tokenizer choice open)

### Planned work

#### E1. Schema/migration framework

Replace ad-hoc migrations with a versioned migration registry.

#### E2. Entity and symbol facts

Persist canonical semantic entities as facts or normalized tables so queries do not need to reparse source.

Candidates:

- `semantic_entity`
- `symbol`
- `import`
- `reference`
- `call_candidate`

#### E3. Diagnostics facts

Add structured diagnostics for parse errors, unsupported constructs, analysis findings, and unknowns.

#### E4. Search index

Start with SQLite FTS5 if available, plus normalized tables for structured lookup. Search targets:

- symbol names
- qualified names
- file paths
- comments/docs
- diagnostic messages
- optionally source-content substrings via the FTS5 trigram tokenizer if measurements justify the extra index cost

Use ordinary tables plus SQLite recursive CTEs for bounded graph traversal; do not introduce a separate graph database or search service yet.

#### E5. Graph projections

Materialize or cache common graph views:

- call graph per project/variant
- import/dependency graph
- build dependency graph
- concept evidence graph

Store projection metadata, traversal limits, and invalidation scope. Recursive queries should be bounded by depth/node/edge limits and variant/configuration.

#### E6. Cache/artifact store

Extend `ContentCache` into a general artifact store for:

- serialized semantic files
- CFGs
- call graphs
- analysis results
- corpus outputs

Cache keys must include content, producer version, config, variant, and dependency facts.

### Acceptance criteria

- Facts can be queried by entity, variant, producer, and fact family without reparsing.
- Search finds symbols/comments/docs quickly.
- Graph queries use materialized or indexed projections where beneficial.
- Cache keys are documented and tested for invalidation correctness.
- Export/import remains lossless across schema versions.

## 2F — Concept-system maturity

### Goal

Turn the minimal concept engine into a maintainable rule/evidence system.

### Current state

Implemented (updated 2026-12-11):

- executable predicates
- match/candidate/rejected verdicts
- evidence items
- built-in `data-transformer`
- TOML concept files
- concept-to-code query
- classification facts
- module/class/type-container entity profiles (F1 done)
- per-concept TOML test suites + `strata concepts suites` (F3 done)
- `strata.toml` `[concepts] paths` project-local definition dirs (F6 done)
- concept relations v1 — `subconcept_of`/`mutually_exclusive_with`/`alternative_to`/`requires`, downgrade-only post-pass with `relation_notes` (F4 first slice)
- human confirmation/override (F5): `strata confirm`/`overrides` write `concept_override` facts; `strata concepts --db` applies them to displayed verdicts and `strata query --db` applies them before filtering — inferred facts are never mutated
- file-defined concepts participate in `strata diff` snapshots

Missing:

- scope/config conditioning
- concept discovery
- fuller relationship semantics (relations v1 is downgrade-only; no ontology/hierarchy)

(concept-definition version gating landed 2026-12-12: `version` above
`CONCEPT_DEFINITION_VERSION` (=1) is rejected at parse time —
[`../core/src/concept_file.rs`](../../core/src/concept_file.rs); builtin
override/disable landed 2026-12-11 via `[concepts] disable` + override
dispute surfacing — see F5.)

### Planned work

#### F1. Entity coverage

Add module/class/namespace entities where frontends can identify them reliably.

#### F2. Predicate vocabulary v1

*(Variant/config applicability landed 2026-12-12 as vocabulary v2:
`EntityProfile::variant` carries the entity's recorded `Variant`
(constraints, not possible values — agnostic entities have `None`),
`build_profiles` attaches the `entity_variants` map by canonical entity
id, and `variant_contains` matches rendered atoms
(`platform:…`/`build-type:…`/`cfg:…`/`version:lang=…`). Vocabulary v3
(2026-12-12) added the `all`/`not` combinators and `stage_name_contains`
direct stage-name matching. Vocabulary v4 (2026-12-12) added
`dataflow_evidence`: `EntityProfile::dataflow` carries persisted
analysis-finding counts (all nine `FINDING_FACT_TYPES` families —
`dead_store`/`unused_variable`/`unreachable_block`/`dead_branch`/
`tainted_use`/`null_use`/`none_use`/`err_use`/`uninitialized_use`;
coverage completed 2026-12-19) loaded from the fact
store by `cli::concepts::load_dataflow_evidence` — `strata concepts
--db`/`query --db` read them before classification and `strata analyze`
runs `--with-dataflow` before the concepts pass so findings from the
same run are visible; runs without a store leave the map empty and the
predicate never matches. Definition-level scope conditioning and
concept discovery remain open.)*

Catalog predicates and version the vocabulary:

- entity/location
- language/kind
- names/docs/source
- build stage/artifact
- call evidence
- data-flow evidence
- variant/config applicability
- generated/entry-point flags
- future type/effect/evidence predicates

#### F3. Concept definition tests

Add test files for each concept with positive, negative, ambiguous, and counterexample cases.

#### F4. Concept relationships

Support simple relationships first:

- subconcept
- mutually exclusive
- alternative
- requires/composed-with

Do not build a full ontology yet.

#### F5. Human confirmation

Allow user confirmations/overrides stored separately from inferred classifications, with provenance. *(Landed 2026-12-11: `strata confirm <db> <entity> <concept> --verdict V [--note]` writes `concept_override` facts — `human-confirmation` producer, `Certainty::Certain`, `SourceKind::UserInput` — `strata overrides` lists them, and `strata concepts --db`/`strata query --db` apply them to displayed/queried classifications without mutating inferred facts. Dispute/reconciliation surfacing and builtin override/disable landed 2026-12-11: `apply_overrides` records `human override (inferred: <verdict>)` in the evidence note when an asserted verdict disagrees with the inferred one, and `strata.toml` `[concepts] disable = [...]` drops named builtin definitions before file definitions compose (a disabled builtin name can be redefined by file).)*

#### F6. Configured concept paths

Let `strata.toml` declare project-local concept directories.

#### F7. Diff participation

Include file-defined concepts in semantic snapshots and diffs.

### Acceptance criteria

- Concepts can classify at least file/function/module/class entities where supported.
- Every builtin and file-defined concept has tests.
- Human overrides are distinguishable from inferred verdicts.
- Concept definitions are versioned and migrated.
- Query output exposes structured evidence, not only text.

## 2G — Plugin and CLI interface stabilization

### Goal

Make Strata scriptable and extensible without locking in accidental output formats.

### Current state

Implemented:

- plugin protocol v1
- `plugin.toml` manifests
- command schemas
- timeout/capability enforcement
- `strata-entities/1` payload
- `echo` and `classify-report` examples
- `strata-result/1` structured result envelope on every `--json` command
  (`core::result`; schema/command/request/snapshot/status/results/
  limitations/coverage/page — decision `structured-query-results.md`)
- `strata-error/1` structured errors on stderr for `--json` command
  failures (`core::error::ErrorEnvelope`; schema/code/class/message/
  context — same decision)
- `--format json|text` alias for `--json` on every structured command
  (`normalize_format_args` in `cli/src/main.rs`; `--json` retained)
- `strata analyze <dir>` umbrella command (G5 first slice):
  `cli::analyze::run` composes the repository-scoped passes —
  `entities::extract_entities`, `versions`/`deps` detection stored as
  facts, `concepts::classify_repository` + `store_classifications` —
  into one fact store (default `<dir>/.strata/facts.db`, `--db`
  override); per-function dataflow and per-entry-point call graphs
  remain single commands until their pipelines are extracted
- `PluginTrust` levels, `PluginContext`, `SUPPORTED_PAYLOADS` incl.
  `strata-result/1`
- plugin-fact provenance write path: `plugin run --db <facts.db>` stores
  `strata-facts/1` output retagged per `plugin-payload-catalog.md` §3
  (`cli::facts::import_plugin_facts`)

Missing:

- persistent/streaming protocol
- remaining payload catalog entries (`strata-diagnostics/1`,
  `strata-build-model/1`, deferred `strata-change-plan/1`)
- cursor pagination beyond `strata facts` (keyset cursors landed there and, 2026-12-12, for `strata search`/`reach`/`reach --build` — `sk:`/`rk:` tokens; legacy integer offsets still accepted; offset `--limit`/`--cursor` pagination landed for `strata findings` 2026-12-14 and for `strata dead-code`/`clusters`/`workarounds`/`overrides` 2026-12-14 via the shared `cli::page::Page` helper — display-only, `dead-code --store` still persists the full set; remaining unpaginated list surfaces are small/aggregate outputs: `versions`, `deps`, `symbols`, `entities` summaries, `disagree` unmatched lists, `overrides`-adjacent `explain`/`explain-debt`/`dossier` detail sections)
- per-command payload normalization inside `strata-result/1` `results`
- watch/incremental mode

### Planned work

#### G1. Structured CLI output

Add stable JSON output for key commands before adding more commands:

- scan
- symbols
- dataflow summary/results
- calls/callers/callees
- concepts/query
- diff
- versions
- build models
- plugin run/list

Text output should become a renderer over structured results.

#### G2. Payload catalog

Define and version payload schemas:

- `strata-entities/1` — done (stable)
- `strata-facts/1` — done (stable)
- `strata-query-result/1` — realized as `strata-result/1` (G1)
- `strata-diagnostics/1` — done (2026-12-11): `strata diagnostics`
  emits the envelope from stored `diagnostic` facts
- `strata-build-model/1` — done: `strata build-model <path> [--json]`
  emits the schema (`cli::buildmodel::BUILD_MODEL_SCHEMA`) over the
  canonical `BuildProject` (`core::build::project`)

#### G3. Plugin request context

Extend requests with:

- project root/repo identity — done (`PluginContext.project_root`)
- selected entity/query — done (`--entity` flag on `plugin run`, 2026-12-12)
- variant/configuration — done (`PluginContext.variant` from `strata.toml`/`--variant` defaults)
- analysis profile — done (`--profile` flag on `plugin run`, 2026-12-12)
- supported payload versions — done (`PluginContext.supported_payloads`)
- trust level — done (`PluginContext.trust_level` from the manifest)

#### G4. Plugin trust levels

Define:

- `trusted-local`
- `sandbox-required`
- `remote-untrusted` future

See [`../research/plugin-and-build-sandboxing.md`](../research/plugin-and-build-sandboxing.md): protocol v1 is trusted-local process isolation, not a security boundary. Do not accept remote plugins until sandboxing exists.

#### G5. Unified analysis command

`strata analyze <dir>` landed 2026-12-11 (`cli::analyze::run`): it
composes the repository-scoped passes — entities, versions (incl.
`language_capability` KB verdicts), deps, concepts — into one fact store, and `--with-callgraph`/`--with-dataflow`
opt into the expensive passes: call graphs over corpus-style entry
seeds (`calls::build_call_graph` + `store_call_edges`) and every
data-flow analysis over every supported file via the extracted
`cli::dataflow::run` pipeline (the `strata dataflow` arm now delegates
to it; output goes to a sink). `analyze::limitations` reports only the
passes not run.

### Acceptance criteria

- CLI can emit stable JSON for core commands.
- Plugin payloads are schema-versioned and documented.
- Plugins receive enough context to operate on project data.
- Plugin outputs can become facts with provenance.
- No UI or external tool needs to parse human text.

## 2H — Corpus pilot and performance baseline

### Goal

Validate Phase 2 against real projects before Phase 3 UI work.

### Current state

Research identifies candidate corpus tiers. The manifest format is
implemented (2026-12-10): `core::corpus` parses versioned TOML manifests,
`strata corpus <manifest> [--json] [--strict]` validates and lists entries,
and `corpus/manifest.toml` pins twelve entries — nine enabled pilots (the
original six plus fmt for C++, axios for JavaScript, and gson for Java) plus
three disabled candidates (fd, httpx, curl) — see
[`../decisions/corpus-manifest.md`](../decisions/corpus-manifest.md).
The runner exists (2026-12-10): `strata corpus run` checks out pinned
revisions, applies entry `subdir`/`exclusions`, and records baseline
metrics (scan/semantic coverage, parse diagnostics, optional call-graph
and data-flow coverage, timings, memory) persisted via `--baselines`;
first pilot measurements are in `corpus/baselines/`. Metrics gaps
closed 2026-12-12: per-entry semantic-artifact cache hit/miss counters
and opt-in `--with-concepts` concept-classification-distribution
metrics (profile/classification counts plus verdict histogram over the
builtin + `[concepts]`-configured catalog).

### Planned work

#### H1. Corpus manifest format

Define a manifest for corpus entries:

- project
- pinned revision
- license
- languages
- build systems
- exclusions
- expected capabilities
- known limitations
- baseline metrics

#### H2. Pilot corpus

Start with 5–10 projects, not flagship Linux/Firefox yet:

- ripgrep or fd for Rust
- a medium Go service or Kubernetes subset
- PostgreSQL/Redis subset for C
- VS Code or a smaller TypeScript app once TS frontend exists
- CPython/Django subset for Python (pytest pilot landed)
- Proton WebClients only after TS/package support is meaningful
- fmt (C++), axios (JavaScript), and gson (Java) landed 2026-12-11

#### H3. Metrics

Measure:

- scan coverage
- parse success/error recovery
- semantic coverage
- call-graph resolution rate
- data-flow coverage
- fact-store size
- runtime/memory
- cache hit rate
- invalidation cost
- concept classification distribution

#### H4. Baselines

Store baselines in docs or a dedicated corpus directory once format is decided. Do not commit huge repositories; pin external revisions and record hashes.

*(Regression comparison landed 2026-12-12: `CorpusBaseline::delta_vs` computes
per-metric `current - previous` deltas; `strata corpus run --baselines` attaches
`baseline_delta` to each entry (serialized in `--json`) and renders a `vs-base:`
suffix in text output. The baseline schema now also carries semantic-artifact
cache hit/miss counters and concept-classification profile/classification
counts (populated when `--with-concepts` runs); verdict distributions and
per-analysis fact maps remain full-metrics-only.)*

### Acceptance criteria

- Corpus manifest format exists.
- At least one real project per implemented language family has a pilot run.
- Performance bottlenecks are documented with measurements.
- Phase 3 UI work has latency/scale targets from real data.

## Phase 2 decision gates

### Gate 1: before next language frontend

- Entity identity contract decided
- Semantic model version/extensions decided
- Provenance/fact versioning decided
- Variant derivation rules documented

### Gate 2: before storage expansion

- Migration framework chosen
- Entity/symbol fact shape decided
- Search/index strategy chosen
- Cache key contract documented

### Gate 3: before UI work

- Structured query/output API exists
- Diagnostics model exists
- Corpus baseline exists for at least medium projects
- LSP/query research completed

### Gate 4: before ambitious analyses

- Interprocedural contract exists
- Uncertainty/certainty propagation exists
- Analysis profiles exist
- Performance budget is measured

## Risks specific to Phase 2

- **Schema churn:** adding many producers before versioning will make migration painful.
- **Over-generalization:** canonical models can become lowest-common-denominator IRs if language specifics are lost.
- **Frontend breadth trap:** adding Java before TypeScript/C++ depth may repeat early coverage without depth.
- **Analysis hype:** symbolic execution/model checking before evidence contracts will produce unexplainable results.
- **Storage premature optimization:** do not replace SQLite until measurements justify it.
- **Plugin security drift:** v1 plugins are trusted-local; do not market or accept them as sandboxed.
- **Corpus neglect:** fixtures can stay green while real projects expose systemic gaps.

## Related documents

- [`../development/implementation-roadmap.md`](../development/implementation-roadmap.md)
- [`master-plan.md`](master-plan.md)
- [`integration-contracts.md`](integration-contracts.md)
- [`research-backlog.md`](research-backlog.md)
- [`../research/prior-art-open-source-projects.md`](../research/prior-art-open-source-projects.md)
- [`../research/programming-language-landscape.md`](../research/programming-language-landscape.md)
- [`../research/real-world-corpus-projects.md`](../research/real-world-corpus-projects.md)
- [`../research/code-intelligence-interchange-schemas.md`](../research/code-intelligence-interchange-schemas.md)
- [`../research/frontend-and-search-substrate-options.md`](../research/frontend-and-search-substrate-options.md)
- [`../research/plugin-and-build-sandboxing.md`](../research/plugin-and-build-sandboxing.md)
- [`../research/historical-entity-identity.md`](../research/historical-entity-identity.md)
- [`../architecture/detection-capabilities.md`](../architecture/detection-capabilities.md) — catalog of detectable defect/error classes

## Evidence basis

Based on `docs/project-status.md`, `docs/development/implementation-roadmap.md`, architecture docs, decisions, prior research, new research notes on code-intelligence schemas, frontend/search substrates, plugin/build sandboxing, and historical entity identity, and source inspection on 2026-12-08. Sequencing recommendations are planning judgments, not implemented facts.

## Last updated

2026-12-19
