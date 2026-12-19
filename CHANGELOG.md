# Changelog

All notable changes to Strata are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

This file is generated from conventional commits by
[release-plz](https://github.com/release-plz/release-plz) — see
`release-plz.toml` and `docs/decisions/release-process.md`. Do not edit
release sections by hand; manual context belongs in the GitHub release
notes or docs.

## [Unreleased]

## [0.1.2](https://github.com/syntacticsinner/strata/compare/v0.1.1...v0.1.2) - 2026-12-19

### Added

- *(cli)* api --variant-diff for per-variant API surface comparison (X19) ([#402](https://github.com/syntacticsinner/strata/pull/402))
- *(entities)* X19 remainder — api --variant, Java/C++ visibility defaults ([#397](https://github.com/syntacticsinner/strata/pull/397))
- *(cli)* strata api command — symbol_visibility API surface (X19) ([#394](https://github.com/syntacticsinner/strata/pull/394))
- *(entities)* symbol visibility + public/protected dead-code roots (X19) ([#393](https://github.com/syntacticsinner/strata/pull/393))
- *(entities)* symbol attributes + attribute-marked test roots (X16/X2) ([#392](https://github.com/syntacticsinner/strata/pull/392))
- *(dataflow)* trip-count exact flag + exit-analysis step guard (X10) ([#390](https://github.com/syntacticsinner/strata/pull/390))
- *(dataflow)* trip-count induction analysis (X10) ([#387](https://github.com/syntacticsinner/strata/pull/387))
- *(dataflow)* induction-exit post-loop exit-value analysis (X10) ([#385](https://github.com/syntacticsinner/strata/pull/385))
- *(cli)* test-impact --candidates + pagination-aware diagnostics suppression ([#370](https://github.com/syntacticsinner/strata/pull/370))
- X9 statement-level panic suppression, X10 Go clause induction, X28 dead-code listing ([#369](https://github.com/syntacticsinner/strata/pull/369))
- interval expr guards, diagnostics suppression + rule_id (X28) ([#368](https://github.com/syntacticsinner/strata/pull/368))
- *(dataflow)* Result-variant state tracking — X12 Result slice ([#355](https://github.com/syntacticsinner/strata/pull/355))
- *(dataflow)* option-variant state tracking — X12 first slice ([#354](https://github.com/syntacticsinner/strata/pull/354))
- *(dataflow)* error-path analysis + Cargo glob hardening (X9 consumer, 4.4) ([#345](https://github.com/syntacticsinner/strata/pull/345))
- *(dataflow)* induction-bounds analysis + build-parser depth bounds (X10 consumer, roadmap 4.4) ([#344](https://github.com/syntacticsinner/strata/pull/344))
- enum-variant symbols + build-parser recursion bounds (X12 prereq, 4.4) ([#341](https://github.com/syntacticsinner/strata/pull/341))
- *(dataflow)* error-flow + loop-induction CFG annotations (X9/X10 first slices) ([#339](https://github.com/syntacticsinner/strata/pull/339))
- *(cli)* offset pagination for report commands + corpus run --resume ([#338](https://github.com/syntacticsinner/strata/pull/338))
- corpus resilience, maybe-null analysis, findings pagination ([#337](https://github.com/syntacticsinner/strata/pull/337))
- corpus-mutate planted-defect generation (X36 mutate slice) ([#319](https://github.com/syntacticsinner/strata/pull/319))
- findings-lifecycle remainders — suppress paths, disagree families, CFG premise links ([#318](https://github.com/syntacticsinner/strata/pull/318))
- diagnostic rule_id plumbing + disagree rule histograms (X39) ([#315](https://github.com/syntacticsinner/strata/pull/315))
- lower dead fallthrough into unreachable blocks (X36 gap) ([#314](https://github.com/syntacticsinner/strata/pull/314))
- strata disagree inter-analyzer agreement report (X39 first slice) ([#312](https://github.com/syntacticsinner/strata/pull/312))
- strata eval planted-bug expectation harness (X36 first slice) ([#311](https://github.com/syntacticsinner/strata/pull/311))
- strata bundle evidence export + adversarial corpus fixture (X40/X38/X27) ([#308](https://github.com/syntacticsinner/strata/pull/308))
- strata.toml finding suppressions for strata findings (X28 first slice) ([#307](https://github.com/syntacticsinner/strata/pull/307))
- strata test-impact + impact counterfactual queries (X16/X32 first slices) ([#306](https://github.com/syntacticsinner/strata/pull/306))
- strata dossier entity-card command (X43 first slice) ([#304](https://github.com/syntacticsinner/strata/pull/304))
- comment facts, workaround archaeology, findings --base forwarding (X18/X34/X27) ([#303](https://github.com/syntacticsinner/strata/pull/303))
- dependency spec-sanity oracle and findings --base git diff (X7/X34) ([#301](https://github.com/syntacticsinner/strata/pull/301))
- derived_from links, generalized clusters, dead-code detection (X27/X29/X2) ([#300](https://github.com/syntacticsinner/strata/pull/300))
- finding explanation surfaces — explain, explain-debt, clusters (X27/X35/X29) ([#299](https://github.com/syntacticsinner/strata/pull/299))
- variant-differential findings and filesystem oracles (X6/X7) ([#298](https://github.com/syntacticsinner/strata/pull/298))
- ruff/eslint ingest, findings --compare, model consistency oracles (X5/X3/X7) ([#297](https://github.com/syntacticsinner/strata/pull/297))
- *(ingest)* add strata ingest rustc for external diagnostic facts (capability X5 first slice) ([#295](https://github.com/syntacticsinner/strata/pull/295))
- *(findings)* add SARIF 2.1.0 export via strata findings --sarif (capability X4 first slice) ([#293](https://github.com/syntacticsinner/strata/pull/293))
- *(findings)* add finding baselines and strata findings command (capability X3 first slice) ([#291](https://github.com/syntacticsinner/strata/pull/291))
- *(dataflow)* add uninitialized-uses analysis (capability X1 first slice) ([#288](https://github.com/syntacticsinner/strata/pull/288))
- *(dataflow)* effect-analysis summaries + owed decision records (2D/D6 item 5) ([#281](https://github.com/syntacticsinner/strata/pull/281))
- *(store)* keyset cursor pagination for search/reach (2G/G1) ([#279](https://github.com/syntacticsinner/strata/pull/279))
- *(dataflow)* definitely-null analysis over CFG (2D/D6 item 4) ([#278](https://github.com/syntacticsinner/strata/pull/278))
- *(core,cli)* data-flow evidence predicates for concepts (2F/F2, vocabulary v4) ([#268](https://github.com/syntacticsinner/strata/pull/268))
- *(deadcode)* honor attribute-level suppressions (X18) ([#401](https://github.com/syntacticsinner/strata/pull/401))
- *(frontends)* flipped-comparison induction producers (X10) ([#386](https://github.com/syntacticsinner/strata/pull/386))
- *(dataflow)* descending loop-induction bounds (X10) ([#379](https://github.com/syntacticsinner/strata/pull/379))
- *(dataflow)* X9 error-flow propagation/suppression + X12 or-pattern narrowing ([#367](https://github.com/syntacticsinner/strata/pull/367))
- *(frontends)* tag catch-handler and diverging-macro error edges (X9) ([#359](https://github.com/syntacticsinner/strata/pull/359))
- *(dataflow)* variant-pattern narrowing — X12 match/if-let slice ([#356](https://github.com/syntacticsinner/strata/pull/356))
- round 1 — AUDIT-FE-001 fix, plugin env/rlimits, security inputs, X12 decision ([#353](https://github.com/syntacticsinner/strata/pull/353))
- *(semantic)* Python Enum member variant symbols (X12 continuation) ([#347](https://github.com/syntacticsinner/strata/pull/347))
- populate Strata-side diagnostic rule_ids (X39) ([#316](https://github.com/syntacticsinner/strata/pull/316))
- *(frontends)* while-style loop induction producers for C/C++, JS/TS, Java, Go (X10) ([#382](https://github.com/syntacticsinner/strata/pull/382))
- *(frontends)* descending induction producers for JS/TS, Java, Go, Python (X10) ([#380](https://github.com/syntacticsinner/strata/pull/380))
- *(java)* for-clause induction bounds (X10) ([#376](https://github.com/syntacticsinner/strata/pull/376))
- *(python)* range() for-loop induction bounds (X10) ([#375](https://github.com/syntacticsinner/strata/pull/375))
- *(js)* three-clause for induction bounds for JS/TS (X10) ([#374](https://github.com/syntacticsinner/strata/pull/374))
- *(c)* for-clause induction bounds for C/C++ (X10) ([#373](https://github.com/syntacticsinner/strata/pull/373))
- *(rust)* lower compound assignments to defs (X10 += induction) ([#372](https://github.com/syntacticsinner/strata/pull/372))
- *(rust)* while-loop induction bounds (X10 remainder) ([#371](https://github.com/syntacticsinner/strata/pull/371))
- *(rust)* record may-panic error edges for assert-family macros (X9) ([#363](https://github.com/syntacticsinner/strata/pull/363))
- *(rust)* record may-panic error edges for unwrap/expect calls (X9) ([#362](https://github.com/syntacticsinner/strata/pull/362))
- *(rust)* pin complement variant on match catch-all arms (X12) ([#360](https://github.com/syntacticsinner/strata/pull/360))
- *(frontends)* variant-pattern narrowing remainder — let-else + if-let-else (X12) ([#357](https://github.com/syntacticsinner/strata/pull/357))

### Fixed

- *(concepts)* count all finding families in dataflow_evidence ([#415](https://github.com/syntacticsinner/strata/pull/415))
- PRs #338-#341 batch-audit findings (resume identity, page limit 0, induction inclusive) ([#343](https://github.com/syntacticsinner/strata/pull/343))
- *(frontends)* bound tree-walk recursion depth across all frontends (AUDIT-SEC-001) ([#335](https://github.com/syntacticsinner/strata/pull/335))
- emit use-def chains for dead defs; measure link resolution (AUDIT-CLI-004, X35) ([#309](https://github.com/syntacticsinner/strata/pull/309))
- *(cli)* normalize effect-analysis JSON site kinds + batch audit ([#282](https://github.com/syntacticsinner/strata/pull/282))
- *(core)* match @SuppressWarnings array-initializer form (AUDIT-CORE-001) ([#408](https://github.com/syntacticsinner/strata/pull/408))
- *(core)* distinguish direct test markers from cfg gates (X16/X2) ([#403](https://github.com/syntacticsinner/strata/pull/403))
- *(build)* meter Cargo exclude-pattern evaluations (AUDIT-BUILD-013) ([#350](https://github.com/syntacticsinner/strata/pull/350))
- *(build)* glob budget sharing + X12 C++/Java variant symbols ([#346](https://github.com/syntacticsinner/strata/pull/346))
- mark uninitialized declarations so uninitialized-uses fires (X36 gap) ([#313](https://github.com/syntacticsinner/strata/pull/313))
- tighten workaround suppression needles to directive shapes (AUDIT-CLI-003) ([#310](https://github.com/syntacticsinner/strata/pull/310))
- *(frontends)* repair three Rust CFG lowering precision bugs ([#290](https://github.com/syntacticsinner/strata/pull/290))
- *(frontends)* add for-loop exhaustion edge in Rust/Python CFGs ([#285](https://github.com/syntacticsinner/strata/pull/285))
- *(frontends)* record CallRecord for JS/TS new_expression ([#267](https://github.com/syntacticsinner/strata/pull/267))

### Other

- *(cli)* correct api --visibility label vocabulary ([#395](https://github.com/syntacticsinner/strata/pull/395))
- *(corpus)* speed up corpus run, refresh baselines, surface entry failures ([#336](https://github.com/syntacticsinner/strata/pull/336))
- digest-skip entities, concepts, and callgraph passes on warm analyze (roadmap 4.1) ([#334](https://github.com/syntacticsinner/strata/pull/334))
- digest-skip incremental analyze --with-dataflow reruns (roadmap 4.1 B8) ([#332](https://github.com/syntacticsinner/strata/pull/332))
- split analyze dataflow compute from fact-store writes (roadmap 4.1) ([#331](https://github.com/syntacticsinner/strata/pull/331))
- parallelize corpus dataflow metrics (roadmap 4.1) ([#329](https://github.com/syntacticsinner/strata/pull/329))
- parallelize callgraph seeds and concepts profiles (roadmap 4.1) ([#328](https://github.com/syntacticsinner/strata/pull/328))
- memoize tree_key file digests across project-loader seeds (roadmap 4.1) ([#327](https://github.com/syntacticsinner/strata/pull/327))
- evidence index projection + rayon entities parallelism (roadmap 4.1) ([#325](https://github.com/syntacticsinner/strata/pull/325))
- default analysis cache, per-kind metrics, analyze timings, store pragmas (roadmap 4.1) ([#324](https://github.com/syntacticsinner/strata/pull/324))
- determinism fix, callgraph memoization, cache completion (roadmap 4.1) ([#323](https://github.com/syntacticsinner/strata/pull/323))
- fix concept/call-graph hot spots (roadmap 4.1) ([#321](https://github.com/syntacticsinner/strata/pull/321))
- batch fact-store writes into transactions (roadmap 4.1) ([#320](https://github.com/syntacticsinner/strata/pull/320))
- findings-lifecycle batch audit + dossier anchor/error fixes ([#305](https://github.com/syntacticsinner/strata/pull/305))
- *(build)* dedicated hostile-input security suite (roadmap 4.4) ([#348](https://github.com/syntacticsinner/strata/pull/348))

## [0.1.1](https://github.com/syntacticsinner/strata/compare/v0.1.0...v0.1.1) - 2026-12-12

### Other

- update Cargo.lock dependencies

## [0.1.0](https://github.com/syntacticsinner/strata/releases/tag/v0.1.0) - 2026-12-12

### Added

- *(core,cli)* interprocedural const-prop consumer + variant_contains predicate ([#265](https://github.com/syntacticsinner/strata/pull/265))
- CFG function ids, analysis profiles, pass graph, corpus baseline metrics (2D/D1, 2D/D2, 2D/D5, 2H/H4) ([#264](https://github.com/syntacticsinner/strata/pull/264))
- *(dataflow)* populate summary evidence in all CFG lowerings (2D/D4) ([#262](https://github.com/syntacticsinner/strata/pull/262))
- *(core,cli)* interprocedural constant summaries, corpus baseline deltas, bounded build reach ([#260](https://github.com/syntacticsinner/strata/pull/260))
- *(cli,core)* reference facts, corpus cache/concept metrics, reach --build ([#258](https://github.com/syntacticsinner/strata/pull/258))
- *(core,cli)* persist BuildProject facts and diff canonical build entities ([#254](https://github.com/syntacticsinner/strata/pull/254))
- *(core)* Maven/Gradle BuildProject lowerings (2B remainder) ([#253](https://github.com/syntacticsinner/strata/pull/253))
- canonical build evidence in concept profiles + strata-build-model/1 payload (2B/2G) ([#251](https://github.com/syntacticsinner/strata/pull/251))
- *(core)* canonical BuildProject model + tsconfig field provenance (2B/B1) ([#249](https://github.com/syntacticsinner/strata/pull/249))
- *(build)* tsconfig build model and concepts disable (2C/2F) ([#245](https://github.com/syntacticsinner/strata/pull/245))
- *(agent)* dev-support environment, verification-audit fixes, planning reconciliation ([#244](https://github.com/syntacticsinner/strata/pull/244))
- *(analyze)* store language_capability facts in strata analyze ([#242](https://github.com/syntacticsinner/strata/pull/242))
- *(facts)* offset cursor pagination for search and reach ([#241](https://github.com/syntacticsinner/strata/pull/241))
- *(facts)* language_capability facts from versions --capabilities ([#237](https://github.com/syntacticsinner/strata/pull/237))
- *(core)* language capability knowledge base (audit F3) ([#236](https://github.com/syntacticsinner/strata/pull/236))
- *(cli)* extract dataflow pipeline; analyze --with-dataflow/--with-callgraph ([#234](https://github.com/syntacticsinner/strata/pull/234))
- *(facts)* keyset pagination for strata callers/callees ([#232](https://github.com/syntacticsinner/strata/pull/232))
- *(cli)* strata diagnostics command emitting strata-diagnostics/1 ([#231](https://github.com/syntacticsinner/strata/pull/231))
- *(cli)* strata analyze umbrella command (G5 first slice) ([#229](https://github.com/syntacticsinner/strata/pull/229))
- *(cli)* plugin-fact provenance write path via plugin run --db ([#227](https://github.com/syntacticsinner/strata/pull/227))
- *(core)* keyset cursor pagination for strata facts ([#226](https://github.com/syntacticsinner/strata/pull/226))
- *(core)* populate snapshot revision and config fingerprint ([#225](https://github.com/syntacticsinner/strata/pull/225))
- *(cli)* --format json|text alias for --json commands ([#224](https://github.com/syntacticsinner/strata/pull/224))
- *(cli)* strata-error/1 structured errors for --json commands ([#223](https://github.com/syntacticsinner/strata/pull/223))
- *(cli)* strata concepts suites command for per-concept test suites ([#222](https://github.com/syntacticsinner/strata/pull/222))
- *(cli)* strata-result/1 envelope for all --json output (2G/G1) ([#218](https://github.com/syntacticsinner/strata/pull/218))
- Java frontend depth (Tier 1-3-lite) + Maven/Gradle build models ([#217](https://github.com/syntacticsinner/strata/pull/217))
- *(dataflow)* taint sink attribution via call_context (2D/D6) ([#215](https://github.com/syntacticsinner/strata/pull/215))
- interprocedural parameter/return constant summaries (2D/D4) ([#198](https://github.com/syntacticsinner/strata/pull/198))
- *(dataflow)* taint analysis over unmodeled definition sources (2D/D6) ([#207](https://github.com/syntacticsinner/strata/pull/207))
- *(corpus)* strata corpus run pilot runner with baseline metrics (2H) ([#206](https://github.com/syntacticsinner/strata/pull/206))
- *(dataflow)* interval analysis + interval-guided branch pruning (2.2) ([#203](https://github.com/syntacticsinner/strata/pull/203))
- *(dataflow)* add branch guards and branch-pruning analysis (2.2) ([#201](https://github.com/syntacticsinner/strata/pull/201))
- Cargo alternate-registry deps + Meson nested call recording (2.4) ([#200](https://github.com/syntacticsinner/strata/pull/200))
- add corpus manifest format, strata corpus command, and pilot manifest (2H/H1) ([#199](https://github.com/syntacticsinner/strata/pull/199))
- *(meson)* model run_command/generator result objects ([#185](https://github.com/syntacticsinner/strata/pull/185))
- add fact-store lookup columns for remaining fact families ([#184](https://github.com/syntacticsinner/strata/pull/184))
- tag strata entities facts with Go/Rust variants ([#183](https://github.com/syntacticsinner/strata/pull/183))
- apply compile-command variants to entities and C/C++ includes ([#182](https://github.com/syntacticsinner/strata/pull/182))
- *(cli)* apply compile-command defines to C/C++ concept entity variants ([#181](https://github.com/syntacticsinner/strata/pull/181))
- *(cli)* apply compile-command defines to C/C++ call-edge variants ([#180](https://github.com/syntacticsinner/strata/pull/180))
- *(cli)* compile-command-driven C/C++ preprocessor variants (2.1/2.4) ([#179](https://github.com/syntacticsinner/strata/pull/179))
- *(frontends)* add C++ Tier 3-lite call graph (2.1)
- *(frontends)* add C++ CFG lowering and data-flow analyses (2.1)
- *(frontends)* add C++ Tier 1-2 frontend (2.1)
- *(core)* add CMake platform presets for if() conditions (2.4)
- *(core)* model Makefile target-specific variables (1.1/2.4)
- *(core)* model Makefile pattern rules with stem matching (1.1/2.4)
- *(core,cli)* classify npm dependency version specs (2.4)
- *(core,cli)* npm lifecycle script ordering (2.4)
- *(core,cli)* record Meson run_command() and generator() calls (2.4)
- *(core,cli)* evaluate npm versioned exports/imports conditions (2.4)
- *(core,cli)* resolve npm wildcard subpath export patterns (2.4)
- *(core,cli)* support meson.options options file (2.4)
- *(dataflow)* statement-granularity liveness (2.2)
- *(build)* evaluate npm exports/imports conditions (2.4)
- *(dataflow)* record expression uses for available-expressions (2.2)
- *(facts)* index symbol names and concept classifications (2.3)
- *(build)* model CMake cache variables and unset() (2B)
- *(core,cli)* model package.json exports/imports conditional maps (2B)
- *(frontends,cli)* TypeScript CFG lowering for data-flow analyses (2C)
- *(frontends,cli)* TypeScript frontend Tier 1-2 with shared module call graphs (2C)
- *(core,cli)* structured fact-store query API and strata facts command (2E)
- *(core,cli)* CMakePresets.json build-model parser (2B/B4)
- *(core,cli)* persist unresolved call-target candidates as facts (2E/E2)
- *(core)* per-concept TOML test suites (2F/F3)
- *(core,cli)* analysis-pass metadata contract + registry (2D/D1)
- *(core,cli)* lockfile dependency-version detection (2B/B3)
- *(core,cli)* compile_commands.json build-model importer (2B/B2)
- *(core,frontends,cli)* symbol container/qualified-name fields (2A/A4)
- *(core,cli)* content-addressed semantic-file artifact cache (2E/E6) ([#149](https://github.com/syntacticsinner/strata/pull/149))
- *(core,cli)* bounded call-graph reachability via recursive CTE (2E/E5)
- *(core,cli)* FTS5 search index over the fact store (2E/E4)
- *(core,frontends,cli)* structured diagnostic facts (2E/E3)
- *(core,cli)* plugin trust levels and request context (2G/G3+G4)
- *(cli,core)* add --json output to strata dataflow (2G/G1)
- *(cli)* add --json output to strata confirm and overrides (2G/G1)
- *(cli)* add --json output to strata config (2G/G1)
- *(cli)* add --json output to build-model commands (2G/G1)
- *(cli)* add --json output to strata entities and plugin list (2G/G1)
- *(cli)* add --json output to strata callers/callees (2G/G1)
- *(concepts)* human verdict overrides as concept_override facts (2F/F5)
- *(diff)* include file-defined concepts in semantic diffs (2F/F7)
- *(cli)* add --json output to strata concepts and query (2G/G1)
- *(cli)* add --json output to strata scan (2G/G1)
- *(cli)* add --json output to strata diff (2G/G1)
- *(cli)* add --json output to strata calls (2G/G1)
- *(cli)* add --json structured output to versions and symbols (2G/G1)
- *(concepts)* classify module and type-container entities (2F/F1)
- *(entities)* add strata entities semantic-fact extraction (2E/E2) ([#124](https://github.com/syntacticsinner/strata/pull/124))
- unused-variable and unreachable-block analyses (2D/D6.1+D6.2) ([#123](https://github.com/syntacticsinner/strata/pull/123))
- strata.toml-declared concept paths (2F/F6) ([#122](https://github.com/syntacticsinner/strata/pull/122))
- Phase 2A contract/schema hardening (entity keys, provenance envelope, schema versioning) ([#120](https://github.com/syntacticsinner/strata/pull/120))
- *(diff)* detect body-only symbol changes via fingerprints ([#116](https://github.com/syntacticsinner/strata/pull/116))
- *(build)* add package.json build-model parser ([#115](https://github.com/syntacticsinner/strata/pull/115))
- *(plugin)* serialize strata entities for plugin payloads ([#114](https://github.com/syntacticsinner/strata/pull/114))
- *(concepts)* add versioned TOML concept definition files ([#113](https://github.com/syntacticsinner/strata/pull/113))
- *(plugin)* add per-command input/output schemas to plugin.toml ([#111](https://github.com/syntacticsinner/strata/pull/111))
- *(build)* add Meson.build parser and strata meson command ([#110](https://github.com/syntacticsinner/strata/pull/110))
- *(plugin)* add out-of-process plugin runtime (protocol v1) ([#109](https://github.com/syntacticsinner/strata/pull/109))
- *(dataflow)* add available-expressions analysis ([#108](https://github.com/syntacticsinner/strata/pull/108))
- *(storage)* calls graph caching and per-function fact index
- *(dataflow)* evaluate arithmetic expressions in constant propagation
- *(cargo)* patch version compatibility and unused-patch reporting
- add content-addressed CFG cache for strata dataflow
- add constant-propagation analysis over CFGs ([#102](https://github.com/syntacticsinner/strata/pull/102))
- add JavaScript frontend with call graph, CFG, and data-flow support ([#101](https://github.com/syntacticsinner/strata/pull/101))
- Phase 2 CFG gap closures (value-position control flow, async blocks, ? operands) + variant-scoped invalidation ([#98](https://github.com/syntacticsinner/strata/pull/98))
- *(core)* per-directory nested strata.toml configs in scans ([#92](https://github.com/syntacticsinner/strata/pull/92))
- Phase 2 increments — concept-fact invalidation, invalidation index, labeled CFG jumps ([#82](https://github.com/syntacticsinner/strata/pull/82))
- *(core)* add scoped fact invalidation for analysis reruns
- *(core)* apply Cargo [patch] entries to registry dependencies
- *(core)* index call-edge endpoints for graph queries
- *(core)* add available-definitions data-flow analysis
- *(core)* model Cargo dependency package rename key
- *(cli)* tag concept_classification facts with per-entity variants
- *(frontends)* variant-tag Go call edges from merged file build constraints
- *(frontends)* C preprocessor-conditional variant tagging for data-flow facts ([#59](https://github.com/syntacticsinner/strata/pull/59))
- *(frontends)* Go build-constraint variant tagging for data-flow facts ([#58](https://github.com/syntacticsinner/strata/pull/58))
- *(core)* model Cargo profile package/build-override settings ([#57](https://github.com/syntacticsinner/strata/pull/57))
- *(core)* layer user-global strata.toml [analysis] defaults ([#56](https://github.com/syntacticsinner/strata/pull/56))
- [analysis] enabled engines, Cargo/CMake build-model depth, VCS ignores, config diff ([#55](https://github.com/syntacticsinner/strata/pull/55))
- *(core)* tag generated files via strata.toml scan options ([#53](https://github.com/syntacticsinner/strata/pull/53))
- *(frontends)* C call graph and CFG lowering (Tier 3-lite parity with Go) ([#52](https://github.com/syntacticsinner/strata/pull/52))
- *(core)* add available-variables data-flow analysis ([#50](https://github.com/syntacticsinner/strata/pull/50))
- *(frontends)* add C frontend Tier 1-2 ([#49](https://github.com/syntacticsinner/strata/pull/49))
- *(cli)* record project-config fingerprint in all fact producers ([#47](https://github.com/syntacticsinner/strata/pull/47))
- *(core)* per-project strata.toml config with scan exclusions ([#45](https://github.com/syntacticsinner/strata/pull/45))
- *(core)* parse Cargo target required-features ([#43](https://github.com/syntacticsinner/strata/pull/43))
- *(core)* resolve Cargo workspace inheritance ([#42](https://github.com/syntacticsinner/strata/pull/42))
- variant configuration queries and Rust cfg derivation ([#39](https://github.com/syntacticsinner/strata/pull/39))
- variant dimension for fact store ([#37](https://github.com/syntacticsinner/strata/pull/37))
- canonical language semantic model in core ([#36](https://github.com/syntacticsinner/strata/pull/36))
- *(core)* add lossless fact-store export/import (roadmap 2.6) ([#32](https://github.com/syntacticsinner/strata/pull/32))
- *(core)* persist language/toolchain version declarations as facts ([#31](https://github.com/syntacticsinner/strata/pull/31))
- *(core)* detect declared language/toolchain versions (roadmap 2.7)
- *(core)* add CMakeLists.txt build-model parser
- *(frontends)* Go CFG lowering; dataflow analyses run on .go
- *(concepts)* feed Go call-graph and symbol evidence into profiles
- *(frontends)* Go project call graph via go.mod module mapping
- *(frontends)* add Go Tier 1-2 frontend via tree-sitter
- *(dataflow)* add use-def chains analysis (#2.2) ([#24](https://github.com/syntacticsinner/strata/pull/24))
- *(frontends)* Python CFG lowering; dataflow analyses run on .py (#2.2) ([#23](https://github.com/syntacticsinner/strata/pull/23))
- *(dataflow)* add dead-store detection over function CFGs (#2.2) ([#22](https://github.com/syntacticsinner/strata/pull/22))
- *(concepts)* feed Python call-graph evidence into entity profiles ([#19](https://github.com/syntacticsinner/strata/pull/19))
- *(frontends)* Python call graph via project module resolution ([#18](https://github.com/syntacticsinner/strata/pull/18))
- *(build)* add Cargo.toml manifest parsing and strata cargo ([#16](https://github.com/syntacticsinner/strata/pull/16))
- *(dataflow)* liveness analysis over function CFGs ([#15](https://github.com/syntacticsinner/strata/pull/15))
- *(frontends)* Rust call graph and call-graph concept evidence ([#14](https://github.com/syntacticsinner/strata/pull/14))
- *(diff)* add semantic diff between project revisions (#1.10) ([#11](https://github.com/syntacticsinner/strata/pull/11))
- *(concepts)* add concept-to-code query navigation (#1.9) ([#10](https://github.com/syntacticsinner/strata/pull/10))
- *(concepts)* add executable concept definitions and data-transformer (#1.8) ([#9](https://github.com/syntacticsinner/strata/pull/9))
- *(dataflow)* add reaching-definitions analysis over Rust CFGs (#1.7) ([#8](https://github.com/syntacticsinner/strata/pull/8))
- *(build)* add generated artifact tracking ([#6](https://github.com/syntacticsinner/strata/pull/6))
- *(frontends)* add Python frontend with Tier 1-2 support ([#5](https://github.com/syntacticsinner/strata/pull/5))
- *(frontends)* add Rust frontend with Tier 1-2 support ([#3](https://github.com/syntacticsinner/strata/pull/3))
- *(core)* add Makefile build-model parser and vertical-slice fixture ([#2](https://github.com/syntacticsinner/strata/pull/2))
- Phase 0 foundation — Cargo workspace, CI, repository scanner ([#1](https://github.com/syntacticsinner/strata/pull/1))

### Fixed

- *(cli)* relativize build-model fact paths; tsconfig package extends; concept version gate ([#256](https://github.com/syntacticsinner/strata/pull/256))
- resolve session-batch audit findings AUDIT-BUILD-001 and AUDIT-CONCEPT-001 ([#248](https://github.com/syntacticsinner/strata/pull/248))
- close fact-store information-loss gaps ([#38](https://github.com/syntacticsinner/strata/pull/38))

### Other

- *(cli)* derive dataflow pass names from core registries (2D/D1) ([#246](https://github.com/syntacticsinner/strata/pull/246))
- *(corpus)* Java data-flow metrics via java::cfg ([#240](https://github.com/syntacticsinner/strata/pull/240))
- *(corpus)* Java call-graph coverage + gson pilot entry ([#239](https://github.com/syntacticsinner/strata/pull/239))
- *(deps)* bump rusqlite from 0.41.1 to 0.43.0 ([#211](https://github.com/syntacticsinner/strata/pull/211))
- *(release)* automate releases with release-plz ([#208](https://github.com/syntacticsinner/strata/pull/208))
- Merge pull request #140 from syntacticsinner/feature/build-json
- Merge pull request #139 from syntacticsinner/feature/misc-json
- merge main: resolve concepts.md conflict (F5 overrides + F7 diff)
- Merge pull request #133 from syntacticsinner/feature/concepts-json
- Merge pull request #130 from syntacticsinner/feature/diff-json
- Merge pull request #127 from syntacticsinner/feature/concept-verdict-tests
- Merge pull request #126 from syntacticsinner/feature/json-output
- *(cli)* use for loop over args iterator
- *(concepts)* cover all verdicts for file-defined concepts (2F/F3)
- *(build)* group build-system parsers under core::build ([#118](https://github.com/syntacticsinner/strata/pull/118))
- *(cli)* cover available-definitions in pipeline integration test
- *(cli)* end-to-end pipeline suite; split cli into lib+bin (#1.11) ([#12](https://github.com/syntacticsinner/strata/pull/12))
