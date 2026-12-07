# Project Status

Current state of the Strata repository as of 2026-12-07.

## Summary

**Status:** Phase 1 vertical slice complete — all roadmap items 1.1–1.11 done; Phase 2 expansion underway (Rust, Python, Go, and C frontends, call graphs for all four languages, data-flow analyses over Rust/Python/Go/C CFGs, Cargo.toml/CMakeLists.txt parsing, language/toolchain version detection, fact export/import, the canonical cross-language semantic model, configuration variants, `strata.toml` project configuration, `[analysis] enabled` engine selection, and Go/C build-constraint variant tagging implemented; first incremental-invalidation slice: `FactStore::delete_for_source` with replace-on-rerun fact storage for `strata dataflow`/`calls`/`versions`/`concepts --db`)

The repository now contains a buildable Rust workspace (`core/`, `frontends/`, `cli/`), a repository scanner, CI, and the full documentation foundation. The Phase 1 vertical slice is complete: repository scanning, Makefile build-model parsing, generated-artifact tracking, a fact store, a graph library, Rust and Python frontends, data-flow analyses over Rust and Python CFGs (reaching definitions, liveness, dead-store detection, use-def chains), and an executable concept system are implemented. Phase 2 has added Rust, Python, Go, and C frontends, Rust+Python+Go call graphs and data-flow analyses, Cargo.toml and CMakeLists.txt parsing, language/toolchain version detection, fact export/import, the canonical language semantic model (`core::semantic_model`) that all frontends lower into, and a variant dimension tagging facts by configuration with exact and constraint-satisfaction queries (`core::variant`). Go `//go:build`/`// +build` constraints and C `#if`/`#ifdef`/`#ifndef`/`#elif`/`#else` conditionals now tag `strata dataflow` facts via `frontends::go::build` and `frontends::c::preproc`, and Go call edges carry variants derived from merged endpoint file build variants (`CallEdge::variant`); Rust and C call edges likewise merge endpoint `#[cfg]`/preprocessor-conditional variants, and `concept_classification` facts carry per-entity variants (`cli::concepts::entity_variants`). All other technical direction remains in the proposed state, based on the accompanying technical blueprint.

## What exists today

- Repository directory structure created
- Documentation foundation established (this file and related docs)
- Technical blueprint outlining the intended architecture and approach
- Git repository structure (.gitignore, GitHub templates)
- Branching strategy and git workflow documented
- GitHub CLI (gh) integration guidance documented
- Apache-2.0 LICENSE and CONTRIBUTING.md for human contributors
- Plan for gradual agent-skills adoption ([`development/agent-skills.md`](development/agent-skills.md)); no skills created yet
- Research on CI/CD and release automation completed
- Research on the programming language landscape (versions, features, typical projects, frontend prioritization signals) completed — [`research/programming-language-landscape.md`](research/programming-language-landscape.md)
- Research on prior-art open-source projects (rust-analyzer/salsa, Glean, SCIP, Kythe, Joern, CodeQL/Semgrep/Infer, difftastic, Zoekt, stack-graphs, compiler fact-export ecosystems) completed, with a milestone map to the roadmap — [`research/prior-art-open-source-projects.md`](research/prior-art-open-source-projects.md)
- Research on real-world corpus projects (flagship open-source repos per ecosystem for the testing corpus: Linux, Firefox/Thunderbird, Kubernetes, VS Code, Proton repos, etc., with sizes and build systems) completed — [`research/real-world-corpus-projects.md`](research/real-world-corpus-projects.md)
- Rust toolchain (Cargo workspace) and GitHub Actions CI
- Repository scanner (`strata-core::scan`) with language detection
- CLI with repository scanning, build-model commands, symbols, data-flow analyses, call graphs, concepts/query, semantic diff, version detection, fact export/import, project config display, and version reporting

## What is implemented

- **Cargo workspace:** `core/` (strata-core library), `frontends/` (strata-frontends library), and `cli/` (strata-cli library plus `strata` binary), edition 2021, Apache-2.0
- **Repository scanning:** recursive file discovery with extension-based language detection, deterministic ordering, skips `.git`/`target`/`node_modules`, honors per-directory `.gitignore`/`.ignore` files (deeper and `.ignore` take precedence, `!` whitelists apply) plus git's global `core.excludesFile` and the enclosing repo's `.git/info/exclude` (lower precedence than `.gitignore`) and `strata.toml` `[scan] extra_excludes` gitignore-style patterns, tags generated files via header markers and `[scan] generated_dirs` (`include_generated = false` excludes them), exposed via `strata scan`
- **Makefile build-model parsing:** `core::build` parses a documented Makefile subset into targets, prerequisites, recipes, and variables with `$(VAR)` expansion and configuration overrides (`strata build <makefile> --set K=V`)
- **Cargo manifest parsing:** `core::cargo` parses a documented Cargo.toml subset into package metadata, workspace members (with `members`/`exclude` glob verification against the filesystem), targets (explicit tables + auto-discovery with `auto*` flags), dependencies (normal/dev/build, target-specific, optional, path/git/workspace sources — `workspace = true` specs resolve one level against the nearest `[workspace.dependencies]`/`[workspace.package]` (member features union, `optional` merges, workspace `path` deps re-rooted at the workspace dir, `package.version`/`edition`/`rust-version` inheritance), marked `workspace_inherited`; dependency renames via `package = "..."` are modeled on `Dependency::package`, with workspace-inherited deps taking the rename from the `[workspace.dependencies]` entry since Cargo ignores a member-side `package` key), and features plus target `required-features` gating, and `[patch.<registry>]` overrides (applied to matching registry deps by package name via `Dependency::patch`; version-req compatibility not evaluated) plus `[profile.<name>]` scalar settings (per-package overrides unmodeled); exposed via `strata cargo <manifest>`
- **CMakeLists.txt parsing:** `core::cmake` parses a documented CMakeLists.txt subset into project metadata, `set()` variables with `${VAR}` expansion, targets (executable/library/custom), per-target properties (link libraries, include dirs, compile definitions, extra sources), `add_custom_command` generated artifacts, and `include()`/`add_subdirectory()` references (recorded expanded; resolvable files followed recursively, once per file — `include()` searches the including file's directory then `CMAKE_MODULE_PATH` entries; `list(APPEND)` updates variables); exposed via `strata cmake <CMakeLists.txt>`
- **Version detection:** `core::versions` scans a repository for declared language/toolchain versions (Cargo `edition`/`rust-version`, `rust-toolchain[.toml]`, go.mod `go`/`toolchain`, pyproject `requires-python`/Poetry, `.python-version`, `cmake_minimum_required`, `.nvmrc`/`.node-version`) with source provenance; exposed via `strata versions <dir> [--db <path>]` — detected declarations persist as `language_version` facts with provenance. Detection only — no version-gated semantic evaluation yet
- **Source and generated-artifact mappings:** `core::build` detects generated files from recipes (output redirection patterns), tracks generator identity, inputs, configuration variables, and line-based range mappings; exposed via `strata generated <makefile>`
- **Typed fact store with provenance:** `core::fact_store` provides SQLite-backed storage for typed facts (files, symbols, build targets, generated artifacts, data-flow results, call edges, concept classifications, language/toolchain versions) with provenance tracking (source, producer, configuration, assumptions); basic insertion and query APIs implemented, plus normalized `caller`/`callee` endpoint columns with indexes on `call_edge` facts (auto-migrated and backfilled) powering `callers_of`/`callees_of` graph queries exposed via `strata callers <facts.db> <entity>`/`strata callees <facts.db> <entity>`, and `producer`/`configuration`/`created_at`/`(producer, source)` indexes for filtering by analysis pass, configuration, time, and invalidation scope; `export_facts`/`import_facts` provide lossless row-level portability, exposed via `strata export`/`strata import`; `delete_for_source` provides scoped invalidation (exact file source or directory-prefix match, producer-scoped, LIKE-escaped), and `strata dataflow`/`calls`/`versions`/`concepts` replace prior facts for the analyzed scope on `--db` reruns instead of accumulating duplicates (`concept_classification` facts carry the repository root as their provenance `source`, so `strata concepts --db` invalidates prior classifications for that scope; deletion is not variant-scoped)
- **Call/dependency graph:** `core::graph` provides directed graph representation with traversal queries (neighbors, reachability, shortest path); `core::build` extracts dependency graphs from Makefile targets; `frontends::callgraph` builds a Rust call graph — `RustFile::call_sites` extracts call expressions per function and `RustProject::call_graph` resolves them via the module tree and `use` imports (unresolved sites recorded, not guessed); exposed via `strata calls <crate-root.rs> [--db] [--callers-of]` with `call_edge` fact persistence. `frontends::python_project::PythonProject` provides the Python equivalent: `PythonFile::imports`/`call_sites` extract structured imports and per-function calls, the project discovers `.py` files under the script's directory as a dotted module map, and `PythonProject::call_graph` resolves `import`/`from`-imports (incl. relative imports), same-file functions, `self.`/`cls.` methods, `Class.method`, and module-attribute calls; exposed via `strata calls <script.py>` with `call_edge` facts under a `python-call-graph` producer. `frontends::go_project::GoProject` provides the Go equivalent: nearest-`go.mod` module mapping, transitive import following, and a call graph resolving same-package functions, `pkg.F()` import bindings, and `Type.M()`/`pkg.Type.M()` method expressions; exposed via `strata calls <file.go>` with `call_edge` facts under a `go-call-graph` producer. Go symbols, doc comments, `package main` entry-point detection, and resolved call edges feed concept-classification `calls`/`called_by` profile evidence alongside Rust and Python. `frontends::c_project::CProject` provides the C equivalent: the entry directory's `.c` files form a link cluster, quoted `#include`s resolve transitively (including-file dir, ancestors, ancestor `include`/`includes` dirs; angle includes never resolve), and a call graph resolves bare calls to same-file or uniquely-declared definitions preferring the caller's include closure — exposed via `strata calls <file.c|file.h>` with `call_edge` facts under a `c-call-graph` producer; C call edges feed concept-classification evidence too
- **Data-flow analysis (reaching definitions, liveness, dead stores, use-def chains, available variables, available definitions):** `core::dataflow` provides a language-agnostic per-function CFG (`FunctionGraph`), a reaching-definitions engine, may-liveness producing per-block live variable sets, dead-store detection (a definition whose value is never used on any path, derived from may-liveness), use-def chains (def→uses inversion of reaching definitions), available-variables (a forward must-analysis: per-block sets of variables defined on every path — the variable-granularity form of available expressions), and available-definitions (a forward must-analysis over definition sites: per-block sets of definitions reaching entry/exit on every path — the must-counterpart of reaching definitions); `frontends::rust::cfg` lowers Rust function bodies (incl. `impl` methods) and `closure_expression`s to CFGs, `frontends::python::cfg` lowers Python `function_definition`s (incl. methods and nested functions) and `lambda`s to CFGs, `frontends::go::cfg` lowers Go function/method bodies and `func_literal`s to CFGs, and `frontends::c::cfg` lowers C `function_definition` bodies to CFGs, each over a documented supported subset; results are stored as `reaching_definition`/`liveness`/`dead_store`/`use_def_chain`/`available_variables`/`available_definitions` facts with provenance and exposed via `strata dataflow <file.rs|file.py|file.go|file.c|file.h> [--db <path>] [--analysis reaching-definitions|liveness|dead-stores|use-def-chains|available-variables|available-definitions]`
- **Vertical-slice fixture:** `tests/fixtures/vertical-slice/` — Rust + Python project with Makefile build, codegen step, and cross-language workflow (decision: [`decisions/sample-project.md`](decisions/sample-project.md)); `tests/fixtures/vertical-slice-r2/` is a pinned second revision for semantic-diff tests
- **Rust frontend (Tier 1–3-lite):** `strata-frontends::rust` parses Rust via tree-sitter — syntax tree, error recovery, comments, symbol declarations with source ranges (const/static/type-alias declared types in signatures); `strata-frontends::project` (`RustProject`) builds the crate module tree from `mod` declarations and resolves `use` paths (`crate::`/`self::`/`super::`, globs, braced groups) to files and symbols, tracking unresolved (e.g. generated) modules
- **Python frontend (Tier 1–3-lite):** `strata-frontends::python` parses Python via tree-sitter — syntax tree, error recovery, comments, symbol declarations with source ranges (incl. PEP 695 type aliases with RHS types in signatures), structured `imports()`, and per-function `call_sites()` with class/nesting containers; `strata-frontends::python_project` (`PythonProject`) discovers `.py` modules under a script's directory, resolves `import`/`from`-imports (absolute, aliased, relative), and builds a call graph; `strata-frontends::python::cfg` lowers Python function bodies to CFGs (assignments/walrus/augmented, `if`/`elif`/`else`, `for`/`else`, `while`/`else`, `try`/`except`/`else`/`finally`, `with ... as`, `match`, imports-as-defs, parameters with defaults, decorator expressions and `type`-alias RHS expressions as uses) for the shared data-flow analyses
- **Go frontend (Tier 1–3-lite):** `strata-frontends::go` parses Go via tree-sitter — syntax tree, error recovery, comments, symbol declarations with source ranges (package clause, functions, methods with receiver types, struct/interface/type specs, per-name const/var and type specs/aliases, with declared var/const types and underlying type-spec types surfaced in symbol signatures), structured `imports()` (single, grouped, aliased, dot, blank), and per-function/method `call_sites()` (selector calls as `Callee::Method`, func-literal calls attributed to the enclosing function); exposed via `strata symbols <file.go>`; fixture at `tests/fixtures/go-sample/`. `strata-frontends::go_project` (`GoProject`) finds the nearest `go.mod`, maps module imports to directories, follows them transitively, and builds a call graph resolving same-package calls, `pkg.F()` via import bindings, and `Type.M()`/`pkg.Type.M()` method expressions; exposed via `strata calls <file.go>` (`call_edge` facts, `go-call-graph` producer); Go symbols and call edges also feed concept classification. `strata-frontends::go::cfg` lowers Go function/method bodies to CFGs — `:=`/`=`/op-assign/`++`/`--`, sends, `if`/`else if`/`else` with initializers, all `for` forms (3-clause, condition, infinite, `range`), `switch`/type-switch/`select`, `go`/`defer`, `break`/`continue` (incl. labeled jumps to an enclosing labeled `for`/`switch`/`select`), `goto`/labels, expression-switch `fallthrough`, `var`/`const` specs, receivers and parameters as entry defs — so all six shared data-flow analyses (reaching definitions, liveness, dead stores, use-def chains, available variables, available definitions) run on `.go` via `strata dataflow <file.go>` with `GO_CFG_ASSUMPTIONS` provenance
- **C frontend (Tier 1–3-lite):** `strata-frontends::c` parses C via tree-sitter — syntax tree, error recovery, comments, symbol declarations with source ranges (functions incl. pointer-returning declarators like `int *f(void)`, function-pointer declarators like `int (*fp)(int)` classified as variables, named struct/union/enum definitions, typedefs with kind inference (simple leaf typedefs record the aliased type in signatures), `#define` macros, enum constants, file-scope variables with declared type signatures; declarations inside `#if`/`#ifdef` chains count as file-scope), structured `imports()` for `#include` directives, and per-function `call_sites()` (identifier callees as `Callee::Path`, `a.b`/`a->b` selector callees as `Callee::Method`); exposed via `strata symbols <file.c|file.h>`; fixture at `tests/fixtures/c-sample/`; C `SemanticFile`s feed concept classification and semantic diff, and `c_project` adds Tier 3-lite project/call-graph resolution (`strata calls <file.c|file.h>`); `c::cfg` lowers C function bodies to CFGs so all six shared data-flow analyses run on `.c`/`.h` via `strata dataflow` with `C_CFG_ASSUMPTIONS` provenance. `#include_next` is not modeled; preprocessor conditionals are not evaluated during parsing but `c::preproc::variant_for` derives per-function `Variant`s from enclosing `#if`/`#ifdef`/`#ifndef`/`#elif`/`#else` regions for `strata dataflow` fact tagging (see the variant-dimension bullet); broader type information is not modeled
- **Canonical language semantic model:** `core::semantic_model` defines the semantic fabric's language semantic model — `SemanticFile` aggregates symbols, normalized `Import`s (module path, member names, relative-import level, wildcard, alias, range), call sites, comments, and derived `file_doc`/`symbol_docs`. All four frontends lower into it via `semantic_model()`; `frontends::model` re-exports the shared types (`Symbol`, `TextRange`, `Comment`, `Callee`, `CallSite`, `FunctionCalls`) and provides `range_of`. Rust `use` trees expand to single paths lowered as `from <prefix> import <last segment>`; `PyImport`/`GoImport` are replaced by the canonical `Import`. `strata concepts` builds `EntityProfile`s and `strata diff` builds snapshots exclusively from `SemanticFile` (diff now includes Go symbols). Decision: [`decisions/canonical-semantic-model.md`](decisions/canonical-semantic-model.md)
- **Variant dimension:** `core::variant` defines a canonical configuration variant — optional `platform`, `build_type`, `features` set, and named `versions` — with deterministic canonical-string encoding, `allows` constraint-satisfaction, and `agnostic()` (holds everywhere). `FactStore` stores facts tagged by variant (`insert_with_variant`; `variant` column with automatic migration for pre-existing stores), filters via `query_by_type_for_variant` (exact canonical match; legacy NULL rows match agnostic), supports `query_by_type_for_configuration` (constraint satisfaction via `Variant::allows`; legacy NULL rows treated as agnostic), validates/normalizes variants on `import_facts`, exposes `fact_types()` for discovery, and preserves variants losslessly through `export_facts`/`import_facts` and `strata export`/`strata import`. The `--variant <canonical-json>` flag on `strata versions`/`dataflow`/`calls`/`concepts` tags stored facts with a user-supplied variant; `core::cfgexpr` parses Rust/Cargo `cfg(...)` predicates, `Variant::merge` conjoins variants, and `strata dataflow <file.rs>` merges `--variant` with each function's `#[cfg]` gates (including enclosing items, `cfg_attr`-applied `cfg`s — the `cfg_attr` guard is not modeled — and inner `#![cfg]` attributes on enclosing modules/crate roots). `frontends::go::build` extracts `//go:build`/`// +build` constraints before the `package` clause and lowers them to variants (GOOS tags → `platform`, other tags → `features`, `||`/`!`/unparseable → opaque `go:build:` atoms; `//go:build` takes precedence), so `strata dataflow <file.go>` tags facts with the file-level build variant. `frontends::c::preproc` derives per-function variants from enclosing `#if`/`#ifdef`/`#ifndef`/`#elif`/`#else` regions (`defined(X)`/`#ifdef X` → bare macro atom, `#ifndef`/alternative branches → `c:if:not(...)` atoms, `&&` flattens, `||`/`!`/unsupported expressions → opaque `c:if:` atoms, literal `0` → `c:if:false`), so `strata dataflow <file.c|file.h>` tags facts per function. and Go filename-implied constraints (`_GOOS`/`_GOARCH`/`_test.go`) are conjoined via `frontends::go::build::filename_variant`. `CallEdge` carries a `variant` field: `strata calls` tags `call_edge` facts by merging each edge's endpoint constraints — Go merges caller/callee file build variants (conflicting endpoint constraints → `go:build:unsatisfiable` atom), Rust merges endpoint functions' `#[cfg]` variants via `rust::cfg::function_variant` + `RustFile::function_node` (`cfg:unsatisfiable` on conflict), and C merges endpoint functions' `c::preproc` variants via `CFile::function_node` + `CFile::variant_for` (`c:if:unsatisfiable` on conflict) — conjoined with the invocation `--variant` at storage time; Python edges remain agnostic. `concept_classification` facts are tagged per entity via `cli::concepts::entity_variants` (Go file build variants for file+function entities, Rust per-function `#[cfg]` plus file-level `#![cfg]` via `rust::cfg::file_variant`, C per-function `c::preproc` variants; Python entities agnostic), conjoined with `--variant` at storage. Python call-graph variants are resolved by decision: Python facts remain agnostically tagged (no conditional-compilation analog — [`decisions/python-variant-agnostic.md`](decisions/python-variant-agnostic.md)). Decisions: [`decisions/variant-dimension.md`](decisions/variant-dimension.md)
- **Per-project configuration (`strata.toml`):** `core::config` discovers the nearest `strata.toml` by upward search (stops at VCS root), parses schema v1 (`[scan] extra_excludes` gitignore-style patterns via the `ignore` crate, `[scan] include_generated`/`generated_dirs` generated-file tagging, `[analysis] default_variant`, `root` marker; unknown keys warn), and `scan_repository_opts` applies exclusions plus generated-file handling in `strata scan`, `concepts`, `query`, and `diff`. Files carrying `@generated`/`DO NOT EDIT`/`AUTOGENERATED` markers (first 8 KiB) or matching `generated_dirs` are tagged `FileEntry::generated` (surfaced as `EntityProfile::generated`) and excluded when `include_generated = false`; `strata scan` reports the generated count. `strata config <dir>` prints the discovered config; `analysis.default_variant` is the default fact-tagging variant when `--variant` is absent; `analysis.enabled` whitelists analysis engines (`versions`, `dataflow[.<analysis>]`, `callgraph`, `concepts`, `diff`, `build-model`) — disabled engines print a notice and skip; config path + content fingerprint are recorded in fact provenance across producers. A user-global `strata.toml` (`$STRATA_CONFIG`, `$XDG_CONFIG_HOME/strata/`, or `~/.config/strata/`) supplies `[analysis]` defaults beneath the project config. Config-driven scans also honor per-directory nested `strata.toml` files inside the tree (`ScanOptions::nested_configs`): nested `[scan] extra_excludes`/`generated_dirs` apply additively to their subtree, `include_generated` is nearest-explicit-wins, `[analysis]`/`root` are ignored with warnings, and malformed nested configs warn-and-skip into `Repository::warnings` (printed by `strata scan`). Decisions: [`decisions/per-project-config-file.md`](decisions/per-project-config-file.md), [`decisions/nested-strata-config.md`](decisions/nested-strata-config.md)
- **`strata symbols <file>`:** prints symbols for `.rs`, `.py`, `.go`, `.c`, and `.h` files
- **CI:** `.github/workflows/ci.yml` runs build, test, clippy (`-D warnings`), and fmt on PRs and pushes to `main`
- **Concept system (first increment):** `core::concepts` provides executable `ConceptDefinition`s (required/supporting/counterevidence predicates over `EntityProfile`s), explainable `Classification`s with match/candidate/rejected verdicts, a built-in `data-transformer` concept (v3, with `Calls`/`CalledBy` supporting evidence from resolved Rust, Python, and Go call-graph edges), and `query` for concept-to-code navigation (`EntityLocation` → `file:lines` + evidence chain); `strata concepts <dir> [--db <path>]` builds profiles from scan + canonical `SemanticFile`s + Makefile build model + Rust/Python/Go call graphs and persists `concept_classification` facts; `strata query <dir>` drills from a concept to source locations
- **Semantic diff:** `core::diff` compares `SemanticSnapshot`s (symbol signatures, build targets, generated artifacts, concept classifications) between two revisions; `strata diff <dir-a> <dir-b>` reports added/removed/modified entities, including a `project-config` domain when the discovered `strata.toml` changed (fingerprint plus canonical modeled fields); `Symbol.signature` (normalized params + return type) added to both frontends
- **Test suite (Phase 1 complete):** co-located unit tests in every module plus `cli/tests/integration.rs` end-to-end pipeline tests; `cli` split into lib (`strata_cli`) + thin binary for testability; CI runs `cargo test` on every PR

Everything not listed above remains proposed unless a partial increment is noted in the relevant architecture or roadmap document.

## What is proposed or only partially implemented

The technical blueprint proposes a comprehensive software-understanding platform with the following major components. Several now have partial implementations described above; the remainder is still proposed.

### Core platform (proposed)
- Rust-based orchestration, file and project models, durable identifiers
- Graph/query services, diagnostics, incremental analysis
- Shared infrastructure for language frontends and analysis engines

### Language frontends (proposed)
- Tiered frontend model (file recognition → syntax → local semantics → project semantics → deep analysis → ecosystem models)
- Native compiler integrations where semantic fidelity matters
- Tree-sitter or similar for broad syntax coverage
- C++ adapters where direct integration with C++ compiler infrastructure is practical

### Representations (proposed)
- Source model (files, tokens, syntax, comments, source ranges)
- Language semantic model (symbols, types, visibility, overloads, macros, generics)
- Control-flow model (blocks, branches, loops, returns, exceptions)
- Data-flow model (definitions, uses, transformations, provenance)
- Resource and effect model (state changes, resource lifetimes, I/O, effects)
- Build model (targets, options, generators, dependencies, configurations)
- Workflow model (cross-file, cross-language, cross-tool sequences)
- Concept model (roles, responsibilities, protocols, architecture)
- Historical model (changes to structure, facts, concepts over time)

### Storage and query (partially implemented, mostly proposed)
- Immutable, content-addressed artifacts for parser outputs
- Relational store for normalized entities, configurations, diagnostics (SQLite fact store exists; broader relational model proposed)
- Graph indexes for reachability and dependency traversal
- Columnar or analytics storage for aggregate metrics
- Search index for identifiers and symbol lookup
- Object store for large raw artifacts

### Analysis engines (partially implemented, mostly proposed)
- Control-flow and data-flow analysis (implemented for documented Rust/Python/Go CFG subsets)
- Abstract interpretation
- Context and path sensitivity
- Symbolic execution and constraint solving
- Model checking and protocol analysis
- Theorem proving for selected domains
- Statistical ranking
- Analysis orchestration with typed passes

### Higher-level concepts (partially implemented, mostly proposed)
- Executable concept definitions with evidence requirements (one built-in concept implemented)
- Explainable inference with supporting and counterevidence
- Multiple roles and contexts for entities
- Evolvable concept definitions with test suites

### Cross-language workflow modeling (proposed)
- Common boundary vocabulary (artifacts, interfaces, schemas, processes, etc.)
- Boundary transformation modeling
- External dependency models
- Uncertainty representation at boundaries

### Diagnostics and explanations (proposed)
- Structured diagnostic objects (not formatted strings)
- Evidence graphs with derivation chains
- Quantitative summaries
- Multiple presentation modes (CLI, editor, graph explorer, APIs)

### Tool interfaces (partially implemented, mostly proposed)
- CLI for indexing, analysis, baseline comparisons (implemented for the current command set)
- Language server and editor integration
- Graph and query explorer
- APIs and plugin SDK

### Reliability and security (proposed)
- Untrusted input handling
- Sandboxed plugins and optional execution
- Deterministic outputs
- Graceful failure handling

### Testing infrastructure (partially implemented, mostly proposed)
- Frontend test suites per language
- Analysis tests with positive/negative/ambiguous cases
- Differential testing against compilers
- Metamorphic tests
- Real-project corpus evaluation
- Concept definition test suites

## What is experimental

**None.** No experimental code exists yet.

## What is unknown

The following areas require investigation during implementation:

- Exact storage technology choices (relational vs. graph vs. hybrid)
- Specific compiler integrations to prioritize
- Performance characteristics of proposed architecture at scale
- Practicality of proposed incremental invalidation strategies
- Effectiveness of proposed concept inference algorithms
- Integration challenges with specific build systems
- Resource requirements for large repository analysis

## Known gaps

1. **Build-model coverage is a Makefile + Cargo.toml + CMakeLists.txt subset:** No other build systems yet; unsupported Make constructs (`include`, conditionals, pattern rules) are rejected; Cargo parsing resolves workspace inheritance one level deep (dependency sources/features/optional and `package.version`/`edition`/`rust-version`; dependency `package` renames are modeled (workspace-side renames propagate to inherited deps; member-side `package` on `workspace = true` deps is ignored per Cargo), and non-string inherited package fields remain unmodeled); `[patch.<registry>]` entries annotate matching registry deps by package name (version-req compatibility and unused-patch reporting unmodeled), and profile settings are parsed but not applied to the dep graph; CMake parsing does not evaluate configure-time conditionals or generator expressions and does not isolate directory scopes (`include()` resolution searches the including directory then `CMAKE_MODULE_PATH`; `list(APPEND)` is modeled for variables)
2. **Language frontends are early:** Rust, Python, and Go cover Tier 1–3-lite for the implemented resolution subsets and C covers Tier 1–2 (type information is mostly unmodeled beyond Go `var`/`const`/type-spec, C file-scope variable and simple typedef, Rust const/static/type-alias, and Python type-alias declared-type signatures, and build-variant-aware semantics for Rust/Go/C facts); all other languages remain unimplemented
3. **Fact store is minimal:** SQLite-based storage with basic fact types and queries; call-edge endpoint columns/indexes support caller/callee traversal, `delete_for_source` plus replace-on-rerun storage covers `dataflow`/`calls`/`versions` scopes, but broader graph indexes, content-addressed caching, schema evolution, concept-classification invalidation (needs a per-repository scope), and finer-grained invalidation remain
4. **Call graph coverage is syntax-directed:** Rust call graph resolves same-file functions, `use` imports, `crate::`/`self::`/`super::` paths, `Type::method`, `self.method`, `use ... as` function aliases, and crate-module `use m::*` globs (visibility unchecked); external crates, other receivers, module aliases, and macro invocations are unresolved. The Python call graph resolves project-local modules via `import`/`from`-imports (incl. relative imports and aliases), same-file functions, `self.`/`cls.` methods, `Class.method`, and `module.function` paths; stdlib/external modules, star imports, dynamic imports, class constructors, arbitrary receivers, and calls in class bodies are unresolved (the script's directory is treated as one module namespace — a `sys.path` approximation). The Go call graph resolves same-package functions, `pkg.F()` import bindings, and `Type.M()`/`pkg.Type.M()` method expressions; stdlib/external imports, variable method calls, dot/blank imports, function values, builtins, and conversions remain unresolved. Concept classification consumes resolved call edges from all three languages via `calls`/`called_by` profile fields, and the builtin uses both `Calls` and `CalledBy` predicates (v3)
5. **Data-flow analyses are narrow:** Reaching definitions, block-granularity may-liveness, dead-store detection, use-def chains, available variables (a must-analysis over the same block granularity), and available definitions (a must-analysis over definition sites) work on Rust, Python, Go, and C, each over a documented CFG subset (Rust: closure bodies analyzed as separate `<closure@LINE:COL>` graphs (captured variables are uses without definitions and not uses of the enclosing function; async blocks/closures and nested items unanalyzed), `?` edges; Python: lambda bodies analyzed as separate `<lambda@LINE:COL>` graphs (single-expression bodies contribute uses; `:=` targets inside lambdas bind the enclosing scope and are unmodeled), nested `def` bodies skipped — decorator expressions and `type`-alias RHS count as uses, `class` bodies contribute creation-time uses (the class name binds a local def; header arguments and top-level body statements are uses while body bindings become class attributes) — `try`/`except` approximated at block granularity (handlers reachable from every try-body block; `finally` runs on normal completion and on modeled `return`/`raise`/`break`/`continue` exits), comprehension targets not defs; Go: `func_literal` bodies analyzed as separate `<func_literal@LINE:COL>` graphs (captured variables are uses without definitions), type expressions unmodeled, `select`/type-switch approximations — expression-switch `fallthrough` is modeled); variable identity is by name only; liveness/dead-store results are block- and statement-granularity (no per-expression live sets); Rust enum-variant constructor calls, Python type annotations, and Go type expressions are counted as variable uses by the frontends where applicable; dead stores are reported only when dead on every path (may-liveness)
6. **Generated-artifact mappings are basic:** Range mappings are line-based heuristics; no support for more complex generators or runtime-verified mappings
7. **No release automation:** Research completed, implementation deferred until first release
8. **Concept system is minimal:** One built-in concept (`data-transformer` v3) evaluated over file and function entities; role evidence is name/doc keyword heuristics, Makefile stage mentions, and resolved call-graph edges (Rust, Python, and Go) via `calls`/`called_by` profile fields feeding `Calls`/`CalledBy` predicates (unresolved calls are not used by the builtin); definitions are in-code rather than versioned data files; no concept relationships, human confirmation, or discovery
9. **Semantic diff is entity-level:** Compares symbol signatures, build targets, generated artifacts, and concept classifications; function bodies, intra-file structure, and symbols from languages without a frontend are not modeled (Rust, Python, Go, and C symbols are extracted via the canonical semantic model)
10. **Audit coverage is still early:** One targeted scaling/architecture review exists (`docs/audits/2026-12-06-scaling-architecture-review.md`); no repository-baseline, release-readiness, or longitudinal audit has been performed

## Next priorities

The original Phase 1 vertical-slice sequence is complete. Current priorities are the Phase 2 increments in [`development/implementation-roadmap.md`](development/implementation-roadmap.md): deepen Rust/Python/Go semantics and add languages, expand data-flow and other analyses, improve storage/query capabilities, extend build-system coverage, and build out CLI/tooling and the semantic fabric.

See [`development/implementation-roadmap.md`](development/implementation-roadmap.md) for a detailed breakdown.

## Risks

- **Architectural complexity:** The proposed architecture is ambitious and may require simplification during implementation
- **Scope creep:** The breadth of proposed features (many languages, many analysis engines) could delay reaching a usable vertical slice
- **Technology lock-in:** Early choices (e.g., specific storage backend) may be difficult to change later
- **Performance unknowns:** The performance characteristics of the proposed multi-representation approach are untested
- **Maintainability:** The complexity of maintaining multiple language frontends and analysis engines at production quality

## Evidence basis

This status document is based on direct inspection of the Cargo workspace, CLI, core/frontend modules, fixtures, CI configuration, and documentation on 2026-12-07.

## Last updated

2026-12-07
