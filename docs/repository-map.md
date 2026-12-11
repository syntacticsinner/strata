# Repository Map

This document provides an atlas of the repository's directories and subsystems. As the repository grows, this will serve as a navigable index to important files and their roles.

**Current status:** Phase 1 vertical slice complete and Phase 2 started. The Rust workspace, CI, scanner, build-model parsers, fact store, graph/data-flow libraries, Rust/Python/Go/C/JavaScript/TypeScript/C++ frontends, call graphs, concepts/query, semantic diff, version detection, variants, and `strata.toml` config exist; deeper tiers, additional languages, and most proposed subsystems remain future work.

## Implemented subsystems

### `core/` — strata-core (library)

- **Purpose:** Core platform: file/project models, durable identifiers, graph and query services, diagnostics, incremental analysis
- **Current contents:**
  - `src/lib.rs` (crate root)
  - `src/scan.rs` (repository scanning and language detection)
  - `src/build/mod.rs` (Makefile-subset build-model parser, generated-artifact detection)
  - `src/build/cargo.rs` (Cargo.toml-subset manifest parser: targets, dependencies with patch application + version-req compatibility and unused-patch reporting, features)
  - `src/build/cmake.rs` (CMakeLists.txt-subset parser: targets, variables incl. `list(APPEND)`, custom commands, include/subdirectory refs with `CMAKE_MODULE_PATH` resolution, `if`/`elseif`/`else` condition evaluation, global cache variables (`set(... CACHE|INTERNAL)`/`option()`/`unset()` with normal-var shadowing), per-directory variable scopes, `return()`)
  - `src/build/meson.rs` (meson.build-subset parser: `project()` metadata, `executable`/`library`/`shared_library`/`static_library`/`both_libraries`/`jar` targets incl. the `target = fn(...)` idiom with sources/includes/dependencies/install/outputs, `custom_target()`/`configure_file()` outputs, `dependency()`/`subdir()` refs with parent-scope variables + once-per-file cycle guard, `run_command()`/`generator()` result objects (`.returncode()` under `check:`, `.process()` output wiring), `custom_target()` `input:`/`command:`, `meson_options.txt`/`meson.options` `option()` declarations resolved via `get_option()`, decidable `if`/`elif`/`else` branch selection, `foreach` array/dict iteration with loop-var binding)
  - `src/build/package_json.rs` (package.json-subset parser: package metadata, `main`/`module`/`types`/`typings` entries, `bin` string/object forms, `scripts`, four dependency sections, `workspaces` glob resolution, `engines`, `exports`/`imports` conditional maps (`ExportMap`/`ExportTarget`: subpath/`#` keys -> path/blocked/conditions/fallbacks trees))
  - `src/build/compile_commands.rs` (compile_commands.json database parser: `arguments`/`command` entry forms with a POSIX-ish command splitter, `directory`/`file`/`output` path resolution, `-D`/`-I`/`-isystem`/`-iquote`/`-std` flag extraction, `CompileEntry::{defined_macros,include_directories}`, `find_for_file`/`CompileCommandResolver` directory discovery at `compile_commands.json` or `build/compile_commands.json`)
  - `src/build/cmake_presets.rs` (CMakePresets.json/CMakeUserPresets.json parser: configure/build/test/workflow presets, `cacheVariables` scalar/`{type,value}` normalization, `inherits` recorded-not-expanded, `CMakePresets.json`-then-`CMakeUserPresets.json` discovery)
  - `src/build/maven.rs` (pom.xml-subset parser via a minimal XML DOM over `quick-xml`: project coordinates with `${...}` interpolation and `<parent>` fallback, `<modules>` resolution, dependencies across all four sections with scope/optional/type/classifier/exclusions, properties, profiles, build plugins, repositories)
  - `src/build/gradle.rs` (build.gradle/build.gradle.kts-subset parser: tolerant Groovy/Kotlin DSL scanner — `plugins {}`/`apply plugin:`/`alias()`, group/version/archivesBaseName, `dependencies {}` string/map/opaque notations with kind classification, repositories, `java {}` toolchain, `sourceSets` srcDirs, task names)
  - `src/cfgexpr.rs` (Rust/Cargo `cfg(...)` predicate parser)
  - `src/versions.rs` (declared language/toolchain version detection)
  - `src/deps.rs` (lockfile/requirements dependency-version detection: `Cargo.lock`/`poetry.lock`/`uv.lock` `[[package]]` tables, `package-lock.json`, `yarn.lock` classic headers, `Pipfile.lock`, `requirements*.txt` specs, `go.sum`; versions + provenance only, no graph resolution)
  - `src/fact_store.rs` (SQLite fact store with provenance + evidence-envelope fields (certainty/revision/source_kind/producer_version/derived_from), `FACT_SCHEMA_VERSION` on exports, variant tags, call-edge endpoint columns/indexes, a `function` column + index on analysis facts backing `facts_for_function`, `name`/`concept`/`module`/`ecosystem`/`diag_kind` columns + indexes on named-entity, concept, import, dependency-version, and diagnostic facts backing `FactQuery::name`/`::concept`/`::module`/`::ecosystem`/`::diag_kind`, producer/configuration/created_at indexes, `callers_of`/`callees_of` queries, a `(producer, source)` composite index backing invalidation, `delete_for_source`/`delete_for_source_and_variant` scoped invalidation, and a `PRAGMA user_version`-tracked `MIGRATIONS` registry replacing ad-hoc `ALTER TABLE` steps)
  - `src/entity.rs` (canonical snapshot-local entity identity: `EntityKey`/`EntityKind` serializing to `file:`/`module:`/`function:`/`class:` ids with `#disambiguator`, used by call edges, concept classifications, and semantic diff)
  - `src/graph.rs` (directed graph + traversal)
  - `src/cache.rs` (content-addressed on-disk cache: FNV-1a keys over language tag + file name + source bytes or `tree_key` project-tree fingerprints, atomic JSON writes, `get_graphs`/`put_graphs` for lowered CFGs plus generic `get_entry`/`put_entry`)
  - `src/dataflow.rs` (per-function CFG IR + reaching-definitions, liveness, dead-store, use-def-chain, available-variables, available-definitions, available-expressions, constant-propagation, unused-variable, unreachable-block, branch-pruning, interval-analysis, and taint-analysis engines; `Definition.value`/`DefValue`/`ConstValue`/`Expr` carry frontend-summarized RHS constants/expressions, and `FunctionGraph.branches`/`BranchGuard` carry conditional-edge guard expressions for the last)
  - `src/concepts.rs` (executable concept definitions, predicates, explainable classification, concept-to-code query)
  - `src/concept_file.rs` (versioned TOML concept definition files: `op`-tagged predicate tables, `parse_text`/`parse_definition`/`load_paths`)
  - `src/concept_suite.rs` (per-concept TOML test suites: `[[cases]]` EntityProfile fixtures with expected verdicts, `load_suite`/`load_suites`/`run_suite`/`run_builtin_suites` (serde-serializable reports for `strata concepts suites`); roadmap 2F/F3)
  - `src/semantic_model.rs` (canonical cross-language semantic model; `SEMANTIC_SCHEMA_VERSION` versioned serialization; `Symbol.container`/`qualified_name()` carry syntactic scope qualifiers for canonical entity ids)
  - `src/variant.rs` (canonical configuration-variant type)
  - `src/config.rs` (per-project `strata.toml` discovery/parsing, `[analysis] enabled` engine gating via `engine_enabled`)
  - `src/corpus.rs` (corpus manifest format: `CorpusManifest`/`CorpusEntry`/`CorpusBaseline` TOML parsing, `MANIFEST_VERSION`, structural `validate`, `enabled` filtering, `excludes_matcher`/`slug` helpers; roadmap 2H/H1)
  - `src/diff.rs` (semantic snapshots and entity-level diff)
  - `src/passes.rs` (analysis-pass metadata contract + in-process registry: `AnalysisPass` name/version/inputs/outputs/scope/precision/assumptions/resource-budget/cache-key/invalidation/determinism/limitations; `PASSES` registers all `dataflow.*`, `callgraph.*`, `entities`, `concepts`, `diff`, `versions`, `deps` passes; roadmap 2D/D1)
  - `src/plugin.rs` (plugin runtime: `plugin.toml` manifests with per-command `[commands.<name>]` specs (`CommandSpec`/`JsonSchema` — `type`/`required`/`properties`/`items`/`enum` subset validated host-side on request input and response output), protocol-v1 JSON stdio request/response, `run_plugin` child-process host with timeout/capability enforcement/bounded stderr/schema checks, `discover_plugins`)
  - `src/result.rs` (`strata-result/1` structured result envelope: `ResultEnvelope`/`SnapshotInfo`/`ResultStatus`/`PageInfo`/`RESULT_SCHEMA` wrapping every CLI `--json` payload with schema name, normalized request, snapshot identity, status, limitations, coverage, and pagination metadata; decision `docs/decisions/structured-query-results.md`)
  - `src/error.rs` (`strata-error/1` structured error envelope: `ErrorEnvelope`/`ErrorClass`/`ERROR_SCHEMA` emitted on stderr for `--json` command failures via `cli_error` in `cli/src/lib.rs`; kebab-case classes usage/not-found/analysis-failed/internal, stable snake-case codes per failure site)
  - `src/vcs.rs` (`head_revision`: best-effort short HEAD hash from `.git` metadata — loose refs, `packed-refs`, `commondir` worktrees, detached HEAD — no subprocess; feeds `SnapshotInfo.revision`)
- **Key symbols:** `scan::{scan_repository, scan_repository_filtered, Repository, FileEntry, Language, detect_language}`
  - `config::{ProjectConfig, ConfigError, CONFIG_FILE_NAME}` (`[concepts] paths` project-local concept definition dirs via `concept_definition_paths`)
  - `build::parse_makefile`, `build::BuildModel`, `build::BuildTarget`, `build::Variable`
  - `build::cargo::{parse_cargo_toml, CargoModel, CargoTarget, TargetKind, Dependency, DepKind, DepSource}`
  - `build::cmake::{parse_cmake, CMakeModel}`
  - `build::meson::{parse_meson, MesonModel, MesonTarget, MesonTargetKind, MesonOption}`
  - `build::package_json::{parse_package_json, PackageModel, PackageDependency, DepKind, ExportMap, ExportTarget}`
  - `build::compile_commands::{parse_compile_commands, parse_compile_commands_str, find_compile_commands, find_for_file, CompileCommandResolver, CompileDatabase, CompileEntry, split_command}` (`CompileEntry::{defines, undefines, defined_macros, include_directories}`)
  - `build::cmake_presets::{parse_cmake_presets, find_cmake_presets, CMakePresets, ConfigurePreset, BuildPreset, TestPreset, WorkflowPreset}`
  - `fact_store::{FactStore, Fact, Provenance, DefSite, ExportedFact}`
  - `fact_store::FactStore::delete_for_source`
  - `cfgexpr::{CfgPredicate, parse_cfg_expr, variant_from_expr}`
  - `variant::Variant`
  - `graph::Graph`
  - `dataflow::{FunctionGraph, BasicBlock, Statement, Definition, VariableUse, SourcePos, DefId, ReachingDefinition, BlockLiveness, BlockAvailable, BlockAvailableDefs, BlockAvailableExprs, ExprRecompute, DeadStore, UnusedVariable, UnreachableBlock, DeadBranch, BranchGuard, IntervalFact, TaintedUse, TaintSource, UseDefChain, reaching_definitions, liveness, dead_stores, unused_variables, unreachable_blocks, branch_pruning, interval_analysis, taint_analysis, use_def_chains, available_variables, available_definitions, available_expressions}`
  - `concepts::{ConceptDefinition, EntityProfile, EntityLocation, SourceRange, Predicate, Classification, Verdict, QueryFilter, QueryHit, PRODUCER, evaluate, classify, query, builtin_definitions}`
  - `semantic_model::SemanticFile`
  - `diff::{SemanticSnapshot, SemanticDiff, SymbolRecord, TargetRecord, ArtifactRecord, ClassificationRecord, Change, ChangeKind, DiffSummary, diff_snapshots}`
  - `plugin::{PluginManifest, PluginEntry, PluginRequest, PluginResponse, PluginError, CommandSpec, JsonSchema, JsonType, PROTOCOL_VERSION, MANIFEST_FILE, DEFAULT_TIMEOUT, parse_manifest, discover_plugins, request, run_plugin}`
  - `result::{ResultEnvelope, SnapshotInfo, ResultStatus, PageInfo, RESULT_SCHEMA}`
- **Tests:** unit tests in each module (including tests against the fixture Makefile)
- **Maturity:** Partial — file inventory, Makefile/Cargo/CMake/Meson/package.json build models, fact store, graph library, eight data-flow analyses, concepts/query, semantic diff, versions, variants, project config, and the protocol-v1 plugin runtime; other build systems, graph indexes, and richer analyses not started
- **Related docs:** [`architecture/overview.md`](architecture/overview.md), [`architecture/analysis-engines.md`](architecture/analysis-engines.md), [`decisions/sample-project.md`](decisions/sample-project.md)

### `frontends/` — strata-frontends (library)

- **Purpose:** Language frontends implementing the tiered model in [`architecture/frontend-model.md`](architecture/frontend-model.md)
- **Current contents:**
  - `src/lib.rs`
  - `src/model.rs` (shared tier/range/symbol/call-site types)
  - `src/c.rs` (C per-file parse + symbols + imports + call-site extraction)
  - `src/cpp.rs` (C++ per-file parse + symbols + imports + call-site extraction; qualified/destructor/operator declarator names, namespace/type `Symbol::container` scopes, member declarations, shared `c::preproc` variant tagging)
  - `src/cpp/cfg.rs` (C++ function-body → CFG lowering via the shared `c::cfg::build_function_inner` — `for_range_loop`, try/catch/throw, `co_return`, `condition_clause` conditions, mem-initializer lists, structured bindings; `CPP_CFG_ASSUMPTIONS`)
  - `src/cpp_project.rs` (C++ link-cluster + quoted-include closure discovery, call-graph extraction with `::`-qualified-name resolution)
  - `src/c/cfg.rs` (C function-body → CFG lowering for data-flow analyses)
  - `src/rust.rs` (per-file parse + symbols + call-site extraction)
  - `src/rust/cfg.rs` (Rust function-body → CFG lowering for data-flow analyses)
  - `src/project.rs` (crate module tree + `use` resolution)
  - `src/callgraph.rs` (crate-level call-graph extraction and resolution)
  - `src/python.rs` (Python per-file parse + symbols + imports + call-site extraction)
  - `src/python/cfg.rs` (Python function-body → CFG lowering for data-flow analyses)
  - `src/python_project.rs` (Python module discovery, import bindings, call-graph extraction)
  - `src/go.rs` (Go per-file parse + symbols + imports + call-site extraction + build-constraint extraction)
  - `src/go/build.rs` (`//go:build`/`// +build` parsing and `Variant` lowering)
  - `src/go/cfg.rs` (Go function-body → CFG lowering for data-flow analyses, with file-level build-constraint variant tagging)
  - `src/go_project.rs` (Go module/package discovery via `go.mod`, import bindings, call-graph extraction with per-edge build-constraint variants)
  - `src/c_project.rs` (C link-cluster + quoted-include closure discovery, call-graph extraction)
  - `src/c/preproc.rs` (preprocessor-conditional → `Variant` derivation, incl. defines-aware evaluation against compile-command `-D`/`-U` sets)
  - `src/js.rs` (JavaScript per-file parse + symbols + imports/exports + call-site extraction + `semantic_model` + `local_imports`/`requires` bindings; `module.exports`/`exports.x` unmodeled; `pub(crate)` traversal/callee helpers shared with `ts.rs`)
  - `src/js/cfg.rs` (JavaScript function-body → CFG lowering for data-flow analyses; the `CfgBuilder` also understands TypeScript-only node kinds and is shared with `ts::cfg` via `graphs_for`)
  - `src/ts.rs` (TypeScript/TSX per-file parse + symbols + imports/exports + call-site extraction + `semantic_model`, reusing the `js` traversals with TS node kinds and expression-wrapper unwrapping; `import type`/`export type` produce no bindings)
  - `src/ts/cfg.rs` (TypeScript function-body → CFG lowering via the shared `js::cfg::graphs_for`, plus TS parameter wrappers and expression unwrapping; `TS_CFG_ASSUMPTIONS`)
  - `src/js_project.rs` (`ModuleProject<F: ModuleFile>` — generic entry-directory module discovery, ESM/`require` import bindings, and call-graph extraction shared by `JsProject` (`.js`/`.jsx`/`.mjs`/`.cjs`) and `TsProject` (`.ts`/`.tsx`/`.mts`/`.cts`, incl. `.js`-specifier → `.ts` resolution))
- **Key symbols:** `model::{Tier, TextRange, Symbol, SymbolKind, Comment, Callee, CallSite, FunctionCalls}`
  - `rust::RustFile` (`parse`, `symbols`, `comments`, `module_decls`, `cfg_predicates_for`, `call_sites`, `function_node`, `node_for_range`, `has_error`, `to_sexp`)
  - `rust::cfg::{function_graphs, function_graphs_with_variants, file_variant, function_variant, CFG_ASSUMPTIONS}`
  - `project::RustProject` (`load`, `resolve_use`, `module_of`, `call_graph`), `project::Resolution`
  - `callgraph::{CallGraph, CallEdge}` (`CallEdge::variant` — merged endpoint `#[cfg]` variants for Rust, `//go:build`/filename file variants for Go, `c::preproc` variants for C; agnostic for Python)
  - `python::PythonFile` (`parse`, `symbols`, `comments`, `imports`, `call_sites`, `semantic_model`, `has_error`)
  - `python::cfg::{function_graphs, PYTHON_CFG_ASSUMPTIONS}`
  - `python_project::PythonProject` (`load`, `module_of`, `bindings`, `call_graph`), `python_project::Binding`
  - `go::GoFile` (`parse`, `symbols`, `comments`, `imports`, `call_sites`, `package_name`, `build_constraints`, `build_variant`, `semantic_model`, `has_error`)
  - `go::build::{constraints, variant, filename_variant, variant_from_go_build, variant_from_plus_build}`
  - `c::CFile` (`parse`, `symbols`, `comments`, `imports`, `include_directives`, `call_sites`, `function_node`, `node_for_range`, `variant_for`, `variant_for_with_defines`, `semantic_model`, `has_error`)
  - `c::cfg::{function_graphs, function_graphs_with_variants, function_graphs_with_defines, C_CFG_ASSUMPTIONS}`
  - `c::preproc::{variant_for, variant_for_source_with_defines}`
  - `cpp::CppFile` (`parse`, `symbols`, `comments`, `imports`, `call_sites`, `function_node`, `node_for_range`, `variant_for`, `variant_for_with_defines`, `semantic_model`, `has_error`)
  - `cpp::cfg::{function_graphs, function_graphs_with_variants, function_graphs_with_defines, CPP_CFG_ASSUMPTIONS}`
  - `go::cfg::{function_graphs, function_graphs_with_variants, GO_CFG_ASSUMPTIONS}`
  - `go_project::GoProject` (`load`, `call_graph`), `c_project::CProject` (`load`, `call_graph`, `call_graph_with_defines`; quoted includes also search per-file compile-command `include_directories`), `cpp_project::CppProject` (`load`, `call_graph`, `call_graph_with_defines`; same include-dir resolution), `c::IncludeDirective`
  - `js::JsFile` (`parse`, `parse_str`, `symbols`, `comments`, `imports`, `exports`, `local_imports`, `requires`, `call_sites`, `semantic_model`, `has_error`), `JsExport {exported, local, source}`
  - `js::cfg::{function_graphs, JS_CFG_ASSUMPTIONS}`
  - `ts::TsFile` (`parse`, `parse_str`, `symbols`, `comments`, `imports`, `exports`, `local_imports`, `requires`, `call_sites`, `semantic_model`, `has_error`)
  - `ts::cfg::{function_graphs, function_graphs_with_variants, TS_CFG_ASSUMPTIONS}`
  - `js_project::{JsProject, TsProject}` (`load`, `bindings`, `call_graph`), `js_project::{ModuleProject, ModuleFile, Binding}`
  - `java::JavaFile` (`parse`, `parse_str`, `symbols`, `comments`, `imports`, `detailed_imports`, `call_sites`, `package_name`, `semantic_model`, `diagnostics`, `has_error`), `java::cfg::{function_graphs, function_graphs_with_variants, JAVA_CFG_ASSUMPTIONS}`
  - `java_project::JavaProject` (`load`, `source_root`, `call_graph`); `calls::JAVA_CALL_GRAPH_ASSUMPTIONS`
- **Tier coverage:**
  - Rust — Tier 1 (tree-sitter syntax, error recovery, comments), Tier 2 (symbol declarations, imports), Tier 3-lite (crate module tree, `use`-path resolution; no type info or build variants)
  - Python — Tier 1 (tree-sitter syntax, error recovery, comments), Tier 2 (symbol declarations, imports), Tier 3-lite (`PythonProject` module map + import/relative-import resolution + call graph; no type info)
  - Go — Tier 1 (tree-sitter syntax, error recovery, comments), Tier 2 (symbol declarations, imports), Tier 3-lite (`GoProject` go.mod module mapping + import bindings + call graph; no type info), CFG lowering for data-flow analyses (`go::cfg`)
  - C — Tier 1 (tree-sitter syntax, error recovery, comments), Tier 2 (function/prototype symbols incl. pointer-returning declarators, function-pointer declarators as variables, struct/union/enum tags, typedefs, `#define` macros, enum constants, file-scope variables, `#include` imports, per-function call sites; `#include_next` unmodeled, preprocessor conditionals derive `Variant`s via `c::preproc` but are not evaluated), Tier 3-lite (`CProject` link cluster + quoted-include closure — including per-file compile-command `include_directories` — + call graph; no type info), CFG lowering for data-flow analyses (`c::cfg`)
  - C++ — Tier 1 (tree-sitter-cpp syntax, error recovery, comments), Tier 2 (function/prototype symbols incl. `qualified_identifier`/`destructor_name`/`operator_name` declarators, named `class`/`struct`/`union`/`enum` definitions, typedefs + `alias_declaration`s, namespaces/aliases, `using` declarations, `#define` macros, file/namespace variables, class member declarations with `::`-joined `Symbol::container` scopes, `#include` imports, per-function call sites; `#include_next` unmodeled, templates recorded syntactically only, `new`/`delete` and operator calls unmodeled, trailing cv/ref/noexcept qualifiers unrecorded, preprocessor conditionals derive `Variant`s via shared `c::preproc`), CFG lowering for data-flow analyses (`cpp::cfg` sharing the `c::cfg` builder), Tier 3-lite (`CppProject` link cluster + quoted-include closure — including per-file compile-command `include_directories` — + qualified-name call graph; no type info)
  - JavaScript — Tier 1 (tree-sitter syntax, error recovery, comments), Tier 2 (function/arrow/method symbols, ESM `import`/`export` incl. `export ... from` re-exports and `require()` bindings (`module.exports`/`exports.x` unmodeled), per-function call sites), Tier 3-lite (`JsProject` entry-directory `.js`/`.jsx`/`.mjs`/`.cjs` discovery + import/`require` resolution + call graph; no type info), CFG lowering for data-flow analyses (`js::cfg`; dynamic `import()` unmodeled)
  - TypeScript — Tier 1 (tree-sitter-typescript syntax, error recovery, comments; `.ts`/`.tsx`/`.mts`/`.cts`), Tier 2 (function/method/class/namespace symbols plus interfaces, enums, type aliases, and type parameters; ESM `import`/`export` incl. `import type`/`export type` (no bindings) and `export ... from` re-exports; `require()` bindings; per-function call sites with TS expression wrappers unwrapped), Tier 3-lite (`TsProject` via the shared `ModuleProject` — same resolution subset as `JsProject`; no type info), CFG lowering for data-flow analyses (`ts::cfg` sharing `js::cfg`; type positions erased, decorators and type-aware resolution unmodeled)
  - Java — Tier 1 (tree-sitter-java syntax, error recovery, comments), Tier 2 (class/interface/enum/record/annotation-type symbols with `::`-joined `Symbol::container` scopes, method/constructor signatures, field/enum-constant/annotation-element declarations, `package` + single-type/static/on-demand imports with static-import detail, per-function call sites; generics/lambdas recorded syntactically), Tier 3-lite (`JavaProject` package-declaration source-root discovery + package/type index + syntax-directed call graph; no type info), CFG lowering for data-flow analyses (`java::cfg`; checked exceptions, inner-class `this` capture, and generic type arguments unmodeled)
  - Tier 4+ not implemented
- **Dependencies:** `strata-core` (CFG/data-flow types), `tree-sitter`, `tree-sitter-rust`, `tree-sitter-python`, `tree-sitter-go`, `tree-sitter-c`, `tree-sitter-cpp`, `tree-sitter-javascript`, `tree-sitter-typescript`, `tree-sitter-java`
- **Tests:** unit tests in `frontends/src/rust.rs`, `frontends/src/rust/cfg.rs`, `frontends/src/callgraph.rs`, `frontends/src/python.rs`, `frontends/src/python_project.rs`, `frontends/src/go.rs`, `frontends/src/go/cfg.rs`, `frontends/src/go_project.rs`, `frontends/src/c_project.rs`, `frontends/src/c/cfg.rs`, `frontends/src/c.rs`, `frontends/src/cpp.rs`, `frontends/src/cpp/cfg.rs`, `frontends/src/cpp_project.rs`, `frontends/src/js.rs`, `frontends/src/js/cfg.rs`, `frontends/src/js_project.rs`, `frontends/src/ts.rs`, `frontends/src/ts/cfg.rs`, `frontends/src/java.rs`, `frontends/src/java/cfg.rs`, and `frontends/src/java_project.rs` against the fixture, synthetic sources, and tempdir projects
- **Maturity:** Partial
- **Related docs:** [`architecture/frontend-model.md`](architecture/frontend-model.md), [`architecture/analysis-engines.md`](architecture/analysis-engines.md)

### `cli/` — strata-cli (binary `strata`)

- **Purpose:** Command-line interface for Strata — lib (`strata_cli`, orchestration modules) + thin binary (`strata`)
- **Current contents:**
  - `src/lib.rs` (exposes `calls`, `concepts`, `diff`, `entities`, `facts` modules for integration tests)
  - `src/main.rs` — argument parsing shell
  - `src/calls.rs` — call-graph reporting and `call_edge` fact persistence for `strata calls` (Rust crates, Python projects, Go packages, C link clusters, JavaScript projects, TypeScript projects, C++ link clusters, and Java source-root projects; replace-on-rerun via `FactStore::delete_for_source`)
  - `src/concepts.rs` — entity-profile extraction (scan + frontends + build model + Rust/Python/Go/C/JavaScript/TypeScript/C++/Java call-graph evidence), `export_entities` (`strata-entities/1` JSON for `concepts --export`), per-entity build-variant derivation (`entity_variants`) for fact tagging, `run_suites` (`strata concepts suites`), and classification reporting for `strata concepts`/`strata query`/`strata concepts suites`
  - `src/corpus.rs` — corpus manifest loading/validation plus the `strata corpus run` pilot runner (`load_manifest`, `entry_source`, `run`/`RunOptions`/`EntryRun`/`EntryMetrics`: git checkout at pinned revisions under `--checkout-dir`, scan + semantic metrics, `--with-callgraph` coverage-deduped project-loader seeds, `--with-dataflow` per-analysis fact counts, `--baselines` JSON persistence)
  - `src/diff.rs` — `SemanticSnapshot` builder (incl. per-symbol `body_fingerprint` — comment-masked, whitespace-collapsed FNV-1a over each declaration span) and diff reporting for `strata diff`
  - `src/facts.rs` — JSON export/import of fact stores for `strata export`/`strata import`
  - `src/entities.rs` — canonical semantic-entity extraction for `strata entities` (2E/E2): lowers each parseable file to `SemanticFile` and stores `semantic_entity`/`symbol`/`import` facts with canonical `EntityKey` ids (qualified `Container::name` paths via `Symbol::container`), per-fact variant tagging via `VariantFile` (C/C++ preprocessor variants evaluated against compile-command defines, Go `//go:build`/filename file variants, Rust `#[cfg]`/`#![cfg]` variants), and per-file replace-on-rerun invalidation
  - `tests/integration.rs` — end-to-end pipeline tests
- **Subcommands:**
  - `config <dir>` (show discovered `strata.toml`)
  - `strata scan` honoring `scan.extra_excludes` and `--variant`-less commands defaulting to `analysis.default_variant`
  - `scan <path>`
  - `build <makefile> [--set K=V]`
  - `cargo <manifest.toml>` (Cargo build model)
  - `cmake <CMakeLists.txt>` (CMake build model)
  - `meson <meson.build>` (Meson build model)
  - `package <package.json|dir>` (npm package.json build model)
  - `compile-commands <compile_commands.json|dir>` (compile_commands.json build model; gated on `build-model`)
  - `cmake-presets <CMakePresets.json|dir>` (CMakePresets.json/CMakeUserPresets.json preset model; gated on `build-model`)
  - `generated <makefile>`
  - `symbols <file.rs|file.py|file.go|file.c|file.h|file.js|file.ts>`
  - `dataflow <file.rs|file.py|file.go|file.c|file.h|file.cpp|file.cc|file.cxx|file.hpp|file.hh|file.hxx|file.js|file.ts> [--db <path>] [--analysis reaching-definitions|liveness|dead-stores|use-def-chains|available-variables|available-definitions|available-expressions|constant-propagation|unused-variables|unreachable-blocks|branch-pruning|interval-analysis|taint-analysis] [--cache <dir>]` (data-flow analyses; `--cache` stores lowered CFGs content-addressed so unchanged files skip parse+CFG lowering while analyses rerun fresh; analyses run over Rust, Python, Go, C, C++, JavaScript, or TypeScript CFGs, optionally persisted to a fact store)
  - `calls <crate-root.rs|script.py|file.go|file.c|file.h|file.cpp|file.cc|file.cxx|file.hpp|file.hh|file.hxx|file.js|file.ts> [--db <path>] [--callers-of NAME] [--cache <dir>]` (Rust crate, Python project, Go package, C/C++ link-cluster, JavaScript project, or TypeScript project call graph, optionally persisted and content-cached via `call_graph_cache_key`/`cached_call_graph`; callers-of traversal query)
  - `facts <facts.db> [--type T] [--producer P] [--function F] [--name N] [--concept C] [--module M] [--ecosystem E] [--diag-kind K] [--source PREFIX] [--variant JSON] [--limit N] [--json]` (structured fact query over stored rows via `FactStore::query_exported`; verbatim payloads)
  - `callers <facts.db> <entity>`/`callees <facts.db> <entity>` (stored `call_edge` fact queries via indexed endpoint columns)
  - `entities <dir> [--db <path>] [--variant JSON]` (semantic entity extraction: `semantic_entity`/`symbol`/`import` facts per parsed file, canonical entity ids, replace-on-rerun)
  - `concepts <dir> [--db <path>] [--definitions <path>]... [--export <file.json>]` (concept classification over builtins plus TOML definition files/dirs via `load_definitions`; `--export` writes the `strata-entities/1` profiles+classifications payload; optionally persisted with replace-on-rerun invalidation: `store_classifications` stamps facts with the repo root as provenance `source` and deletes prior `concept-engine` facts for the scope)
  - `query <dir> [--concept NAME] [--verdict V] [--kind K] [--show-source] [--definitions <path>]...` (concept-to-code navigation with evidence chain)
  - `versions <dir> [--db <path>]` (declared language/toolchain version detection, optionally persisted as `language_version` facts)
  - `deps <dir> [--db <path>]` (dependency versions in lockfiles/requirements files, optionally persisted as `dependency_version` facts; gated on `versions` engine)
  - `diff <dir-a> <dir-b>` (semantic diff between revisions)
  - `export <facts.db>`/`import <facts.db> <file.json>` (lossless JSON portability for fact stores)
  - `passes [--json]` (registered analysis-pass metadata contract, 2D/D1)
  - `corpus <manifest.toml> [--json] [--strict]` (corpus manifest validation + entry listing, 2H/H1)
  - `corpus run <manifest.toml> [--checkout-dir DIR] [--only NAME]... [--with-callgraph] [--with-dataflow] [--baselines DIR] [--json]` (pilot runs with baseline metrics, 2H/H2–H4)
  - `plugin list <dir>`/`plugin run <dir> <command> [--input file.json] [--timeout secs]` (protocol-v1 plugin runtime: manifest discovery and child-process invocation)
  - `version` subcommand
- **Depends on:** `strata-core`, `strata-frontends`, `rusqlite`, `serde_json`
- **Maturity:** Partial
- **Related docs:** [`architecture/overview.md`](architecture/overview.md) (tool interfaces, proposed)

### `tests/fixtures/vertical-slice/`

- **Purpose:** Synthetic multi-language project for the Phase 1 vertical slice (decision: [`decisions/sample-project.md`](decisions/sample-project.md))
- **Contents:** Rust app (`app/`), Python report script (`scripts/report.py`), Makefile build with codegen step (`codegen/` → `app/src/gen.rs`), sample data (`data/records.csv`)
- **Maturity:** Implemented; `make codegen` verified to produce `app/src/gen.rs`

### `tests/fixtures/cargo-sample/`

- **Purpose:** Small Cargo package exercising `core::build::cargo` parsing — explicit + auto-discovered targets, registry/path/target-specific/optional dependencies, and features
- **Maturity:** Implemented

### `tests/fixtures/package-json-sample/`

- **Purpose:** npm workspace monorepo exercising `core::build::package_json` parsing — root manifest with `workspaces`/`scripts`/`engines`, three member packages covering object-form `bin`, `exports`, string-form `bin`, and `peerDependencies`
- **Maturity:** Implemented

### `tests/fixtures/compile-commands-sample/`

- **Purpose:** CMake-layout `build/compile_commands.json` exercising `core::build::compile_commands` — `command` and `arguments` entry forms, `-D`/`-I`/`-isystem`/`-std` flag extraction, `output` paths, and a skipped malformed entry
- **Maturity:** Implemented

### `tests/fixtures/concept-suites/`

- **Purpose:** Per-concept TOML test suites (2F/F3) — `data-transformer.toml` covers the built-in concept with positive/negative/ambiguous/counterexample/unclassified cases across Rust/Python/Go/file entities; `pipeline-entry.toml` exercises a file-defined concept whose definition lives in the sibling `concepts/` subdir
- **Maturity:** Implemented

### `tests/fixtures/go-sample/`

- **Purpose:** Small Go module exercising the Go frontend and call graph — `go.mod` module mapping, a `main` package calling into `internal/transform` via an import binding, a struct method, and stdlib calls that stay unresolved
- **Maturity:** Implemented

### `tests/fixtures/c-sample/`

- **Purpose:** Small C project exercising the C frontend — `src/main.c` entry point with `#include`s and a static helper, `src/transform.c` with a pointer-returning transform function, `include/transform.h` with include guards, a struct tag, and a prototype
- **Maturity:** Implemented

### `tests/fixtures/java-sample/`

- **Purpose:** Small Java project exercising the Java frontend, project call graph, and CFG lowering — `com.example.app.Main` entry point calling `com.example.util.Formatter`/`Level` across package boundaries, static imports, and an enum
- **Maturity:** Implemented

### `tests/fixtures/maven-sample/`

- **Purpose:** Two-module Maven reactor exercising `core::build::maven` — parent coordinate fallback, `${...}` property interpolation, `<modules>` resolution, test-scope dependency, build plugin, and repository entries
- **Maturity:** Implemented

### `tests/fixtures/gradle-sample/`

- **Purpose:** Single-project Gradle build exercising `core::build::gradle` — `plugins {}` with versions, group/version scalars, `mavenCentral`/`google` repositories, string-notation dependencies across normal/test/build kinds, `java {}` toolchain, `sourceSets`, and `tasks.register`
- **Maturity:** Implemented

### `tests/fixtures/vertical-slice-r2/`

- **Purpose:** Pinned second revision of the vertical-slice fixture for semantic-diff tests (roadmap 1.10)
- **Differences from `vertical-slice/`:** adds `transform_records` (lib.rs) and `summarize` (report.py), adds a `punctuation` parameter to `format_name` and a `verbose` parameter to `main`, renames the transform output to `build/records.jsonl`
- **Maturity:** Implemented

### `.github/workflows/ci.yml`

- **Purpose:** CI — build, test, clippy (`-D warnings`), fmt on PRs and pushes to `main`; ignores docs-only changes; cancels superseded runs
- **Maturity:** Implemented (branch protection rules still need to be set in GitHub repository settings)

## Intended structure

The repository currently contains the following layout; labels indicate implementation status rather than whether the directory is planned.

```
strata/
├── README.md              # Project overview and quick start
├── AGENTS.md              # Instructions for AI agents
├── .devin/skills/         # Agent skills (SKILL.md workflows, proposed)
├── docs/                  # Documentation (this directory)
│   ├── project-status.md  # Current state and maturity
│   ├── repository-map.md  # This file
│   ├── architecture/      # Architecture documentation
│   ├── development/       # Development process and guidance
│   ├── decisions/         # Architectural decision records
│   ├── audits/            # Audit program and findings
│   ├── research/          # Research notes
│   ├── planning/          # Forward-looking planning documents
│   ├── reports/           # Mission and handoff reports
│   ├── glossary.md        # Terminology
│   └── risks-and-unknowns.md  # Risks and open questions
├── core/                  # Rust core platform (partial)
├── frontends/             # Language frontends (Rust/Python/Go/C/JavaScript partial)
├── analysis/              # Analysis engines (proposed)
├── storage/               # Storage clients and adapters (proposed)
├── concepts/              # Concept definitions (proposed; builtins live in core::concepts)
├── cli/                   # Command-line interface (partial)
├── language-server/       # LSP implementation (proposed)
├── plugins/               # Plugin system and plugins (runtime in core::plugin; examples at plugins/echo/ and plugins/classify-report/)
├── tests/                 # Test suites and fixtures (partial)
├── corpus/                # Real-project evaluation corpus (manifest.toml pilot entries + baselines/ run metrics; format in core::corpus, runner in cli::corpus, 2H)
└── tools/                 # Utility tools and scripts (proposed)
```

## How to use this document

When this repository has code, this document should be updated to include:

### For each significant subsystem

- **Purpose and scope:** What this subsystem does and doesn't do
- **Important paths:** Key directories and entry points
- **Important symbols:** Main types, functions, or modules
- **Inputs and outputs:** What data flows in and out
- **Dependencies:** What this subsystem depends on
- **Dependents:** What depends on this subsystem
- **Configuration:** Relevant configuration files or options
- **Tests:** Where tests for this subsystem live
- **Current maturity:** Implemented, partial, experimental, proposed, or unknown
- **Known limitations:** Gaps or constraints
- **Related documentation:** Links to architecture docs, decision records, etc.
- **Owner (if verified):** Only if ownership is explicitly documented

### Guidelines

- Keep this an efficient index. Do not attempt to explain every function.
- Include enough file- and symbol-level pointers that an agent can find relevant implementation without searching blindly.
- Update this document when a subsystem is added, removed, or materially changed.
- Use links to architecture docs and decision records rather than duplicating information.

## Update trigger

Update this document when:
- A new major subsystem is added
- An existing subsystem is restructured or moved
- A subsystem's purpose or scope changes materially
- Important entry points or interfaces change

## Last updated

2026-12-10 (JS/TS ternary bindings: `x = c ? a : b` assignments and `let`/`const`/`var`/`using` declarators with identifier targets lower to real branches via `gen_ternary_bind` — condition reads once up front with a `BranchGuard`, each arm binds the target with its own `DefValue` (`let x = c ? 1 : 2` gives `x ∈ [1,2]` under interval analysis; `unwrap_value` strips parentheses/TS `as`/`satisfies`/`non_null` wrappers; `&&`/`||`/`??` and other ternary positions stay straight-line)
2026-12-10 (Python conditional expressions: `x = a if c else b` in simple assignment RHS lowers to real branches — `gen_conditional_assign` evaluates the condition once up front (recording a `BranchGuard` via `cond_edges`), then each arm binds the target with that arm's `DefValue`, so `x = 1 if c else 2` gives `x ∈ [1,2]` under interval analysis; annotated targets (`x: T = ...`) work, while nested conditionals in arms, other value positions, and non-identifier/augmented targets stay flat)
2026-12-10 (C/C++ value-position bindings: single identifier targets of structured value expressions distribute to each value leaf — `x = c ? 1 : 2`/`int x = c ? 1 : 2` define `x` per ternary arm with per-arm `DefValue`s via a pending-result counter + `gen_value_result` fallback; comma right operands and nested ternaries recurse, `&&`/`||`/`!` operands/GNU statement expressions/non-identifier targets keep `Top` fallbacks)
2026-12-10 (Rust value-position bindings + interval fixpoint fix: single simple `let`/assignment targets of control-flow values distribute to each value-producing leaf with per-arm `DefValue` summaries (`loop`/`while`/`for` values stay `Top` at the join), so `let x = if c { 0 } else { 10 }` gives `x ∈ [0,10]`; `interval_envs` now widens only at cycle blocks — acyclic joins take the exact fixpoint, fixing late-numbered predecessors widening bounds to infinity)
2026-12-10 (guard strengthening: `interval_envs` refines the interval environment along each `BranchGuard` edge before joining — `var <cmp> const`/`&&`/`!` constraints tighten bounds, infeasible edges contribute bottom — so `interval_analysis` reports per-branch ranges and `branch_pruning` prunes guards inside refined regions)
2026-12-10 (interval analysis: `core::dataflow::interval_analysis` — widened {integer interval, top} may-analysis over `Definition.value`/`Expr` summaries via `Expr::eval_interval`, `interval_bound` facts, `dataflow.interval-analysis` pass, `strata dataflow --analysis interval-analysis`; `branch_pruning` gains an interval fallback for guards constant propagation cannot decide; C/C++ `gen_cond` leaf edges now carry per-operand `BranchGuard`s covering `&&`/`||`/`!`/`?:`)
2026-12-10 (branch guards: `FunctionGraph.branches`/`BranchGuard` conditional-edge guard `Expr`s annotated by all seven CFG lowerings (Rust `if`/`while`; JS/TS `if`/`while`/`for(;;)`/`do-while`; Go `if`/`for`; Python `if`/`elif`/`while`; C/C++ conditionals); `branch_pruning` analysis + `dead_branch` facts + `strata dataflow --analysis branch-pruning`; `Expr::eval` extended to integer truthiness for `UnOp::Not`)
2026-12-10 (build-model remainder: Cargo `Dependency::registry` records `registry = "..."` dep keys (workspace-inherited too) and `[patch.<registry>]` matching compares normalized registry keys; Meson `record_nested_calls` records `run_command()`/`generator()` calls nested in method receivers/args/collections/`if`/`foreach` expressions)
2026-12-10 (corpus manifest slice: `core::corpus` — versioned TOML `CorpusManifest`/`CorpusEntry`/`CorpusBaseline` parsing + structural validation; `cli::corpus` + `strata corpus <manifest> [--json] [--strict]`; `corpus/manifest.toml` pilot entries (ripgrep/redis/caddy/pytest/vscode/postgres) plus disabled candidates; `PASSES` gained `callgraph.cpp`/`callgraph.ts`; roadmap 2H/H1)
2026-12-09 (Meson result objects: `MValue::RunCommand`/`MValue::Generator` bind `run_command()`/`generator()` assignment results — `.returncode()` is `0` under `check: true` (deciding `if` arms), `.process()` yields declared `output:` names into `sources:`/`custom_target()` `input:`/`command:` (`MesonTarget` gains `inputs`/`command`); `==`/`!=` against `MValue::Unknown` now stays unknown instead of folding false; captured output text remains unknown)
2026-12-09 (compile-command variants extended: `strata entities` tags C/C++ `symbol`/`import` facts with per-declaration preprocessor variants evaluated against `compile_commands.json` `-D`/`-U` defines via `CFile`/`CppFile::node_for_range`; `CProject`/`CppProject` quoted-`#include` resolution searches each including file's `CompileEntry::include_directories()` (`-I`/`-isystem`/`-iquote`) before ancestor/`include` heuristics; `compile_commands` gains `CompileCommandResolver` + `CompileEntry::include_directories`)
2026-12-09 (C++ call graph: `frontends::cpp_project` — `CppProject` link cluster (`.cpp`/`.cc`/`.cxx` siblings) + quoted-include closure via shared `c_project::resolve_include`; qualified callees resolve by exact `::`-joined `container::name`, bare callees by leaf name within visible scopes (global or caller-container prefixes); `strata calls` accepts `.cpp`/`.cc`/`.cxx`/`.hpp`/`.hh`/`.hxx` under the `cpp-call-graph` producer with C++ call evidence in concept classification)
2026-12-09 (C++ CFG lowering: `frontends::cpp::cfg` — `cpp::cfg::{function_graphs,function_graphs_with_variants,CPP_CFG_ASSUMPTIONS}` over the shared `c::cfg::build_function_inner` builder, which gained the C++-only node kinds (`for_range_loop`, `try_statement`/`catch_clause`, `throw_statement`, `co_return_statement`, `condition_clause` conditions, `field_initializer_list` mem-initializers, `structured_binding_declarator` bindings — all inert for C inputs); C++ name resolution via `qualified_identifier`/`operator_name`/`destructor_name` declarators; `strata dataflow` accepts `.cpp`/`.cc`/`.cxx`/`.hpp`/`.hh`/`.hxx`)
2026-12-09 (CMake platform presets: `CMakeModel::platform_vars` + `set_platform`/`parse_cmake_with_platform` populate platform-identity built-ins (`WIN32`/`UNIX`/`APPLE`/`LINUX`/`CMAKE_SYSTEM_NAME`/`CMAKE_HOST_*`) for `windows`/`linux`/`macos`/`unix`; `var_value` falls back to the map so `if(WIN32)`-style conditions and `${VAR}` refs resolve, unset identity vars read false while toolchain/generator vars stay unknown, and `strata cmake --platform <name>` applies the preset before processing)
2026-12-09 (Makefile target-specific variables: a rule whose prerequisite side is entirely a variable assignment (`target: VAR = value`, `:=`/`+=`/`?=`) now records on `BuildTarget::variables` via `apply_target_variable` instead of becoming bogus prerequisites; `expand_for_target`/`effective_value_for` give target vars precedence over globals (command-line overrides still win) when expanding that target's prerequisites, with `+=` appending to the effective global value when no earlier target assignment exists; pattern-rule targets drop the assignment; `strata build` prints target vars under each target)
2026-12-09 (Makefile `$(wildcard ...)`: `expand_inner` gains a filesystem resolver — `wildcard` function refs expand via `wildcard_expand`, which walks the tree under the Makefile's directory (rooted at each pattern's literal prefix, reusing `cargo::glob_path_match` for `*`/`?`/`[...]`/`**`) and returns sorted deduplicated `/`-separated relative paths; literal names yield themselves when they exist, `..`/absolute patterns are skipped, and `$(shell ...)`/other functions still expand to empty)
2026-12-09 (Makefile pattern rules: single-`%` rules like `%.o: %.c` are recorded on `BuildModel::pattern_rules` (`BuildPatternRule` — target pattern, prereq/order-only patterns, recipe) instead of being rejected; `BuildModel::pattern_match` finds the stem for a target name and `expanded_prerequisites` falls back to the first matching pattern rule (file order) when no explicit target exists, substituting the stem into prereq patterns; multi-`%` patterns remain rejected; `strata build` prints a pattern-rules section)
2026-12-09 (Makefile order-only prerequisites: `parse_rule` now splits prerequisites at `|` into `prerequisites` plus `order_only_prerequisites` on `BuildTarget` — raw strings expanded via `BuildModel::expand` like normal prereqs; order-only entries record build-order deps without rebuild-trigger semantics)
2026-12-09 (Makefile conditionals: `ifeq`/`ifneq` (parenthesized or comma-separated, `$(VAR)`-expanded before comparison) and `ifdef`/`ifndef` directives now select the taken `else`/`endif` arm at parse time via `MakefileParser::select_if_arm` — nested conditionals, recipes skipped in arm scanning, unclosed `if` runs to EOF; stray `else`/`endif` are malformed)
2026-12-09 (Makefile `include` support: `core::build` parser refactored into `MakefileParser` so `include`/`-include`/`sinclude` directives process included files as textual insertion at the include point — file lists expand with variables defined so far, paths resolve relative to the including file's directory, missing files error for `include` and are skipped for `-include`/`sinclude`, and an in-progress canonical-path stack guards recursive includes while diamond includes re-process per GNU Make semantics)
2026-12-09 (npm dependency spec classification: `DepSpecKind` + `PackageDependency::spec_kind` classify each dependency spec — semver range (via `semver_range_parses`, hyphen ranges count as semver syntax) vs `workspace:`/`file:`/`link:`/`git:`/`npm:`/`http(s):` protocol specifiers vs dist-tag; `strata package` appends `[kind]` to non-semver deps; specs stay verbatim, no range resolution)
2026-12-09 (npm lifecycle-script ordering: `PackageModel::script_sequence(name)` returns the ordered `pre<name>`/`<name>`/`post<name>` scripts npm would run, filtered to defined entries; `strata package --run <name>` prints the sequence)
2026-12-09 (Meson `run_command()`/`generator()` recording: `MesonModel` gains `run_commands` (`MesonRunCommand` — program, flattened string args, `check`/`capture` flags) and `generators` (`MesonGenerator` — script, `arguments:`, `output:`) populated by `exec_call` for statement and assignment positions; result objects still evaluate to `MValue::Unknown` and `generator().process()` output wiring is unmodeled; `strata meson` prints both sections)
2026-12-09 (npm versioned conditions: `ResolutionContext` gains `versions` (runtime name → version string) and `condition_matches` — `"base@range"` conditions match when the base is active and the recorded version satisfies a minimal semver range (`version_satisfies`: `||` alternatives, comparator sets `>=`/`<=`/`>`/`<`/`=`/`^`/`~`, partial versions, `x`/`*` wildcards; prerelease tags ignored, hyphen ranges unmodeled); `with_version` builder, `strata package --node <version>` supplies the Node runtime version for import/require resolution output)
2026-12-09 (CMake generator expressions: `CMakeModel::expand` now evaluates the statically-decidable `$<...>` subset after `${VAR}` expansion — `BOOL`, `IF`, `AND`/`OR`/`NOT`, `STREQUAL`/`STRLESS`/`STRGREATER`/`EQUAL`/`LESS`/`LESS_EQUAL`/`GREATER`/`GREATER_EQUAL`, `JOIN`, `LOWER_CASE`/`UPPER_CASE`, `REMOVE_DUPLICATES` (nested `$<...>` args supported via depth-aware scanning); config/target/platform-dependent expressions (`$<CONFIG>`, `$<TARGET_FILE:t>`, `$<PLATFORM_ID>`, ...) remain verbatim; applies everywhere `expand` is used — `set` values, `add_custom_command` sections, `include`/`add_subdirectory`/`list(APPEND)` args)
2026-12-09 (npm wildcard subpath patterns: `ExportMap::resolve` now matches `*` pattern keys when no literal key hits — longest literal prefix before `*` wins (Node specificity rule), the captured substring substitutes for every `*` in the target path via `ExportTarget::resolve_subst` (conditions/fallbacks propagate the capture); `strata package` prints import/require resolutions for pattern keys probed with a `*`→`x` sample request; single-`*` keys only, versioned conditions/semver specs/fallback existence checks still unmodeled)
2026-12-09 (Meson `meson.options`: `core::build::meson` now reads the Meson >= 1.1 options filename — `meson.options` preferred over `meson_options.txt` when both exist (real Meson rejects the pair; approximated as new-name-wins) — and `MesonModel::options_file` records which file supplied the options; `strata meson` prints the source filename)
2026-12-09 (statement-granularity liveness: `BlockLiveness` gains `stmts: Vec<StmtLiveness>` — per-statement live-in/live-out sets computed by a backward defs-kill/uses-gen walk from each block's `live_out` after the existing fixpoint; `liveness` facts carry an optional `stmts` payload key (pre-existing rows still parse), `strata dataflow --analysis liveness` prints per-statement sets, JSON output includes them)
2026-12-09 (npm `exports`/`imports` condition evaluation: `core::build::package_json` preserves condition-object declaration order by re-parsing `exports`/`imports` through streaming `Deserialize` visitors (`ExportTarget::Conditions` holds an ordered `ConditionList` serialized as a map; `serde_json` `preserve_order` deliberately stays off — it would change `Variant`'s persisted canonical-string key) and resolves targets via `ExportTarget::resolve`/`ExportMap::resolve` against a `ResolutionContext` — first-declared-condition-wins with `"default"` always matching, fallback arrays try entries in order, `Blocked`/`Unresolved` outcomes modeled; `ResolutionContext::{node_import,node_require,browser_import}` presets; `strata package` prints import/require resolutions for conditional targets; versioned conditions, wildcard subpaths, semver specs, and fallback file-existence checks unmodeled)
2026-12-09 (expression-use recording, all frontends: `expr_uses` (`ExprUse`) now populated by the Rust, Python, Go, and C CFG lowerings in addition to the shared `js::cfg` builder — Rust bindings/assignments/compound targets, loop/`if`/`match` conditions and scrutinees, `return`/jumps; Python assignments/decorators, `if`/`for`/`with`/`except`/`match` subjects, expression statements, `return`/`yield`/`raise`; Go assignments, `if`/`for`/`switch`/`select` conditions and cases, send/receive/inc-dec; C declarators/array bounds, assignments/compound targets, `++`/`--`, `if`/`for`/`while`/`do`/`switch` conditions and case values — so `strata dataflow --analysis available-expressions` reports CSE use-site availability on all six languages)
2026-12-09 (expression-use recording, JS/TS slice: `Statement.expr_uses`/`ExprUse` in `core::dataflow` records compound `Unary`/`Binary` expressions read at non-RHS positions; `available_expressions` emits `ExprUseResult` per-use-site availability on `BlockAvailableExprs`, persisted as optional `expr_uses` on `available_expressions` facts (old rows still parse) and printed by `strata dataflow --analysis available-expressions`; populated by the shared `js::cfg` lowering — declaration initializers, assignment RHS/targets, `++`/`--` args, all loop/`if` conditions and iterables, `switch` discriminant/case values, `with` objects, expression statements, `return`/`throw`, `extends` heritage — covering `.js`/`.jsx`/`.mjs`/`.cjs` and `.ts`/`.tsx`/`.mts`/`.cts`; Rust/Python/Go/C lowerings emit empty `expr_uses`)
2026-12-09 (Meson block evaluation: `core::build::meson` retains `if`/`elif` condition expressions and `foreach` loop variables/iterables — decidable boolean (or `"true"`/`"false"` string) conditions select a single `if` branch (undecidable keeps all-arm over-approximation), and `foreach` iterates evaluable arrays (dicts yield keys, multi-variable loops destructure items, non-iterables get one pass) with save/restore loop-variable binding)
2026-12-09 (CMake cache variables: `core::build::cmake` models a global `cache_variables` map — `set(... CACHE|INTERNAL ...)` with `FORCE`/first-write-wins, `option()` cache entries, `unset()` normal/`CACHE` scopes, `DEFINED`/`DEFINED CACHE{...}` checks, normal-variable shadowing, and cache visibility across `add_subdirectory` scopes; `strata cmake` prints cache entries)
2026-12-09 (TypeScript CFG lowering: `frontends::ts::cfg` — `ts::cfg::{function_graphs,function_graphs_with_variants,TS_CFG_ASSUMPTIONS}` over the shared `js::cfg::graphs_for`/`CfgBuilder`, extended for `required_parameter`/`optional_parameter`, `as`/`satisfies`/`non-null`/`type_assertion`/`instantiation` unwrapping, erased type positions, `abstract class`, and TS type/enum/namespace declarations binding names only; `for`-init declarations now lower via `gen_declaration` (also fixes the JS approximation); `strata dataflow` accepts `.ts`/`.tsx`/`.mts`/`.cts`)
2026-12-09 (TypeScript frontend first slice: `frontends::ts` (`TsFile` parse/symbols/imports/exports/call-sites/`semantic_model` over `.ts`/`.tsx`/`.mts`/`.cts` via tree-sitter-typescript, reusing generalized `js` traversals), `js_project` generalized to `ModuleProject<F: ModuleFile>` shared by `JsProject`/`TsProject`, `strata symbols`/`calls` TypeScript dispatch (`ts-call-graph` producer) and TypeScript call evidence in concept classification; fixture `tests/fixtures/ts-sample/`; TS CFG lowering unmodeled)
2026-12-09 (fact-store name/concept indexes: normalized `name` column (symbol facts) and `concept` column (concept_classification/concept_override facts) with `idx_name`/`idx_concept`, auto-migrated with backfill on open and populated on insert/import; `FactQuery::name`/`FactQuery::concept` filters exposed via `strata facts --name/--concept`, roadmap 2.3)
2026-12-09 (structured fact queries: `FactStore::query_exported` filter API over `ExportedFact` rows (type/producer/function/source/variant/limit) and `strata facts <db>` CLI command, roadmap 2E)
2026-12-08 (concept test suites: `core::concept_suite` — TOML `[[cases]]` EntityProfile fixtures with expected match/candidate/rejected/unclassified verdicts, `load_suite`/`load_suites`/`run_suite`/`run_builtin_suites` (builtins + suite-dir `concepts/` definitions); `tests/fixtures/concept-suites/` covers `data-transformer` and file-defined `pipeline-entry`; roadmap 2F/F3)
2026-12-08 (analysis-pass contract: `core::passes` — `AnalysisPass` metadata (name/version/inputs/outputs/scope/precision/assumptions/resource budget/cache-key inputs/invalidation deps/determinism/limitations) + `PASSES` in-process registry covering all dataflow/callgraph/entities/concepts/diff/versions/deps passes; `strata passes [--json]`; roadmap 2D/D1 first slice)
2026-12-08 (dependency-version detection: `core::deps` — Cargo/poetry/uv `[[package]]` locks, package-lock `packages`+legacy `dependencies`, yarn.lock classic spec headers with indent-stack nesting, Pipfile.lock, requirements*.txt declared specs, go.sum module versions; `Fact::DependencyVersion`/`dependency_version` fact type; `strata deps <dir> [--db]` gated on `versions` engine; roadmap 2B/B3 first slice)
2026-12-08 (CMakePresets build model: `core::build::cmake_presets` — configure/build/test/workflow preset parsing, `cacheVariables` normalization, `inherits` recorded-not-expanded, `CMakePresets.json`/`CMakeUserPresets.json` discovery; `strata cmake-presets <file|dir>` gated on `build-model`; `tests/fixtures/cmake-presets-sample/` fixture; roadmap 2B/B4 first slice)
2026-12-08 (compile_commands.json build model: `core::build::compile_commands` — `arguments`/`command` entry forms, POSIX-ish command splitter, `-D`/`-I`/`-isystem`/`-iquote`/`-std` flag extraction, directory/file/output path resolution, `find_compile_commands` discovery; `strata compile-commands <file|dir>` gated on `build-model`; `tests/fixtures/compile-commands-sample/` fixture; roadmap 2B/B2 first slice)
2026-12-08 (docs index updated for planning/reports directories; earlier readability pass split run-on status/contents lines into per-item bullets)
2026-12-08 (Phase 2A/2E/2F: `core::entity` canonical entity keys, fact-store evidence envelope + `FACT_SCHEMA_VERSION` + `MIGRATIONS` registry, `SemanticFile` schema version, `[concepts] paths` config)
2026-12-08 (Phase 2D/2E: `unused-variables`/`unreachable-blocks` analyses, `strata entities` semantic-entity extraction with `semantic_entity`/`symbol`/`import` facts)
2026-12-08 (build-model parsers grouped under `core::build`: `src/build.rs` → `src/build/mod.rs` keeps the Makefile parser at `core::build::*`; `cargo`/`cmake`/`meson`/`package_json` moved to `core::build::{cargo,cmake,meson,package_json}`; `cli`/`versions` consumers updated)
2026-12-08 (semantic diff body fingerprints: `SymbolRecord::body_fingerprint` detects body-only symbol changes; `cli::diff` computes comment-masked whitespace-collapsed FNV-1a over each symbol's declaration span)
2026-12-08 (package.json build model: `core::package_json` — metadata, entry points, `bin`, `scripts`, four dependency sections, `workspaces` glob resolution, `engines`, `exports` presence flag; `strata package <package.json|dir>` gated on `build-model`; `tests/fixtures/package-json-sample/` workspace fixture)
2026-12-08 (plugin entity payloads: serde derives on `semantic_model`/`concepts`/`scan::Language`/`fact_store::Provenance` types; `cli::concepts::export_entities` + `strata concepts --export` emit the `strata-entities/1` document; `plugins/classify-report` example consumes it via `summarize`/`navigate`)
2026-12-08 (concept definition files: `core::concept_file` — TOML concept definitions with `op`-tagged predicate tables; `--definitions <file-or-dir>` on `strata concepts`/`query`; `Predicate`/`applies_to` payloads now owned `String`s; `cli::concepts::load_definitions` composes builtins + files with duplicate-name rejection; decision `decisions/concept-definition-files.md`)
2026-12-08 (plugin command schemas: `plugin::{CommandSpec, JsonSchema, JsonType}` — `[commands.<name>]` manifest tables with `description`/`input`/`output` schemas in a JSON-Schema subset (`type`/`required`/`properties`/`items`/`enum`), host-validated in `run_plugin` before spawn and on the response; spec names must be ⊆ `capabilities`; `strata plugin list` prints specs; `plugins/echo` declares schemas for `ping`/`echo`)
2026-12-08 (Meson build model: `core::meson` — tokenizer + recursive-descent parser for a documented `meson.build` subset (Python-like syntax, `project()` metadata, build targets incl. the `target = fn(...)` idiom, `custom_target`/`configure_file` outputs, `dependency`/`subdir` refs with parent-scope vars + cycle guard, `meson_options.txt` options via `get_option()`); `strata meson <meson.build>`)
2026-12-08 (plugin runtime slice: `core::plugin` — `plugin.toml` manifests, protocol-v1 JSON-over-stdio request/response, `run_plugin` host with cwd=plugin dir, capability enforcement, timeout kill, bounded stdout/stderr; `strata plugin list`/`run`; example `plugins/echo/` Python plugin; decision `decisions/plugin-runtime.md`)

2026-12-08 (available-expressions analysis: `core::dataflow::{available_expressions, BlockAvailableExprs, ExprRecompute}` — eighth data-flow engine, a forward must-analysis over compound `Expr` trees in `Definition.value` reporting per-block entry/exit sets plus common-subexpression recompute candidates; `Expr`/`UnOp`/`BinOp` gained `Ord`/`Hash` + `Display`; `Fact::AvailableExpressions`/`available_expressions` fact type; `strata dataflow --analysis available-expressions` on all five languages)

2026-12-08 (content-addressed CFG cache: `core::cache::ContentCache` — FNV-1a keys over language tag + file name + source bytes, atomic JSON entries storing `(FunctionGraph, Variant)` pairs plus the file's `has_error` flag; `strata dataflow --cache <dir>` skips parse + CFG lowering on unchanged files while analyses rerun fresh; serde derives added to `core::dataflow` graph types and `core::variant::Variant`)
2026-12-08 (deeper CMake semantics: `core::cmake` evaluates `if`/`elseif`/`else`/`endif` conditions with three-valued logic over a documented subset — unknown conditions keep branch over-approximation — plus `option()`, per-`add_subdirectory` variable scopes with `PARENT_SCOPE` write-back, and `return()`)
2026-12-08 (Cargo patch semantics: `core::cargo` checks `[patch]` version-requirement compatibility and reports unused patches)
2026-12-08 (expression constant propagation: `DefValue::Expr`/`Expr`/`BinOp`/`UnOp` in `core::dataflow`; all five `*/cfg.rs` frontends record arithmetic/logical RHS trees evaluated during `const_transfer`)
2026-12-08 (`strata calls --cache`: `cli::calls::call_graph_cache_key`/`cached_call_graph` + `ContentCache::tree_key`/`get_entry`/`put_entry`; serde derives on `CallEdge`/`CallGraph`)
2026-12-08 (`function` fact column + `idx_function` + `FactStore::facts_for_function` for analysis facts, auto-migrated with backfill)
2026-12-08 (constant propagation: `core::dataflow::{ConstValue, DefValue, constant_propagation}` — a forward must-analysis over a per-variable {constant, overdefined} lattice reporting uses whose value is a single known constant on every path; `Definition.value` carries frontend-summarized RHS values (`DefValue::Const` for literals, `DefValue::Var` for bare-identifier copies) populated by all five CFG lowerings for simple `x = <literal|ident>` assignments/declarations; `strata dataflow --analysis constant-propagation` on all five languages; `constant_propagation` fact type)
2026-12-08 (JavaScript frontend: `frontends::js` (`JsFile` parse/symbols/imports/exports/`local_imports`/`requires`/call-sites/`semantic_model`), `js::cfg` CFG lowering (`JS_CFG_ASSUMPTIONS`), `js_project::JsProject` call graph over entry-directory `.js`/`.jsx`/`.mjs`/`.cjs` discovery with ESM + `require` resolution (`js-call-graph` producer), `strata symbols`/`dataflow`/`calls` JavaScript dispatch, and JavaScript call-graph evidence in concept classification; fixture `tests/fixtures/js-sample/`; `module.exports`/`exports.x` and dynamic `import()` unmodeled)
2026-12-08 (Rust CFG let-chains: `rust::cfg::condition_parts` handles `let_chain` conditions on `if`/`while` — each `let_condition` contributes pattern defs and value uses, plain expressions contribute uses; previously the whole chain fell back to `uses_of`, losing pattern bindings and counting bound names as uses)
2026-12-07 (Rust CFG `use`/`extern crate` declarations: `rust::cfg::use_bound_names`/`path_last_segment` bind imported names in the enclosing scope — leaf identifiers, `as` aliases, `self` items (binding the parent path's last segment), nested `use_list`/`scoped_use_list` recursion; `use_wildcard` and `crate`/`self`/`super` path keywords bind nothing; `extern_crate_declaration` binds its `alias` (or `name`))
2026-12-07 (Rust CFG `?` in macro token trees: `rust::cfg::contains_try` now scans all children (not just named) for the anonymous `"?"` token inside `token_tree`s, so `foo!(bar()?)`/`println!("{}", opt?)` split to the shared dead-end exit like parsed `try_expression`s; attribute token trees are skipped (`?` there is attribute syntax); the `macro_invocation` gen path now uses `emit_with_try`; all token-tree uses stay in the pre-split block)
2026-12-07 (C CFG array bounds: `c::cfg::collect_array_sizes` collects `array_declarator` `size` expressions in declarator chains (`int a[n]`, `int a[2][m]`, `int (*p)[k]`) as uses emitted before the initializer — VLA bounds were previously dropped entirely; function declarators/parameter lists are a different scope and are skipped, `[*]` inferred sizes contribute nothing; VLA semantics beyond the uses stay unmodeled)
2026-12-07 (Python CFG nested defs clarified: `python::cfg::function_graphs` already lowers every `function_definition` — including nested ones — to its own graph and `gen_function_stmt` binds the name in the enclosing scope; the "nested def bodies are not analyzed" assumption wording was misleading and now reads "lower to their own graphs (skipped within the enclosing function's CFG)")
2026-12-07 (Rust CFG async closures corrected: tree-sitter-rust has no `async_closure_expression` node — `async |x| ..`/`async move |x| ..` parse as plain `closure_expression`, so they already lowered to `<closure@LINE:COL>` graphs; docs/assumptions updated and the dead `async_closure_expression` kind strings removed)
2026-12-07 (Rust CFG nested items: `rust::cfg::gen_item` binds `function_item`/`struct_item`/`enum_item`/`union_item`/`trait_item`/`mod_item`/`const_item`/`static_item`/`type_item` names as definitions in the enclosing scope — nested item bodies already lowered to their own graphs via the top-level walk (the "nested items unanalyzed" doc was stale); `use`/`impl`/`macro_rules!`/`extern crate` still bind nothing)
2026-12-07 (Rust CFG match-arm guards fixed + lowered: the guard lives in `match_pattern`'s `condition` field, not `match_arm` — the old lookup always missed it, so guard identifiers were wrongly bound as pattern defs and their uses dropped; `rust::cfg::gen_guard`/`gen_let_condition` now read the guard correctly, lower control-flow guards (`pat if if ..`/`match ..`) to real branches, bind `let`/`let_chain` guard patterns, and emit other guards as flat uses)
2026-12-07 (C CFG GNU statement expressions: `c::cfg::gen_value`/`structured_value` recognize `parenthesized_expression`→`compound_statement` (how tree-sitter-c parses `({ ... })`) and lower the inner statements via `gen_seq` in order — inner declarations bind definitions and control flow inside works; bindings ignore the statement expression's block scope (name-only identity, same approximation as Rust `block` exprs); `longjmp`/`setjmp`/`alloca`/VLA stay unmodeled)
2026-12-07 (Python CFG lambda walrus scope: `python::cfg::build_lambda` now emits `walrus_defs_of(body)` alongside body uses — `:=` targets bind in the lambda's own scope (verified against CPython: they do not leak to the enclosing function), correcting the prior "enclosing scope, unmodeled" approximation; `collect_walrus` still skips lambda interiors for enclosing-scope collection)
2026-12-07 (Rust CFG async blocks: `rust::cfg::function_graphs_with_variants` also lowers each `async_block` into its own `FunctionGraph` named `<async@LINE:COL>` paired with `function_variant` — the `block` child lowers via `gen_seq` like a function body, captured variables are uses without definitions, and `?` inside splits only the async graph's own dead-end exit; async closures and nested items stay unanalyzed)
2026-12-07 (variant-scoped fact invalidation: `core::fact_store::FactStore::delete_for_source_and_variant` deletes producer+source facts matching one canonical variant — untagged legacy rows count as agnostic, mirroring `query_by_type_for_variant`; `strata versions` uses it since version facts are stored under the single invocation variant per run, while multi-variant producers keep all-variant `delete_for_source`)
2026-12-07 (C CFG value-position control flow: `c::cfg::gen_value` lowers top-level comma operands to ordered statements and `&&`/`||`/`?:` (plus `!` over them) to real short-circuit blocks via `gen_cond` with both outcomes converging on a join — applied at assignment RHS, `init_declarator` values, `return` operands, expression statements, and the `switch` discriminant (`disc_src` re-targets case-entry/no-match edges); `unparen`/`short_circuit_value`/`structured_value` detect the shapes; operators nested inside other expressions stay flat)
2026-12-07 (Rust CFG value-position control flow: `rust::cfg::value_expr` unwraps parentheses and recognizes `if`/`match`/`for`/`while`/`loop`/`block` expressions in value position — `let` initializers, assignment RHS, `return`/`break`/`continue` operands, `for` iterables, `match` scrutinees, and `if`/`while` conditions now lower to real branches via the existing `gen_*` paths so definitions inside arms reach the join; `let_else_tail` shares the let-else split; `block` bindings ignore block scoping; nested-inside-other-expression and `?`-wrapped values stay flat)
2026-12-07 (C CFG condition short-circuit: `c::cfg::gen_cond` lowers `if`/`for`/`while`/`do`-`while` conditions into real control flow — `&&`/`||` split operands into blocks with short-circuit edges, `!` swaps truthy/falsy targets, parentheses recurse, and `?:` evaluates the picked arm; `logical_operator`/`is_logical_not` detect the operator tokens; value positions (initializers, call args, `switch` discriminant) and comma expressions stay flat)
2026-12-07 (Cargo non-string `[workspace.package]` inheritance: `core::cargo::render_value` renders non-string workspace.package values into `CargoModel::package_inherited` — strings verbatim, arrays/tables in inline TOML-ish form, scalars via `Display`)
2026-12-07 (Python CFG def/class name bindings: `python::cfg::gen_function_stmt`/`function_def_uses` model `def` statements — the name binds a definition and parameter defaults plus parameter/return annotations contribute uses; `decorated_definition` emits decorator uses then delegates to `gen_function_stmt`/`gen_class` for the wrapped definition; `class_stmt_uses` counts def-time uses for methods and decorated members without binding names)
2026-12-07 (Rust CFG `?` edges: `rust::cfg` lowers `try_expression` sites to early-return splits — `contains_try` scans lowered subtrees (skipping closure/async/item interiors), `CfgBuilder::try_split`/`emit_with_try`/`exit_block` edge the pre-`?` block to a shared per-graph dead-end exit block and a success continuation holding defs; applies to let/assign/expr/tail statements, if/while conditions, match scrutinees and arm guards, for iterators, let-else values, and closure expression bodies; decision `docs/decisions/rust-try-cfg-edges.md`)
2026-12-07 (Python CFG class bodies: `python::cfg::gen_class`/`class_stmt_uses` model `class` definitions — the name binds a local def, `superclasses` header arguments and each top-level body statement contribute creation-time uses (simple assignments contribute RHS/place uses only; `def`/`import` bind class attributes; decorated defs contribute decorator uses; nested classes recurse; other statements fall back to syntactic uses that may over-count binding positions))
2026-12-07 (Python CFG try handlers: `python::cfg::gen_try` edges each `except`/`except*` handler entry from every block created while generating the try body — an exception can be raised at any statement, so handler entries now see definitions made inside the body; `else` still runs only on normal completion)
2026-12-07 (nested `strata.toml` configs: `ScanOptions` gains `nested_configs`/`applied_config`; `ProjectConfig::scan_options` enables discovery; `scan_repository_inner` resolves a `NestedFrame` chain per directory — additive `extra_excludes`/`generated_dirs`, nearest-explicit `include_generated`, `[analysis]` ignored with warnings, malformed configs warn-and-skip; `Repository` gains `warnings`; decision `docs/decisions/nested-strata-config.md`)
2026-12-07 (Rust CFG closures: `rust::cfg::function_graphs_with_variants` also lowers each `closure_expression` into its own `FunctionGraph` named `<closure@LINE:COL>` paired with `function_variant` — `closure_parameters` children (bare patterns or typed `parameter`s) become entry defs via `pattern_defs`, block bodies lower via `gen_seq`, expression bodies contribute uses; async blocks/closures stay unanalyzed)
2026-12-07 (C CFG case ranges: `c::cfg::gen_switch` emits uses for every non-statement child of a `case_statement`, so GNU `case lo ... hi` range tails (parsed as `ERROR` nodes) contribute their endpoint identifiers as label uses in the head block)
2026-12-07 (Python CFG lambdas: `python::cfg::function_graphs` also lowers each named `lambda` node into its own `FunctionGraph` named `<lambda@LINE:COL>` — parameters are entry defs via `param_parts`, the single-expression body contributes uses; `:=` targets inside lambdas bind the enclosing scope and are not modeled; the anonymous `lambda` keyword token shares the node kind and is excluded via `is_named()`)
2026-12-07 (Go CFG func literals: `go::cfg::function_graphs[_with_variants]` now also lowers each `func_literal` into its own `FunctionGraph` named `<func_literal@LINE:COL>` — parameters are entry defs, captured variables are uses without definitions, and literal interiors remain excluded from the enclosing function's uses)
2026-12-07 (Python CFG `finally` on exits: `python::cfg` tracks enclosing `finally` clauses on `finally_stack` (tagged by try body-block id, stored as byte ranges re-located via the parse tree); `return`/`raise` run all enclosing finallys, `break`/`continue` run finallys pushed inside their target loop via `LoopCtx::finally_depth`; normal completion still emits `finally` into the join)
2026-12-07 (C CFG nested-expression assignments: `c::cfg::expr_parts`/`collect_expr_parts` bind identifier targets of `assignment_expression`/`update_expression`/`comma_expression` descendants anywhere in an expression — conditions, case values, call arguments, initializer values — via `emit_expr_stmt`; ordering within one expression stays flattened)
2026-12-07 (Python CFG decorator/type-alias uses: `decorated_definition` decorator expressions and `type_alias_statement` RHS type expressions contribute variable uses in `python::cfg`; decorated bodies stay unanalyzed and alias names bind no definition)
2026-12-07 (Go CFG expression-switch `fallthrough`: `go::cfg::gen_switch` edges a case's exit to the next clause in source order via `case_falls_through`; trailing `fallthrough` (invalid Go) falls back to the join; type-switch/select unaffected)
2026-12-07 (C CFG goto/labels: `c::cfg` models `goto`/labeled statements — labels get entry blocks, forward gotos resolve post-body via `pending_gotos`, dead-code labels revive only when goto-targeted; `gen_seq`/`gen_case` no longer stop scanning at dead fallthrough; `goto_statement` added to `is_statement_kind`)
2026-12-07 (Rust CFG labeled break/continue: `'a:` loop labels register break/continue targets via `rust::cfg::label_targets`/`register_loop_label`; `break 'a`/`continue 'a` resolve to the enclosing labeled loop with nearest-loop fallback for invalid labels; `label` subtrees no longer leak identifiers as uses)
2026-12-07 (Go CFG labeled break/continue: `go::cfg` resolves `break L`/`continue L` to the enclosing labeled `for`/`switch`/`select`'s exit/continue blocks via `label_targets`/`pending_label`; invalid label uses fall back to innermost binding)
2026-12-07 (fact store `idx_producer_source` composite index on `(producer, source)` backing `delete_for_source` invalidation deletes)
2026-12-07 (concept-classification invalidation: `cli::concepts::store_classifications` takes the repo scope, records it as fact provenance `source` (replacing the concept-name source; the concept name remains in the fact payload), and deletes prior `concept-engine` facts for the scope via `FactStore::delete_for_source`; `core::concepts::PRODUCER` names the producer; `strata concepts --db` now replaces on rerun)
2026-12-07 (Go CFG goto/labels: `go::cfg` models `goto`/labeled statements — labels get entry blocks, forward gotos resolve post-body, dead-code labels revive only when targeted; labeled break/continue remain unmodeled)
2026-12-07 (Rust CFG format-string captures: `{name}`/`{:>width$}` captures inside std format macros count as uses via `rust::cfg::collect_format_captures`/`in_format_macro`)
2026-12-07 (Rust CFG let-else: `let ... else` branches modeled as diverging dead ends via `rust::cfg::gen_let`)
2026-12-07 (Python CFG match patterns: `python::cfg::case_pattern_parts` binds capture/splat/as/keyword/class/dict case-pattern names as definitions and counts class names + dotted value-pattern roots as uses)
2026-12-07 (Rust CFG destructuring assignment: `(a, b) = t` binds leaf identifiers as definitions, place expressions as uses; `rust::cfg::destructure_lhs`)
2026-12-07 (incremental invalidation slice: `FactStore::delete_for_source` producer+source scoped deletion; `strata dataflow`/`calls`/`versions --db` replace prior facts for the analyzed scope on rerun)
2026-12-07 (fact store created_at index: `idx_created_at` on `created_at` column for time-based queries)
2026-12-07 (fact store configuration index: `idx_configuration` on `configuration` column for filtering by configuration)
2026-12-07 (fact store producer index: `idx_producer` on `producer` column for filtering by analysis pass)
2026-12-07 (C simple typedef aliased types surfaced in `Symbol::signature`)
2026-12-07 (Python PEP 695 `type` aliases surfaced in `Symbol::signature`)
2026-12-07 (Go `type` spec/alias underlying types surfaced in `Symbol::signature`)
2026-12-07 (Rust `const`/`static`/type-alias declared types surfaced in `Symbol::signature`)
2026-12-07 (C file-scope variable declared types surfaced in `Symbol::signature`)
2026-12-07 (Go `var`/`const` declared types surfaced in `Symbol::signature`)
2026-12-07 (Go filename-implied constraints: `go::build::filename_variant` conjoins `_GOOS`/`_GOARCH`/`_test.go` suffixes with comment constraints)
2026-12-07 (C preprocessor variants: `frontends::c::preproc`, `CFile::variant_for`, `c::cfg::function_graphs_with_variants`, `strata dataflow <file.c|file.h>` per-function variant tagging)
2026-12-07 (Go build constraints: `frontends::go::build`, `GoFile::build_constraints`/`build_variant`, `go::cfg::function_graphs_with_variants`, `strata dataflow <file.go>` variant tagging)
2026-12-06 (Cargo [profile.*.package/build-override] overrides modeled as profile_overrides)
2026-12-06 (user-global strata.toml `[analysis]` defaults layered under project config)
2026-12-06 (`[analysis] enabled` engine gating, Cargo workspace.package/patch/profile/member verification, CMake include/subdirectory following, VCS ignore sources, project-config diff domain)
2026-12-06 (`[analysis] enabled` engine selection: `ProjectConfig::engine_enabled`, `dataflow::ANALYSES`, CLI gating of `versions`/`dataflow`/`calls`/`concepts`/`query`/`diff`/`build`/`cargo`/`cmake`/`generated`)
2026-12-06 (generated-file tagging: `[scan] include_generated`/`generated_dirs` in `core::config`, `FileEntry::generated` + marker detection + `ScanOptions` in `core::scan`, `strata scan` generated count, `EntityProfile::generated`)
2026-12-06 (C CFG lowering: `frontends::c::cfg`, `strata dataflow <file.c|file.h>`, all five analyses on C)
2026-12-06 (C call graph: `frontends::c_project`, `c::CFile::include_directives`, `strata calls <file.c|file.h>`, `c-call-graph` facts, C call evidence in concepts)
2026-12-06 (C frontend: `frontends::c`, `strata symbols <file.c|file.h>`, C semantic models in concepts/diff)
2026-12-06 (Rust call graph: `frontends::callgraph`, `rust::RustFile::call_sites`, `cli::calls`, `strata calls`, `call_edge` facts)
2026-12-06 (Python call graph: `frontends::python_project`, `python::PythonFile::{imports,call_sites}`, `strata calls <script.py>`)
2026-12-06 (Python call evidence in concept profiles: `cli::concepts::python_call_evidence`)
2026-12-06 (Go frontend + call graph: `frontends::go`, `frontends::go_project`, `strata symbols <file.go>`, `strata calls <file.go>`)
2026-12-06 (Go CFG lowering + concept evidence: `frontends::go::cfg`, `strata dataflow <file.go>`, Go profiles in `cli::concepts`)
2026-12-06 (variant satisfiability query: `FactStore::query_by_type_for_configuration`)
2026-12-06 (Rust cfg-derived data-flow variants: `core::cfgexpr`, `Variant::merge`, `RustFile::cfg_predicates_for`, `rust::cfg::function_graphs_with_variants`)
2026-12-09 (compile-command-driven C/C++ preprocessor variants: `compile_commands::find_for_file`/`CompileEntry::defined_macros`, `c::preproc::variant_for_source_with_defines`, `variant_for_with_defines`, `function_graphs_with_defines`, `strata dataflow` define-aware variant tagging)
2026-12-09 (compile-command defines for C/C++ call edges: `CProject`/`CppProject::call_graph_with_defines`, `cli::calls::compile_defines`, call-graph cache fingerprinting of compile_commands.json)
2026-12-09 (compile-command defines for concept entity variants: `cli::concepts::entity_variants` resolves C/C++ functions against `compile_commands::find_for_file` defines)
2026-12-09 (`strata entities` Go/Rust fact variants: `cli::entities::VariantFile` generalizes per-declaration variant derivation — Go `GoFile::build_variant` file-level `//go:build`/filename constraints (incl. the `semantic_entity` anchor), Rust `rust::cfg::function_variant`/`file_variant` via new `RustFile::node_for_range` for `#[cfg]`/`#![cfg]` on symbols and imports; all conjoined with `--variant`, JS/TS/Python remain agnostic)
2026-12-09 (fact-store lookup columns for remaining fact families: `module`/`ecosystem`/`diag_kind` columns + `idx_module`/`idx_ecosystem`/`idx_diag_kind` on `import`/`dependency_version`/`diagnostic` facts, `name` indexing extended to `build_target`/`language_version`/`dependency_version`, `FactQuery::module`/`::ecosystem`/`::diag_kind` filters exposed via `strata facts --module`/`--ecosystem`/`--diag-kind`, roadmap 2.3)
2026-12-10 (branch guards + branch-pruning analysis: `FunctionGraph.branches`/`BranchGuard` record conditional edges with guard `Expr`s (`#[serde(default)]`); `rust::cfg` annotates plain-expression `if`/`while` conditions (negated on the false edge; `let`/control-flow conditions unguarded); `core::dataflow::branch_pruning` reuses the const-prop fixpoint (`const_envs`) to report `DeadBranch`/`dead_branch` facts via `strata dataflow --analysis branch-pruning`; decision `docs/decisions/branch-guards.md`)
2026-12-10 (branch guards for JS/TS, Go, Python, C/C++: `js::cfg`/`go::cfg`/`python::cfg` annotate `if`/`while`/`for(;;)`/`do-while`/`for cond`/`if`-`elif`-`while` conditions via `edge_guarded`/`cond_edges`; `c::cfg` (shared with `cpp::cfg`) annotates single-block `gen_cond` decisions via `cond_guard`/`record_cond_guards`/`single_block_cond` — `&&`/`||`/`?:` stay unguarded; `branch_pruning` treats `Int(0)` as falsy (`guard_is_false`) and `Expr::eval` folds `!` on integers; Python `not_operator` now summarizes via `unary_def_value`)
2026-12-10 (corpus runner: `strata corpus run` executes manifest pilot runs — `repo` entries clone/fetch pinned revisions under `--checkout-dir` (default `target/corpus-checkouts`), `path` entries resolve locally, `subdir` scopes scan roots, `exclusions` become scan matchers; per-entry metrics cover files-by-language/generated counts/parse diagnostics/semantic symbols+imports+call-sites/optional `--with-callgraph` coverage-deduped project-loader seeds/`--with-dataflow` per-analysis fact counts/stage timings/wall time/Linux peak RSS, persisted per project via `--baselines`; first pilot baselines under `corpus/baselines/`; `core::corpus` gained `excludes_matcher`/`slug`; `CProject`/`CppProject` call-graph `declared` passes now reuse per-file symbol-name sets instead of recomputing `symbols()` per include-closure member)
2026-12-10 (taint analysis: `core::dataflow::taint_analysis` — documented-subset source-to-sink may-analysis treating `value: None` definitions as `DefId`-identified sources propagated through `Const`/`Var`/`Expr` defs to `VariableUse`/`ExprUse` sinks; bounded per-use source lists with `truncated` flag; `tainted_use` facts, `dataflow.taint-analysis` pass, `strata dataflow --analysis taint-analysis`; decision `docs/decisions/taint-analysis.md`)
2026-12-10 (release automation: `release-plz.toml` + `.github/workflows/release-plz.yml` — unified product versioning via `version_group` across `strata-core`/`strata-frontends`/`strata-cli` in `git_only` mode (git tags, no crates.io), `strata-cli` facade owns the single `v{{ version }}` tag + GitHub release and the root `CHANGELOG.md` (`changelog_include` aggregates all crates); `ci.yml` gained a conventional-PR-title check (`amannn/action-semantic-pull-request@v6`); new `audit.yml` weekly `cargo audit`, `.github/dependabot.yml` (cargo + github-actions), `CHANGELOG.md` seed; decision `docs/decisions/release-process.md`)
2026-12-10 (supply-chain CI: `deny.toml` + `cargo deny` job in `ci.yml` (advisories/licenses/bans/sources) and `cargo machete` unused-dep job scoped to `core`/`cli`/`frontends` — root-level run false-positives on `tests/fixtures/cargo-sample`; weekly `audit.yml` kept as scheduled new-advisory canary; dep fixes: `rusqlite` 0.32→0.41 (`libsqlite3-sys` 0.39 bundles patched SQLite per RUSTSEC-2026-0459) and `chrono`→`jiff` 1.x (RUSTSEC-2026-0543 unmaintained; `Utc::now()` timestamps/RFC3339 only); yanked `serde` 1.0.229→1.0.230)
2026-12-11 (Java frontend depth + Maven/Gradle build models: `frontends::java` Tier 1–2 (`JavaFile` symbols/imports/call-sites/`semantic_model` over `.java`, `java::cfg` CFG lowering with `JAVA_CFG_ASSUMPTIONS`, `java_project::JavaProject` package-declaration source roots + type index call graph with `JAVA_CALL_GRAPH_ASSUMPTIONS`, `strata symbols`/`dataflow`/`calls` Java dispatch, Java call evidence in concept classification; fixture `tests/fixtures/java-sample/`); `core::build::maven` pom.xml-subset parser (quick-xml DOM, `${...}` interpolation, parent fallback, modules, four-section dependencies, profiles, plugins, repositories) and `core::build::gradle` build.gradle/build.gradle.kts tolerant DSL scanner (plugins/apply/alias, deps in string/map/opaque notation, repositories, java toolchain, sourceSets, tasks) with `strata maven`/`strata gradle` gated on `build-model`; fixtures `tests/fixtures/{maven,gradle}-sample/`; roadmap 2.1/2.4)
2026-12-11 (structured CLI output: `core::result` `strata-result/1` envelope — `ResultEnvelope`/`SnapshotInfo`/`ResultStatus`/`PageInfo` — wraps every `--json` command payload with schema/command/request/snapshot/status/results/limitations/coverage/page; advertised as `strata-result/1` in `plugin::SUPPORTED_PAYLOADS`; `export`/`import`/`concepts --export` bypass by design; decision `structured-query-results.md` Accepted; roadmap 2G/G1)
2026-12-11 (C++ CFG gap closures: `c::cfg` `try_statement`/`catch_clause` lower with block-granularity exception edges — every try-body block (incl. the pre-existing entry block for straight-line bodies) reaches each catch entry, catch params bind defs, `throw` kills the fallthrough path; `condition_clause` init statements (`if (init; cond)`) lower before the condition in statement and value positions and condition declarations (`if (T x = e)`) bind names via `gen_condition_declaration`; `lambda_expression`s produce `<lambda@LINE:COL>` graphs (`build_lambda_graph`) with param/init-capture entry defs while `lambda_capture_uses`/`capture_spec_uses` record free vars and capture-specifier reads as enclosing uses — the documented C++ CFG subset is now fully modeled; `CPP_CFG_ASSUMPTIONS` updated)
2026-12-11 (concept suite CLI: `strata concepts suites <dir|file.toml> [--definitions <path>]... [--json]` — `cli::concepts::run_suites` composes builtins + `--definitions` + the suite dir's `concepts/` subdir (unique-name enforcement via `load_definitions`), runs `concept_suite::run_suite` per suite, prints PASS/FAIL case summaries, exits nonzero on failures, and wraps reports in the `strata-result/1` envelope under `--json`; `CaseResult`/`SuiteReport`/`Expect` gained `Serialize`; roadmap 2F/F3)
2026-12-11 (`strata-error/1` structured errors: `core::error::ErrorEnvelope`/`ErrorClass` (kebab-case usage/not-found/analysis-failed/internal) emitted on stderr for every `--json` command failure via the `cli_error` helper in `cli/src/lib.rs` — ~96 failure sites converted to stable snake-case codes (`not_found`/`usage`/`parse_failed`/`analysis_failed`/`store_error`/`io_error`/`serialization_failed`/`internal_error`); failures before `--json` parsing and non-`--json` commands (`export`/`import`/`plugin run`) keep plain-text errors; roadmap 2G/G1)
2026-12-11 (`strata diagnostics` command + `strata-diagnostics/1` first producer: `cli::diagnostics` queries `diagnostic` facts via `FactQuery`/`query_page`, deserializes payloads to `core::diagnostics::Diagnostic`, emits the versioned payload inside `strata-result/1` with coverage counters (`matched_rows`/`malformed_rows`/`files_with_diagnostics`); `--kind`/`--producer`/`--source`/`--variant`/`--limit`/`--cursor` filters; payload schema documented in `docs/architecture/payload-catalog.md`)
2026-12-11 (`strata analyze` umbrella command, G5 first slice: `cli::analyze::run` composes `entities::extract_entities` + `versions`/`deps` fact storage + `concepts::classify_repository`/`store_classifications` into one `FactStore` (default `<dir>/.strata/facts.db`); `--db`/`--variant`/`--definitions`/`--json` flags; `ANALYZE_LIMITATIONS` documents that per-function dataflow and per-entry-point call graphs remain single commands pending pipeline extraction; `cli/src/analyze.rs`)
2026-12-11 (plugin-fact provenance write path: `strata plugin run --db <facts.db>` stores a plugin's `strata-facts/1` array output via `cli::facts::import_plugin_facts`, retagging provenance per `plugin-payload-catalog.md` §3 — producer `plugin:<name>`, manifest `producer_version`, `source_kind: plugin`, certainty reset to `possible` at the trust boundary, `trust:<level>` assumption appended; non-array output rejected; 2G/G3)
2026-12-11 (keyset cursor pagination for `strata facts`: `FactQuery::after_id` + `FactStore::query_page` (shared `exported_sql` builder now SELECTs row `id`) emit the last row's insertion id as `page.cursor` on full `--limit` pages; `--cursor <id>` flag continues a page; other paginated commands keep `cursor: null` — roadmap 2G/G1)
2026-12-11 (snapshot identity: `core::vcs::head_revision` reads `.git` metadata directly (loose refs, `packed-refs`, `commondir` worktrees, detached HEAD — no subprocess) and `SnapshotInfo::for_path` now populates `snapshot.revision` (12-char hash, omitted outside worktrees); `SnapshotInfo::for_path_with_config` attaches the hex `ProjectConfig::fingerprint` as `snapshot.config_fingerprint` on the config-discovered `--json` command arms; remaining 2G gaps: cursor pagination, per-command payload normalization)
2026-12-11 (`--format json|text` CLI alias: `normalize_format_args` in `cli/src/main.rs` rewrites `--format json`/`--format=json` to `--json` and drops the `text` spellings before command dispatch, so every `--json` command accepts the standardized `--format` surface while `--json` remains; invalid/missing values fall through to `usage()`; unit tests in `cli/src/main.rs`; roadmap 2G/G1)
2026-12-11 (call-edge pagination: `FactStore::callers_of_page`/`callees_of_page` add `id > after_id` keyset + `LIMIT` to the endpoint-column call-edge query, returning `(Vec<Fact>, Option<cursor>)` with the same full-page convention as `query_page`; `strata callers`/`callees` accept `--limit`/`--cursor` and emit `page` metadata in the `strata-result/1` envelope; roadmap 2G/G1)
2026-12-11 (`strata dataflow` pipeline extracted to `cli::dataflow::run` — the ~1200-line command arm moved out of `cli/src/main.rs` into `cli/src/dataflow.rs` behind `DataflowOptions` + an `out: &mut dyn Write` sink (all 50 `println!` sites became `writeln!`; `strata dataflow` output unchanged); `discover_config`/`engine_disabled`/`engine_disabled_quiet` moved to `cli/src/lib.rs` as shared helpers; `strata analyze` gained `--with-callgraph` (corpus-style `callgraph_seeds` now `pub(crate)`, `calls::call_graph_producer` extension→producer/assumptions map shared with the `strata calls` arm, `build_call_graph`+`store_call_edges` per seed) and `--with-dataflow` (all 13 analyses × every supported file through `dataflow::run` with `io::sink()` output, failures counted not fatal); `AnalyzeOptions`/`analyze::limitations` replace `ANALYZE_LIMITATIONS`; roadmap 2G/G5)
