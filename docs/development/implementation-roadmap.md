# Implementation Roadmap

This document is the living implementation roadmap. Item statuses below record the current implementation state; unmarked future phases remain proposed.

## Overview

The technical blueprint recommends starting with a complete vertical slice through one complex project. This roadmap breaks that down into concrete steps.

## Phase 0: Foundation

### 0.1 Project setup
- Choose language-specific build tools (Cargo for Rust, etc.)
- Set up directory structure
- Configure version control (git)
- Set up .gitignore
- Create GitHub templates (issues, PRs)
- Configure branching strategy

**Deliverables:**
- Buildable project skeleton
- Git repository initialized
- .gitignore file
- GitHub templates in place
- Branching strategy documented

**Status:** Complete — Cargo workspace (`core/`, `frontends/`, `cli/`) builds and tests run in CI

### 0.2 CI/CD foundation
- Set up basic CI (GitHub Actions)
- Configure Rust toolchain installation
- Configure build caching
- Set up build, test, clippy, and fmt checks
- Scope triggers to conserve Actions minutes: run on `pull_request` and pushes
  to `main` only (not every branch push), add a `concurrency` group with
  `cancel-in-progress`, and `paths-ignore` docs-only changes
- Configure branch protection rules

**Deliverables:**
- CI pipeline running on commits
- All quality checks in place
- Branch protection configured

**Status:** Mostly complete — `.github/workflows/ci.yml` runs build, test, clippy, and fmt on PRs and pushes to `main` with docs-only changes ignored. Remaining: branch protection rules are a GitHub repository-settings task, not code.

### 0.3 Documentation foundation
- Create core documentation (already done in this kickoff)
- Establish decision record format
- Create audit templates
- Set up documentation update triggers

**Deliverables:**
- Documentation structure in place
- Decision record template defined
- Audit templates defined

**Status:** Complete

## Phase 1: Vertical slice through one complex project

Choose a sample project that has:
- At least two programming languages
- A build system with configuration
- Generated code or schemas
- A nontrivial workflow spanning components

### 1.1 Repository and build discovery
- Implement repository scanning (file discovery, language detection)
- Implement build system parsing for the sample project's build system
- Represent build targets and dependencies
- Support at least one configuration variant

**Deliverables:**
- Can scan a repository and identify files by language
- Can parse the sample project's build system
- Build model with targets and dependencies
- Support for at least one configuration variant

**Status:** Complete for the fixture's Makefile — `core::build` parses a documented Makefile subset (variables, targets, recipes, `.PHONY`, `$(VAR)` expansion, `include`/`-include`/`sinclude` followed as textual inclusion with a recursion guard, and `ifeq`/`ifneq`/`ifdef`/`ifndef` conditionals selecting arms at parse time) into a `BuildModel` with configuration-variant overrides (`make PROFILE=debug` equivalent via `--set`). Other build systems are deferred to Phase 2.4.

### 1.2 First language frontend (Tier 2–3)
- Choose a language (e.g., Rust or Go)
- Implement Tier 1: Syntax parsing (using Tree-sitter or similar)
- Implement Tier 2: Local semantics (symbol resolution within module)
- Implement Tier 3: Project semantics (cross-file resolution, basic types)
- Map to the source model and semantic model representations

**Deliverables:**
- Language frontend at Tier 3 for the chosen language
- Test suite with positive, negative, and ambiguous cases
- Integration with the build model

**Status:** Complete for the Phase 1 increment — Rust frontend implements Tier 1 (tree-sitter parse, comments, error recovery), Tier 2 (symbol declarations, imports, impl self-types), and Tier 3-lite (`RustProject`: crate module tree from `mod` declarations, `use`-path resolution to files/symbols, unresolved-module tracking for generated code). Full type-aware Tier 3 remains Phase 2 work.

### 1.3 Second language frontend (Tier 1–2)
- Choose a different language (e.g., Python or JavaScript)
- Implement Tier 1: Syntax parsing
- Implement Tier 2: Local semantics
- No need for full Tier 3 yet; partial semantics is acceptable

**Deliverables:**
- Language frontend at Tier 2 for the second language
- Test suite
- Integration with the build model

**Status:** Complete for the Phase 1 increment — Python frontend (`strata-frontends::python`) now also has Tier 3-lite project/call-graph resolution and CFG lowering; build-model integration is consumed by `strata concepts`/`diff`, while deeper type semantics remain.

### 1.4 Source and generated-artifact mappings
- Track which files are source vs. generated
- For generated files, record:
  - Generator identity and version
  - Inputs to generation
  - Configuration affecting generation
  - Mappings from generated ranges back to inputs

**Deliverables:**
- Can distinguish source from generated files
- Tracks generation metadata for the sample project
- Mappings from generated to source where possible

**Status:** Complete — `core::build` detects generated files from output redirection patterns in recipes, tracks generator (e.g., `sed`), inputs, configuration variables, and line-based range mappings. Exposed via `strata generated <makefile>`. Mappings are heuristic-based (line-to-line for simple generators); more sophisticated mappings deferred to Phase 2.

### 1.5 Typed fact store with provenance
- Design the fact schema (entities, relationships, provenance)
- Implement storage layer (start with SQLite or similar for simplicity)
- Implement fact insertion and query
- Attach provenance to every fact (source, frontend, configuration, assumptions)

**Deliverables:**
- Working fact store
- Schema for core entities and relationships
- Provenance tracking
- Basic query API

**Status:** Complete — `core::fact_store` provides SQLite-backed storage with a minimal schema (files, symbols, build targets, generated artifacts), provenance tracking (source, producer, configuration, assumptions), and basic insertion/query APIs. Schema evolution, graph indexes, and incremental invalidation are deferred to Phase 2.

### 1.6 Call/dependency graph
- Extract call relationships from the first language frontend
- Extract dependency relationships from the build model
- Build a graph representation
- Implement basic graph traversal queries

**Deliverables:**
- Call graph for the sample project
- Dependency graph for the sample project
- Graph traversal queries (e.g., "find all callers of this function")

**Status:** Complete — `core::graph` provides directed graph representation with traversal queries (neighbors, reachability, shortest path).

- Dependency graph extraction from the build model is implemented.
- The Rust call graph is implemented (Phase 2 increment): `rust::RustFile::call_sites` extracts call expressions per function, and `frontends::callgraph` (`RustProject::call_graph`) resolves them against the crate module tree and `use` imports into `CallGraph`/`CallEdge` values (resolved and unresolved sites).
- Exposed via `strata calls <crate-root.rs> [--db <path>] [--callers-of NAME]`; edges persist as `call_edge` facts.
- Limitations: resolution is syntax-directed (same-file functions, `use` imports, `crate::`/`self::`/`super::` paths, `Type::method`, `self.method`, `use ... as` function aliases, and crate-module `use m::*` globs (visibility unchecked; added post-completion); external crates, other receivers, module aliases, and macro invocations are recorded as unresolved.
- Python call graphs and call-graph evidence in concept classification were added in later Phase 2 increments.

### 1.7 Data-flow analysis (one)
- Implement a simple data-flow analysis (e.g., reaching definitions)
- Apply it to the sample project
- Represent results in the fact store with provenance

**Deliverables:**
- One working data-flow analysis
- Results stored with provenance
- Test suite

**Status:** Complete — `core::dataflow` provides a language-agnostic per-function CFG (`FunctionGraph`) and a reaching-definitions engine.

- `frontends::rust::cfg` lowers Rust `function_item`s (free functions and `impl` methods) to CFGs, supporting `let`/destructuring, assignments, `if`/`else if`/`else`, `if let`/`while let`, `match` with guards, `for`/`while`/`loop`, `break`/`continue`, and `return`; documented limitations are exposed as `CFG_ASSUMPTIONS` and attached to fact provenance.
- Results are stored via `Fact::ReachingDefinition` (fact type `reaching_definition`) and exposed through `strata dataflow <file.rs> [--db <path>]`.
- Variable identity is by name only; liveness, dead stores, use-def chains, and Python/Go CFGs were added in later Phase 2 increments.

### 1.8 Workflow-level concept definition
- Define a simple concept (e.g., "request handler" or "data transformer")
- Write executable rules for the concept
- Apply it to the sample project
- Show evidence for each classification

**Deliverables:**
- One concept definition with executable rules
- Classification results for the sample project
- Evidence explanation for each classification
- Test suite for the concept

**Status:** Complete — `core::concepts` provides `ConceptDefinition` (applies-to kinds, required/supporting/counterevidence predicates, `min_supporting` threshold), `Predicate` evaluation over language-agnostic `EntityProfile`s, and `Verdict` (match/candidate/rejected) with full evidence reporting (matched, absent, and counterevidence).

- The built-in `data-transformer` concept is applied by `strata concepts <dir> [--db <path>]`, which builds profiles from the scanner, Rust/Python/Go frontends, canonical semantic models, and Makefile build model (build-stage evidence via recipe mentions + dependency-graph closures).
- Classifications persist as `concept_classification` facts.
- On the fixture: `transform_record`, `lib.rs`, `report.py`, and `report.py::main` match; `format_name`/`format.rs` are candidates; glue and data files are rejected.
- Limitations: role signals are name/doc keywords plus Makefile stage mentions and resolved call-graph edges from Rust, Python, and Go (`Calls`/`CalledBy` supporting predicates, `calls`/`called_by` profile fields), stage evidence covers Makefile mentions only, function entities are file+function kinds only, and concept definitions are in-code rather than versioned data files.

### 1.9 Query from concept to code
- Implement a query that starts from a concept and drills down to supporting code
- Show the evidence chain
- Allow navigation from concept to symbols to source

**Deliverables:**
- Query interface for concept-to-code navigation
- Evidence visualization
- Test cases

**Status:** Complete — `EntityProfile`s now carry `EntityLocation`s (file + optional source range), and `core::concepts::query` joins classifications with locations under a `QueryFilter` (concept, verdict, entity kind).

- `strata query <dir> [--concept NAME] [--verdict V] [--kind K] [--show-source]` prints each hit as concept → verdict → `file:lines` with the matched evidence chain and an optional capped source excerpt.
- On the fixture, `--concept data-transformer --verdict match --kind function` navigates to `app/src/lib.rs:9-17` (`transform_record`) and `scripts/report.py:8-17` (`main`).
- Symbol-level (intra-file) navigation and persisted query results are deferred.

### 1.10 Version-to-version semantic comparison
- Implement semantic diff between two revisions
- Compare the sample project at two revisions
- Show what changed at the semantic level (not just text diff)

**Deliverables:**
- Semantic diff capability
- Comparison of sample project at two revisions
- Test cases

**Status:** Complete — `Symbol` now carries a whitespace-normalized `signature` (parameters + return type for supported function symbols), and `core::diff` provides `SemanticSnapshot` (symbols, build targets with expanded prerequisites/recipes, generated artifacts, concept classifications) plus `diff_snapshots` reporting added/removed/modified entities.

- `strata diff <dir-a> <dir-b>` prints entity-level changes.
- The pinned second revision `tests/fixtures/vertical-slice-r2/` demonstrates the capability: added `transform_records`/`summarize` symbols and their classifications, modified `format_name`/`main` signatures, and modified `transform`/`report` target recipes — with no text-diff noise.
- Body-only changes are detected via `SymbolRecord::body_fingerprint` — an FNV-1a hash of each symbol's declaration span with comments masked and whitespace collapsed, computed by `cli::diff` from the parsed `SemanticFile` (so comment- and formatting-only edits stay invisible; a fingerprint difference is reported as `body changed` only when signature/detail are unchanged).
- Remaining limitations: symbol identity is `(file, kind, name)`, and fingerprints require readable source at snapshot time.

### 1.11 Test suite
- Create positive examples (cases that should work)
- Create negative examples (cases that should fail appropriately)
- Create ambiguous examples (cases where uncertainty is expected)
- Cover all components implemented in this phase

**Deliverables:**
- Comprehensive test suite
- CI integration
- Test coverage report

**Status:** Complete — every module has co-located unit tests covering positive/negative/ambiguous cases (concept verdicts explicitly exercise match/candidate/rejected; frontends cover error recovery; fact store covers round-trips; diff covers add/remove/modify).

- `cli` is now a lib+bin split and `cli/tests/integration.rs` exercises the full Phase 1 pipeline end-to-end against the fixture.
- CI already runs `cargo test` on PRs and pushes to `main`.
- Coverage reporting is documented in `docs/development/testing.md` ("Current state") but no coverage tool is wired into CI yet — deferred to conserve Actions minutes; `cargo llvm-cov` is the intended reporter.
- Differential/metamorphic/corpus testing remains Phase 2+ scope.

## Phase 2: Expand and generalize

After the vertical slice works for one project:

### 2.1 Additional language frontends
- Add frontends for more languages
- Improve semantic depth for existing frontends
- Implement Tier 4+ for selected languages
- Close documented frontend gaps: type information, `#[cfg]`/target-conditional awareness, and variable identity beyond names

**Status:** Mostly complete (verified 2026-12-19) — eight frontends (Rust, Python, Go, Java, C, C++, JS, TS) implement Tier 1–3-lite: tree-sitter parsing with error recovery, `semantic_model()` lowering into the canonical `SemanticFile` (symbols, imports, call sites, comments, docs — see 2.7), per-language project loaders (`RustProject`, `PythonProject`, `GoProject`, `JavaProject`, `CProject`, `CppProject`, `ModuleProject` for JS/TS) with module/import resolution, project call graphs exposed via `strata calls`, and per-language CFG lowering (`<lang>/cfg.rs`) consumed by `strata dataflow`. Type-aware Tier 3 (full cross-file type semantics) remains open.

- Resolved Python call edges now feed concept-classification `calls`/`called_by` profile evidence alongside Rust, and the builtin `data-transformer` concept (v3) uses both `Calls` and `CalledBy` predicates.
- Shared `Callee`/`CallSite`/`FunctionCalls` types moved to `model.rs`.
- `python::cfg` now lowers Python function bodies to CFGs, so the shared data-flow analyses (reaching definitions, liveness, dead stores) run on Python via `strata dataflow <file.py>`.
- A Go frontend (`frontends::go`, tree-sitter-go) now implements Tier 1–2 — package/function/method/type/const/var symbols with signatures, comments, structured imports (single, grouped, aliased, dot, blank), and per-function call sites (selector calls recorded as `Callee::Method`, func-literal calls attributed to the enclosing function) — exposed via `strata symbols <file.go>`; fixture at `tests/fixtures/go-sample/`.
- `go_project::GoProject` provides Tier 3-lite project resolution: nearest-`go.mod` module mapping, transitive import following, and a call graph resolving same-package functions, `pkg.F()` via import bindings, and `Type.M()`/`pkg.Type.M()` method expressions — exposed via `strata calls <file.go>` (`call_edge` facts, `go-call-graph` producer).
- Go symbols, doc comments, entry-point detection, and resolved call edges feed concept-classification evidence alongside Rust and Python.
- `go::cfg` lowers Go function/method bodies to CFGs (assignments/`:=`/op-assign/`++`/`--`, sends, `if`/`else if`/`else` with initializers, all `for` forms incl. `range`, `switch`/`type switch`/`select`, `go`/`defer`, `break`/`continue`, `var`/`const` specs), so all four shared data-flow analyses run on `.go` via `strata dataflow <file.go>`.
- A C frontend (`frontends::c`, tree-sitter-c) now implements Tier 1–2 — function/prototype symbols (including pointer-returning declarators like `int *f(void)`; function-pointer declarators like `int (*fp)(int)` classify as variables), struct/union/enum tags, typedefs with kind inference, `#define` macros, enum constants, file-scope variables (declarations inside `#if`/`#ifdef` chains count as file-scope), `#include` imports, comments, and per-function call sites (identifier callees as `Callee::Path`, `a.b`/`a->b` selectors as `Callee::Method`) — exposed via `strata symbols <file.c|file.h>`; fixture at `tests/fixtures/c-sample/`.
- C `SemanticFile`s feed concept classification and semantic diff (`main`-function entry-point detection included).
- `#include_next` and preprocessor conditionals are not modeled.
- `c_project::CProject` now provides Tier 3-lite project resolution: the entry directory's `.c` files form a link cluster, quoted `#include`s resolve transitively (including-file dir, ancestors, ancestor `include`/`includes` dirs; angle includes never resolve), and a call graph resolves bare calls to same-file or uniquely-declared definitions preferring the caller's include closure (ambiguous names, receiver calls, and function pointers stay unresolved) — exposed via `strata calls <file.c|file.h>` (`call_edge` facts, `c-call-graph` producer) with C call edges feeding concept-classification evidence.
- `c::cfg` lowers C `function_definition` bodies to CFGs (declarations, assignments/op-assigns/`++`/`--`, `if`/`for`/`while`/`do`/`switch` with modeled fallthrough, `break`/`continue`, `return`, unconditional preprocessor-conditional descent), so all five shared data-flow analyses run on `.c`/`.h` via `strata dataflow` with `C_CFG_ASSUMPTIONS` provenance.
- `frontends::go::build` now extracts Go `//go:build`/`// +build` constraints before the `package` clause and lowers them to `Variant`s (GOOS tags → `platform`; GOARCH/`unix`/`go1.N`/custom tags → `features`; `&&` conjoins, `||`/`!`/unparseable → opaque `go:build:` atoms; `//go:build` takes precedence over `// +build`), so `strata dataflow <file.go>` tags facts with the file-level build variant via `go::cfg::function_graphs_with_variants`.
- Filename-implied constraints (`foo_linux.go`, `foo_amd64.go`, `foo_linux_amd64.go`, `_test.go` → `go:test` feature) are conjoined via `go::build::filename_variant`.
- `frontends::c::preproc` derives per-function `Variant`s from enclosing `#if`/`#ifdef`/`#ifndef`/`#elif`/`#else` regions (`defined(X)`/`#ifdef X` → bare macro atom; `#ifndef` and `#else`/`#elif` alternatives → `c:if:not(...)` atoms with double-negation simplification; `&&` flattens; `||`/`!`/unsupported expressions → opaque `c:if:any/not/unparsed` atoms; literal `0` → `c:if:false`; bare `#if` identifiers approximated as `defined`), so `strata dataflow <file.c|file.h>` tags facts per function via `c::cfg::function_graphs_with_variants`.
- `CallEdge` now carries a `variant` field: `strata calls` tags `call_edge` facts per language — Go edges merge caller/callee file build variants (filename constraints included; conflicting endpoint constraints → `go:build:unsatisfiable` atom), Rust edges merge endpoint functions' `#[cfg]` variants via `rust::cfg::function_variant` + `RustFile::function_node` range lookup (conflicts → `cfg:unsatisfiable`), and C edges merge endpoint functions' `c::preproc` variants via `CFile::function_node` + `CFile::variant_for` (conflicts → `c:if:unsatisfiable`); Python edges remain agnostic, and each edge's variant is conjoined with the invocation `--variant` at storage time.
- `concept_classification` facts are likewise tagged: `cli::concepts::entity_variants` derives per-entity variants (Go file `//go:build`/filename variant for file+function entities, Rust per-function `#[cfg]` via `rust::cfg::function_variant` plus file-level `#![cfg]` via `rust::cfg::file_variant`, C per-function `c::preproc` variants; Python and Rust/C file entities agnostic) which `store_classifications` conjoins with `--variant`, skipping conflicts.
- A JavaScript frontend (`frontends::js`, tree-sitter-javascript) now implements Tier 1–2 — function/arrow/`method_definition` symbols, ESM `import`/`export` (incl. `export ... from` re-exports and namespace/default bindings), `require()` bindings (`module.exports`/`exports.x` and dynamic `import()` unmodeled), comments, and per-function call sites — exposed via `strata symbols <file.js>`; fixture at `tests/fixtures/js-sample/`.
- `js_project::JsProject` provides Tier 3-lite project resolution: the entry directory's `.js`/`.jsx`/`.mjs`/`.cjs` files (dot-dirs and `node_modules` skipped) form the project, ESM named/namespace/default and `require` imports resolve to same-project exports, and a call graph resolves identifier and member callees — exposed via `strata calls <file.js>` (`call_edge` facts, `js-call-graph` producer) with JavaScript call edges feeding concept-classification evidence.
- `js::cfg` lowers function declarations/expressions, arrow functions, and methods to CFGs (`const`/`let`/`var`/`using` declarators and destructuring, assignments/op-assigns/`++`/`--`, `if`/`else`, all `for` forms, `while`/`do`, `switch` with fallthrough, `try`/`catch`/`finally`, labeled `break`/`continue`, `return`/`throw`; nested function-likes as separate graphs; `class` binds only its name; ternary bindings with identifier targets (`x = c ? a : b` assignments and `let`/`const`/`var`/`using` declarators, parenthesized/TS-wrapped unwrapped) lower to real branches with per-arm `DefValue`s; `&&`/`||`/`??`/ternaries in other positions short-circuit unmodeled and `await`/`yield` unmodeled — see `JS_CFG_ASSUMPTIONS`), so all sixteen shared data-flow analyses run on `.js`/`.jsx`/`.mjs`/`.cjs` via `strata dataflow`.
- A TypeScript frontend (`frontends::ts`, tree-sitter-typescript) now implements Tier 1–2 over `.ts`/`.tsx`/`.mts`/`.cts` — the same symbol/import/export/call-site surface as the JavaScript frontend plus TS-specific declarations (interfaces, enums, type aliases, namespaces) and expression-wrapper unwrapping (`x!`, `x as T`, `satisfies`, `f<T>` instantiation); `import type`/`export type` produce no call bindings — exposed via `strata symbols`; fixture at `tests/fixtures/ts-sample/`.
- `js_project` is generalized to `ModuleProject<F: ModuleFile>` shared by `JsProject` and `TsProject`: TypeScript projects get the same Tier 3-lite resolution (relative-specifier module map, ESM/`require` bindings, `.js`-specifier → `.ts` file fallback, call graph) via `strata calls <file.ts>` (`call_edge` facts, `ts-call-graph` producer) with TypeScript call edges feeding concept-classification evidence.
- `ts::cfg` lowers TypeScript/TSX function-likes to CFGs via the shared `js::cfg` lowering (`graphs_for`/`CfgBuilder` extended for `required_parameter`/`optional_parameter` typed params with defaults, `as`/`satisfies`/non-null/assertion/instantiation expression unwrapping, erased type positions, `abstract class`, and `interface`/`type`/`enum`/`namespace`/`declare` declarations binding names only; `for`-init declarations now lower via `gen_declaration` for both languages), so all data-flow analyses run on `.ts`/`.tsx`/`.mts`/`.cts` via `strata dataflow` with `TS_CFG_ASSUMPTIONS` provenance.
- A C++ frontend (`frontends::cpp`, tree-sitter-cpp) now implements Tier 1–2 over `.cpp`/`.cc`/`.cxx`/`.hpp`/`.hh`/`.hxx` per [`decisions/next-frontend-depth.md`](../decisions/next-frontend-depth.md): `function_definition`/prototype `declaration` symbols (incl. `qualified_identifier` names like `Widget::compute`, `destructor_name`s, `operator_name`s, and pointer/reference declarators with function-pointer declarators classified as variables), named `class`/`struct`/`union`/`enum` specifiers with bodies, `typedef`/`alias_declaration` type aliases, `namespace` definitions and aliases, `using`/`using namespace` declarations, `#define` macros, file/namespace-scope variables, and class member declarations (`field_declaration`s — methods, fields, static members) — with `Symbol::container` carrying `::`-joined namespace/type scopes plus out-of-line qualified-declarator scopes; `#include` imports, comments, per-function call sites (`qualified_identifier`/`template_function` callees as paths, `field_expression` as methods; `new`/`delete` and operator syntax unmodeled), `semantic_model`, `#include_next` unsupported-construct diagnostics, and `c::preproc`-derived per-function `Variant`s shared with the C frontend — exposed via `strata symbols` and consumed by `strata entities`/`concepts`/`diff`/`query`; fixture at `tests/fixtures/cpp-sample/`.
- `cpp::cfg` lowers C++ `function_definition` bodies to CFGs through the shared `c::cfg::build_function_inner` builder (extended for the C++-only node kinds — `for_range_loop`, `try_statement`/`catch_clause`, `throw_statement`, `co_return_statement`, `condition_clause` conditions, constructor `field_initializer_list`s, and `structured_binding_declarator`s — all inert for C inputs) with C++ declarator-name resolution (`qualified_identifier`, `operator_name`, `destructor_name`) and `c::preproc`-derived per-function `Variant`s via `cpp::cfg::function_graphs_with_variants`, so all shared data-flow analyses run on `.cpp`/`.cc`/`.cxx`/`.hpp`/`.hh`/`.hxx` via `strata dataflow` with `CPP_CFG_ASSUMPTIONS` provenance; `try`/`catch` models exception edges at block granularity (every try-body block reaches each catch entry, catch types unmatched, `throw` kills the fallthrough path), `if`/`while`/`for`/`switch` init statements lower before the condition and condition declarations bind their names, and lambdas lower to separate `<lambda@LINE:COL>` graphs whose free variables and capture-specifier reads are uses of the enclosing function (parameter default arguments unmodeled) per the assumptions list.
- `cpp_project::CppProject` now provides Tier 3-lite project resolution mirroring `c_project`: the entry directory's `.cpp`/`.cc`/`.cxx` files form a link cluster, quoted `#include`s resolve transitively via the shared `c_project::resolve_include`, and the call graph resolves qualified callees (`ns::f`, `Widget::compute`, template-stripped `f<T>`) by exact `::`-joined qualified name plus bare callees by leaf name restricted to visible scopes (global or caller-container prefixes, approximating unqualified lookup without using-directives/ADL), preferring same-file definitions then include-closure declarations — exposed via `strata calls <file.cpp|file.cc|file.cxx|file.hpp|file.hh|file.hxx>` (`call_edge` facts, `cpp-call-graph` producer) with C++ call edges feeding concept-classification evidence.
- Compile-command-driven preprocessor variants: `strata dataflow`, `strata calls`, `strata entities` fact tagging, and concept-classification entity variants on `.c`/`.h`/`.cpp`/`.cc`/`.cxx`/`.hpp`/`.hh`/`.hxx` discover each file's `compile_commands.json` entry via `compile_commands::find_for_file`/`CompileCommandResolver` (bounded ancestor walk probing `compile_commands.json`/`build/compile_commands.json`, stopping at `.git` roots; first matching entry wins) and evaluate `#if`/`#ifdef`/`#ifndef`/`#elif`/`#else` conditions against its `-D`/`-U` defines — dataflow through `c::preproc::variant_for_source_with_defines` (`CFile`/`CppFile::variant_for_with_defines`, `c::cfg`/`cpp::cfg::function_graphs_with_defines`), calls through `CProject`/`CppProject::call_graph_with_defines`, entities through per-declaration `symbol`/`import` fact variants (`CFile`/`CppFile::node_for_range`), and concept entity variants through `cli::concepts::entity_variants` — so defined macros satisfy `#ifdef`/`defined()` atoms, `#ifndef`/excluded branches become `c:if:false`, unknown macros keep their atoms, and both content-cache keys cover the define set / database contents with the database path recorded in fact provenance. C/C++ quoted-`#include` resolution in `CProject`/`CppProject` also searches the including file's `CompileEntry::include_directories()` (`-I`/`-isystem`/`-iquote`) after the including-file directory and before the ancestor/`include` heuristics ([`decisions/compile-command-variants.md`](../decisions/compile-command-variants.md)).
- `strata entities` fact variants now cover all conditional-compilation frontends: C/C++ per-declaration `c::preproc` variants (compile-command defines applied), Go file-level `//go:build`/filename variants via `GoFile::build_variant`, and Rust `#[cfg]`/`#![cfg]` variants via `rust::cfg::function_variant`/`file_variant` + `RustFile::node_for_range` — the `semantic_entity` file anchor carries file-level gates (Go build variant, Rust `#![cfg]`), `symbol`/`import` facts carry per-declaration variants, all conjoined with the invocation `--variant` (conflicting constraints skip the file's facts); JavaScript/TypeScript/Python entity facts remain agnostic.
- A Java frontend (`frontends::java`, tree-sitter-java) now implements Tier 1–2 over `.java` per [`decisions/next-frontend-depth.md`](../decisions/next-frontend-depth.md): class/interface/enum/record/annotation-type symbols with `::`-joined `Symbol::container` scopes (nested types, methods, initializers), method/constructor signatures, field/enum-constant/annotation-element declarations, `package` + single-type/static-import and on-demand import detail (`Import` static-import flag + `JavaFile::detailed_imports`), comments, per-function call sites (`object.method()` recorded as `Callee::Method`, `new T()` creation callees preserving qualified type text, `super`/`this`/bare paths), `semantic_model`, and parse-error diagnostics — exposed via `strata symbols` and consumed by `strata entities`/`concepts`/`diff`/`query`; fixture at `tests/fixtures/java-sample/`.
- `java_project::JavaProject` provides Tier 3-lite project resolution: source roots discovered from `package` declarations across the entry directory, a package/type index (incl. static-import detail for member lookup), syntax-directed resolution of qualified `new a.b.C()` callees, same-package and imported-type methods, and static imports — exposed via `strata calls <file.java>` (`call_edge` facts, `java-call-graph` producer, `JAVA_CALL_GRAPH_ASSUMPTIONS` provenance) with Java call edges feeding concept-classification evidence; implicit default constructors and unresolved receiver types stay unresolved.
- `java::cfg` lowers Java method/constructor bodies to CFGs (local-variable and formal-parameter defs/uses, field accesses via receiver paths, `if`/`else`, `for`/`for-each`/`while`/`do`, `switch` expressions and statements with `yield`, `try`/`catch`/`finally`/`try-with-resources`, `throw`/`return`, ternary and `&&`/`||` conditions, synchronized blocks, lambdas as separate graphs) so all shared data-flow analyses run on `.java` via `strata dataflow` with `JAVA_CFG_ASSUMPTIONS` provenance; generics erasure, checked-exception edges, and inner-class `this` capture remain approximations.
- Type-aware resolution and Tier 4+ for all languages remain.

### 2.2 More analysis engines
- Add additional data-flow analyses
- Implement abstract interpretation
- Add context sensitivity options
- Close the documented CFG-lowering subset gaps and refine liveness/dead-store granularity below block level. Current subset state:
  - Rust: `?` edges now split to a shared per-graph dead-end exit block (incl. `return`/`break`/`continue` operands — for `break`/`continue` only the success continuation reaches the loop target) — `?` inside macro token trees detected as unparsed `?` tokens and splits like `try_expression` (attribute `?` syntax skipped); closures lower to separate `<closure@LINE:COL>` graphs and `async` blocks to `<async@LINE:COL>` graphs (async closures share `closure_expression` and lower to `<closure@LINE:COL>` graphs; nested items lower to their own graphs and bind only their names in the enclosing scope; `use` declarations bind imported names — leaf/`as`-alias/`self` items, wildcards bind nothing); control-flow expressions in value position lower to branches for `if`/`match`/`for`/`while`/`loop`/`block` nodes (incl. parenthesized forms; `block` bindings ignore scoping) at `let` initializers, assignment RHS, `return`/`break`/`continue` operands, `for` iterables, `match` scrutinees, `if`/`while` conditions, and match-arm guards (control-flow guards lower to branches; `let`/`let-chain` guards bind patterns) — single simple `let`/assignment targets distribute to each value-producing leaf with that arm's `DefValue` summary (`loop`/`while`/`for` values stay `Top` at the join) — nested inside other expressions (call args, binary operands, literals) or `?`-wrapped they stay straight-line uses
  - Python: lambdas lower to separate `<lambda@LINE:COL>` graphs (single-expression bodies; `:=` targets bind in the lambda's own scope), nested `def` bodies lower to their own graphs (skipped within the enclosing CFG; def/class names bind definitions; decorators, parameter defaults, and annotations count as uses), `class` bodies contribute creation-time uses at block-statement granularity (the class name binds a local def; header arguments and top-level body statements are uses while body bindings become class attributes — compound statements inside class bodies contribute syntactic uses that may over-count binding positions), `try` exceptions modeled at block granularity (handlers reachable from every try-body block), comprehension targets, conditional expressions in simple assignment RHS (`x = a if c else b` lowers to real branches — condition evaluated once up front with a `BranchGuard`, each arm binds the target with its own `DefValue` summary, `x = 1 if c else 2` gives `x ∈ [1,2]` under interval analysis; nested conditionals, other value positions, and non-identifier/augmented targets stay flat per `python::cfg` docs)
  - Go: `func_literal` bodies lower to separate `<func_literal@LINE:COL>` graphs (captured variables are uses without definitions), type expressions, `select`/type-switch approximations and type-switch alias conflation, and other items per `go::cfg` docs
  - C: `&&`/`||`/`!`/`?:` and top-level comma sequencing get real control flow in both condition and value positions (assignment RHS, initializers, `return`, expression statements, `switch` discriminant; nested inside other expressions they stay flat — nested assignments/updates bind definitions, ordering flattened per statement except comma operands and short-circuit operands), single identifier targets of structured value expressions bind per value leaf (`x = c ? 1 : 2`/`int x = c ? 1 : 2` define `x` per ternary arm with per-arm `DefValue`s; comma right operands and nested ternaries recurse; `&&`/`||`/`!` operands, GNU statement expressions, and non-identifier targets keep a whole-node `Top` fallback), GNU `case lo ... hi` range tails count as label uses, GNU statement expressions `({ ... })` in value position lower inner statements in order (bindings ignore the block scope), array bound expressions (incl. VLA bounds) count as uses, and other items per `c::cfg` docs

**Status:** Started — `core::dataflow` now provides twenty-six analyses over the CFG subset (count verified 2026-12-19 against `ANALYSES`; the list below is the original slice, later additions include the null/result/option error families, `interprocedural-summaries`, `effect-analysis`, `uninitialized-uses`, `induction-bounds`, `induction-exit`, `trip-count`, and `error-path` — see `core::dataflow::ANALYSES` for the canonical list):

- reaching definitions
- may-liveness (block granularity plus per-statement live sets within each block via `BlockLiveness::stmts`, persisted as `stmts` on `liveness` facts)
- dead-store detection (`dead_stores`, derived from liveness; reports only stores dead on every path)
- use-def chains (`use_def_chains`, the def→uses inversion of reaching definitions; defs reaching no use are omitted)
- available variables (`available_variables`, a forward must-analysis reporting per-block sets of variables defined on every path — the variable-granularity form of available expressions)
- available definitions (`available_definitions`, a forward must-analysis over definition sites reporting per-block sets of definitions reaching entry/exit on every path — the must-counterpart of reaching definitions)
- constant propagation (`constant_propagation`, a forward must-analysis over a per-variable {constant, overdefined} lattice reporting each use whose value is a single known constant on every path).
- To feed it, `Definition` gained an optional `value: Option<DefValue>` field — `DefValue::Const(ConstValue)` for literal right-hand sides, `DefValue::Var` for bare-identifier copies, and `DefValue::Expr` for compound right-hand sides — populated by all eight CFG lowerings (`rust::cfg`, `python::cfg`, `go::cfg`, `c::cfg` — shared with `cpp::cfg` — `js::cfg`, `ts::cfg`, `java::cfg`) for simple `x = <literal|ident>` assignments and declarations plus arithmetic/logical right-hand sides: each frontend records a small `Expr` tree (integer/bool literals, variable refs, and `+ - * / % == != < <= > >= && ||`/unary `- !` operators — bitwise ops, shifts, `in`/`is`/`instanceof`, and language-specific extras stay unrecorded) that `const_transfer` evaluates against the abstract environment, so `z = x + 1` folds whenever `x` is known
- calls and other expressions stay `None` (overdefined).
- Rust (`rust::cfg`) and Python (`python::cfg`) function bodies both lower to CFGs, so all eighteen analyses run on both languages via `strata dataflow <file.rs|file.py|file.go> --analysis`; results persist as `reaching_definition`/`liveness`/`dead_store`/`use_def_chain`/`available_variables`/`available_definitions`/`available_expressions`/`constant_propagation`/`unused_variable`/`unreachable_block`/`dead_branch`/`interval_bound`/`tainted_use`/`null_use`/`function_summary`/`function_effects`/`uninitialized_use` facts.
- Go (`go::cfg`) lowers function/method bodies to CFGs, so all eighteen analyses run on `.go` too; C (`c::cfg`) lowers `function_definition` bodies likewise, so all eighteen analyses also run on `.c`/`.h`; `js::cfg` likewise covers `.js`/`.jsx`/`.mjs`/`.cjs`, `ts::cfg` covers `.ts`/`.tsx`/`.mts`/`.cts`, `cpp::cfg` covers `.cpp`/`.cc`/`.cxx`/`.hpp`/`.hh`/`.hxx`, and `java::cfg` covers `.java`.
- Available expressions (`available_expressions`, a forward must-analysis over the compound `Expr` trees recorded in `Definition.value`) is implemented as the eighth analysis: it reports per-block entry/exit expression sets plus `ExprRecompute` records for definitions that recompute an already-available expression (common-subexpression candidates), persists as `available_expressions` facts, and runs via `strata dataflow --analysis available-expressions` on all eight languages. Expression-use recording (roadmap 2.2) is implemented in `core::dataflow` (`ExprUse` on `Statement`, `ExprUseResult` per-use-site availability in `BlockAvailableExprs`, optional `expr_uses` on `available_expressions` facts) and populated by all eight CFG lowerings — the shared `js::cfg` lowering — declaration initializers, assignment RHS/targets, `++`/`--` arguments, `if`/`for`/`while`/`do` conditions, `for-in`/`of` iterables, `switch` discriminant/case values, `with` objects, expression statements, `return`/`throw` values, and `extends` heritage — so all eight language CFGs report CSE opportunities at use sites — Rust (`let`/assignment/compound targets, `if`/`while`/`for`/`loop` conditions and iterators, `match` scrutinee/guards/arms, `return`/`break`/`continue` values), Python (assignments/augmented-assign/annotations, `if`/`while`/`for`/`with`/`except`/`match` subjects, decorators, expression statements, `return`/`yield`/`raise`), Go (short-var/assignments, `if`/`for`/`switch`/`select` conditions and cases, send/receive/inc-dec, expression statements), and C (declarator initializers/array bounds, assignments/compound-assign targets, `++`/`--` args, `if`/`for`/`while`/`do`/`switch` conditions and case values, expression statements) all populate `expr_uses`.
- Branch pruning (`branch_pruning`, the eleventh analysis — value-dependent CFG pruning's first slice): `FunctionGraph` gained `branches: Vec<BranchGuard>` (`#[serde(default)]` for payload compatibility), recording conditional edges with the guard `Expr` that must hold to take them — the false edge carries the negated guard. All eight CFG lowerings annotate value-tested conditions: Rust `if`/`while` (plain expressions only — `let`/`let_chain`/control-flow conditions unguarded), JS/TS `if`/`while`/`for(;;)`/`do-while`, Go `if`/`for cond`, Python `if`/`elif`/`while`, and C/C++ `if`/`while`/`do-while`/`for` — where `gen_cond` records a guard on every leaf decision edge, so `&&`/`||`/`!`/`?:` operands each guard their own edges (polarity encoded by target). `branch_pruning` reuses the constant-propagation fixpoint (`const_envs`), treats `Bool(false)`/`Int(0)` as falsy (C truthiness), retries undecided guards under interval analysis, and reports `DeadBranch` results — persisted as `dead_branch` facts and exposed via `strata dataflow --analysis branch-pruning`.
- Interval analysis (`interval_analysis`, the twelfth analysis — the first abstract-interpretation engine, [`decisions/interval-analysis.md`](../decisions/interval-analysis.md)): a forward may-analysis over a per-variable {integer interval, top} lattice with widening at joins (bounds that keep growing jump to infinity, guaranteeing termination; uncomputed predecessors contribute bottom). `Expr::eval_interval` mirrors `Expr::eval` over `i128` sentinel bounds — `+ - *` endpoint hulls, `/`/`%` requiring finite zero-free divisors, comparisons reducing to `{0}`/`{1}`/`{0,1}`, `&&`/`||`/`!` through truth intervals — fed by the same `Definition.value` summaries; non-summarizable definitions are `Top`. Per-use non-degenerate intervals persist as `interval_bound` facts and run via `strata dataflow --analysis interval-analysis` on all eight lowerings; `BranchGuard` edges also strengthen the analysis — each guarded edge refines the interval environment flowing along it (`var <cmp> expr` — the other operand's interval supplies the bound, so `while i < n`-style guards tighten `i` from `n`'s interval; `var <cmp> var` refines both sides; `&&`/`||`/`!` — disjunctions join per-side refinements and both-sides-infeasible edges contribute bottom), and `branch_pruning` uses the same environments to prune guards constant propagation cannot decide.
- Taint analysis (`taint_analysis`, the thirteenth analysis — the documented-subset source-to-sink slice of 2D/D6, [`decisions/taint-analysis.md`](../decisions/taint-analysis.md)): every `Definition` with `value: None` (call results, parameter bindings, other unmodeled right-hand sides) is an independent source identified by `DefId`; a forward may-analysis propagates source sets through `Const` (kills)/`Var`/`Expr` (inherits operand sources) definitions with union joins, reports each recorded variable leaf that may carry sources as a bounded (16), position-ordered `TaintedUse` list plus a `truncated` flag, persists `tainted_use` facts, and runs via `strata dataflow --analysis taint-analysis`; uses feeding a recorded call argument/receiver carry the callee as `call_context` sink attribution (all eight lowerings populate `CallRecord`s as of 2026-12-12).
- Null analysis (`null_analysis`, the fifteenth analysis — the first 2D/D6 item-4 slice, 2026-12-12): `ConstValue::Null` records language null literals — `None` (Python `none`), `null`/`undefined` (JS/TS), `nil` (Go), `null_literal` (Java), `null`/`nullptr` (C/C++) — in `Definition.value` summaries from all eight CFG lowerings; a forward must-analysis propagates the set of variables bound to null on every reaching path (`DefValue::Var` copies inherit, every other definition shape kills, joins intersect), reports recorded uses of definitely-null variables as `null_use` facts with the same `call_context` sink attribution as taint, and runs via `strata dataflow --analysis null-analysis`. `guard_is_false` treats null-ish values as falsy for branch pruning, `!null`/`!undefined` fold to `true` under constant propagation, and interval analysis maps them to `Top` (non-integer); Rust `Option`/`None` modeling and `undefined`-vs-`null` *semantic* distinctions (`==`/`===`, `typeof`) remain out of scope.
- Interprocedural constant summaries (`interprocedural_summaries`, the fourteenth analysis — the first 2D/D4 slice, 2026-12-12): a file-scope, context-insensitive join over a file's `FunctionGraph` set producing `InterproceduralSummary` records — per-parameter `SummaryCell`s {unknown, const, overdefined, unit} joined across resolved call-site arguments (exact entity-label match, then unique-leaf fallback; ambiguous callees contribute to no function; unresolved/ambiguous counts reported) and a return cell evaluated under parameter-constant seeds via `const_envs_seeded`. Persists as `function_summary` facts and runs via `strata dataflow --analysis interprocedural-summaries`; registered `dataflow.interprocedural-summaries` at `Precision::InterproceduralFlow`/`PassScope::File`. All eight CFG lowerings populate `params`/`qualifier`/`CallRecord`/`ReturnValue` as of 2026-12-12 (Go records `receiver_param`; C has no qualifier; entity-less lambdas record params only); scope and variant-blindness remain stated assumptions, and the CLI arm passes graph references rather than clones (AUDIT-DF-002 resolved; AUDIT-DF-001 open in `docs/audits/2026-12-12-night-session-4-batch-audit.md`).
- Effect summaries (`effect_analysis`, the sixteenth analysis — the first 2D/D6 item-5 slice, [`decisions/effect-analysis.md`](../decisions/effect-analysis.md), 2026-12-12): a file-scope, context-insensitive summary classifying recorded `CallRecord`s against per-language name vocabularies into three effect kinds — `Io` (streams/file/network/process/env/logging/db entry points), `Allocation` (allocator entry points), and `Lock` (lock/synchronization acquisition, release, blocking waits); state-mutation effects stay unclassified pending the LT2 effect model. Entries ending in `::`/`.` are literal prefixes, others match whole trailing segments; a plain-variable receiver joins `recv.callee` for lowerings that record bare method names (Java). Direct kinds union over reachable-block call sites (bounded `EffectSite` lists, 32/function), resolved same-scope callees propagate effects to a fixpoint (recursion included), deferred contexts summarize but never resolve, and unresolved/ambiguous counts are reported. Persists as `function_effects` facts and runs via `strata dataflow --analysis effect-analysis`; registered `dataflow.effect-analysis` at `Precision::InterproceduralFlow`/`PassScope::File`; informational (not a `dataflow_evidence` finding family).
- Maybe-null analysis (`maybe_null_analysis`, the eighteenth analysis — capability catalog X11 first slice, [`decisions/maybe-null-analysis.md`](../decisions/maybe-null-analysis.md), 2026-12-14): a forward may-analysis over the same null-ish literal sources reporting uses where a null-ish value reaches on *some* but not all paths — exactly the join cases `null_analysis` discards — persisting `null_use` facts under `analysis="maybe-null-analysis"` (disjoint from `null-analysis` by construction via a parallel must-env exclusion check) and running via `strata dataflow --analysis maybe-null-analysis` on all eight lowerings for free. Unmodeled right-hand sides (calls, parameters) kill rather than seed maybe-nullness — call/`Option`-return sources need interprocedural summaries (X12). `ConstValue::Undefined` now distinguishes JS/TS `undefined` from `null` in `DefValue` summaries (identical analysis behavior; `CACHE_FORMAT_VERSION` bumped to 3).
- Uninitialized-use analysis (`uninitialized_uses`, the seventeenth analysis — capability catalog X1 first slice, [`decisions/uninitialized-use-analysis.md`](../decisions/uninitialized-use-analysis.md), 2026-12-12): a forward may-analysis over `reaching_definitions` results reporting each recorded use with no reaching definition — `uninitialized` when no path carries a def, `possibly uninitialized` when some paths do — persisting `uninitialized_use` facts and running via `strata dataflow --analysis uninitialized-uses` on all eight lowerings for free (CFG-generic; the catalog's per-language ×8 estimate was unnecessary). Only names defined somewhere in the function are reported; parameters are entry defs. Residual false positives trace to documented approximations (macro token-tree bindings, `::`-path-head type-namespace uses, flat-mode inner `let`s); the Rust lowering's `is_variable_use` gained `.`/`:` sibling exclusions for token-tree field/method names, and three lowering bugs found by the self-scan were fixed same-day: flattened-subtree pattern bindings no longer record as uses, `macro_invocation` value leaves bind pending results, and expression-bodied closures lower control-flow bodies to branches.
- CFG stable function identity first slice (2D/D2, 2026-12-12): `FunctionGraph::function_id` carries the canonical `function:{file}::{entity}` id (via `core::entity::function_entity_id` over the recorded `qualifier`/`name`) stamped by `FunctionGraph::assign_function_id` at lowering time in all eight CFG lowerings — deferred contexts (closures/lambdas/async blocks) keep `None`; `interprocedural_summaries` propagates it as `InterproceduralSummary::entity`, persisted on `function_summary` fact payloads and emitted in `strata dataflow --analysis interprocedural-summaries --json` ([`decisions/analysis-orchestration.md`](../decisions/analysis-orchestration.md) §2)
- Analysis profiles first slice (2D/D5, 2026-12-12): `core::profiles` defines the named profiles from [`decisions/analysis-orchestration.md`](../decisions/analysis-orchestration.md) §1 — `editor`/`cli`/`ci`/`corpus`/`deep` — and `strata analyze --profile <name>` selects the profile's `--with-dataflow` analysis set (only `editor` narrows today, to the fast intraprocedural subset) while recording `analysis-profile=<name>` in fact provenance `configuration`
- Pass-graph contract first slice (2D/D1, 2026-12-12): `AnalysisPass::depends_on` records ordering edges between registered passes (distinct from `invalidation_deps` deletion scope); `core::passes::pass_order` topologically sorts `PASSES` and reports `PassGraphError::{UnknownDependency,Cycle}` as contract errors; the only edge today is `concepts → entities`; `strata passes` exposes `depends_on` in `--json` and a `deps=` column in text output
- Pass-name sources consolidated on the registries (2D/D1 consumer slice, 2026-12-11): `strata dataflow --analysis` validation, the usage text's `--analysis` list, `strata analyze --with-dataflow`'s per-file analysis set, and the `dataflow --json` `pass` metadata object all derive from `core::dataflow::ANALYSES` / `core::passes::PASSES` (`dataflow::<name>` entries) instead of triplicated literal lists; `cli::dataflow::run` now rejects unknown analysis names with a `strata-error/1` usage error rather than silently falling through to the default reaching-definitions arm.
- Self-analysis noise reduction (AUDIT-SELF-004/005): `unused_variables`/`dead_stores` skip `_`-prefixed/`self` bindings, Rust `pattern` lowering treats uppercase identifiers as enum-variant/constant patterns rather than bindings, and `unreachable_blocks` reports only non-empty unreachable blocks (empty structural joins after diverging loops are suppressed).
- Rust closure/async capture recording (AUDIT-SELF-002, resolved across all eight lowerings): `rust::cfg::collect_uses` emits a deferred context's free variables as uses of the enclosing function, so `unused_variables`/`dead_stores` no longer flag captures; Python (`lambda`/`def`), JS/TS (function/arrow), C (GNU nested `function_definition`, C-gated), C++ (`lambda_expression` incl. init-captures), and Java (`lambda_expression`) do the same.
- Rust path-head use recording (AUDIT-SELF-003, Rust slice): `is_variable_use` counts `a` in `a::b`, so `use` bindings and module/type heads (`HashMap::new`, `calls::store`) are not reported unused; trait-method (`.read_to_end()` via `Read`) and type-position (`Box<dyn SerializeMap>`) uses remain open.
- Capability X9/X10 slices (2026-12-14): `FunctionGraph::error_edges` records Rust `?` failure edges ([`decisions/error-flow-edges.md`](../decisions/error-flow-edges.md)); `FunctionGraph::inductions` records Rust `for i in a..b` bounds, now with `LoopRegion` block ids, consumed by the nineteenth analysis `induction-bounds` (`strata dataflow --analysis induction-bounds`) which refines induction-variable intervals at in-body uses and persists `interval_bound` facts under `analysis="induction-bounds"` ([`decisions/loop-induction-bounds.md`](../decisions/loop-induction-bounds.md), [`decisions/induction-bounds-analysis.md`](../decisions/induction-bounds-analysis.md)).
- Capability X9 consumer slice (2026-12-14): the twentieth analysis `error-path` (`strata dataflow --analysis error-path`) classifies each recorded `error_edges` entry by reachability — `reaches_exit` (destination can reach a sink, i.e. uncaught propagation) and `error_only_blocks` (region reachable only via error flow) — skipping annotations inconsistent with `successors` (first drift guard), persisting `error_path` facts under `analysis="error-path"` ([`decisions/error-path-analysis.md`](../decisions/error-path-analysis.md)).
- Roadmap 4.4 hostile-input continuation (2026-12-14): `unwrap`/`expect`/`unreachable!` audit of `core::build` non-test code found all sites guarded or filesystem-only except the Cargo workspace glob matcher, which was exponential on crafted `members`/`exclude` patterns — `comp_match` is now an iterative O(p·n) wildcard matcher, `path_components_match` memoizes `**` splits, `descend_members` runs under a `MAX_MEMBER_EXPANSIONS` (50k) budget, and `MAX_GLOB_PATTERN_LEN` (1024) bounds pattern size.
- Remaining: the documented per-language CFG subsets, finer dead-store granularity, richer abstract interpretation (interval analysis covers integer ranges with widening at cycle blocks only (acyclic joins take the exact fixpoint — late-numbered predecessors no longer widen to infinity) and per-edge guard strengthening for `var <cmp> expr`/`&&`/`||`/`!` (hull-joined disjunctions; generalized from `var <cmp> const` to interval operands 2026-12-18) — sign/bitvector domains, narrowing iterations, `!=` refinement, and path-sensitive joins remain), context sensitivity, and additional languages.

### 2.3 Improved storage
- Move from SQLite to production-grade storage if needed
- Add graph indexes
- Implement content-addressed caching
- Add incremental invalidation

**Status:** Mostly complete (verified 2026-12-19) — storage substrate is mature: normalized endpoint/name/module/ecosystem/diag_kind/function index columns with `idx_*` indexes and `FactQuery`/`strata facts` filters; `call_edge`/`call_candidate` entity-id relativization; content-addressed `ContentCache` for dataflow CFGs and project call graphs; `delete_for_source[_and_variant]` incremental invalidation across producers; variant tagging on every fact; schema-versioned fact families (`FACT_SCHEMA_VERSION`) with auto-migration/backfill; WAL + `synchronous=NORMAL` pragmas; `transact` batch writes + `prepare_cached` statements; `query_index_rows_for_types` projection queries. `call_edge` facts also carry normalized `caller`/`callee` endpoint columns (schema auto-migrated with backfill on open; populated on insert and import) with `idx_caller`/`idx_callee` indexes, and `FactStore::callers_of`/`callees_of` provide indexed endpoint queries across all variants, exposed via `strata callers <facts.db> <entity>`/`strata callees <facts.db> <entity>`.

- First incremental-invalidation slice implemented: `FactStore::delete_for_source` deletes facts scoped by producer plus exact file source or directory-prefix source (LIKE-escaped), and `strata dataflow`/`calls`/`versions`/`concepts --db` now replace prior facts for the analyzed scope on rerun instead of accumulating duplicates (`FactStore::delete_for_source` clears every variant — correct for producers that regenerate the full variant set per run; `FactStore::delete_for_source_and_variant` scopes deletion to one canonical variant for single-variant producers, used by `strata versions`; `concept_classification` facts carry the repository root as provenance `source` — the concept name remains in the fact payload — so `cli::concepts::store_classifications` deletes prior `concept-engine` facts for the scope before inserting).
- Content-addressed caching is implemented for `strata dataflow`: `core::cache::ContentCache` stores serialized `(FunctionGraph, Variant)` pairs under an FNV-1a key covering language tag, file name, and source bytes (`--cache <dir>`, atomic temp+rename JSON writes); cached entries skip parse + CFG lowering while analyses still run fresh each invocation so fact provenance is never stale (the file's `has_error` flag is cached and re-warned).
- Graph indexes now also cover analysis facts: a normalized `function` column (auto-migrated with backfill) is populated for all analysis fact types with an `idx_function` index backing `FactStore::facts_for_function`.
- Content-addressed caching now also covers `strata calls` project graphs: `--cache <dir>` stores the built `CallGraph` under an FNV-1a key over the entry path plus every loader-relevant source file (`ContentCache::tree_key` with per-language project roots and extension filters — crate/module roots for Rust/Go, entry dir for Python/JS, entry dir plus ancestors for C include resolution), so unchanged projects skip parsing entirely while `--db` fact storage still runs fresh each invocation.
- Normalized `name` (named-entity facts: `symbol`/`build_target`/`language_version`/`dependency_version`) and `concept` (concept_classification/concept_override facts) columns with `idx_name`/`idx_concept` indexes, auto-migrated with backfill and populated on insert/import, backing `FactQuery::name`/`FactQuery::concept` filters exposed via `strata facts --name`/`--concept` (roadmap 2.3).
- Further lookup columns cover the remaining first-class fact families: `module` (`import` facts), `ecosystem` (`dependency_version` facts), and `diag_kind` (`diagnostic` facts) with `idx_module`/`idx_ecosystem`/`idx_diag_kind`, backing `FactQuery::module`/`::ecosystem`/`::diag_kind` and `strata facts --module`/`--ecosystem`/`--diag-kind` (roadmap 2.3).
- `call_edge`/`call_candidate` entity ids are relativized to the analysis root at store time (`core::entity::relativize_entity_id`): `strata calls --db` relativizes against the canonicalized working directory and `strata analyze --with-callgraph` against the canonicalized repo root, so call-graph endpoints join with `entities`/`concepts`/`diff` fact ids and fact stores stay portable across machines (2026-12-11 verification-audit fix).
- Remaining finer-grained invalidation and indexes for other fact families remain.

### 2.4 More build systems
- Add frontends for additional build systems (CMake, Make, etc.)
- Improve configuration variant support (build on the `core::variant` fact dimension and `--variant` tagging; compile-command-driven C/C++ preprocessor variants for `strata dataflow`/`calls`/`entities`/concept entity variants plus compile-command include-dir `#include` resolution are implemented — see the Phase 2C notes and [`decisions/compile-command-variants.md`](../decisions/compile-command-variants.md))

**Status:** Mostly complete (verified 2026-12-19) — manifest parsers for Make, Cargo, CMake (+presets/compile_commands), Meson (+`meson.options`), package.json/tsconfig, Gradle, and Maven feed a canonical `BuildProject` layer (`project::lower_manifest`/`MANIFEST_FILE_NAMES` dispatch, `strata build-model <path>`): `BuildProject::merge` for multi-manifest roots, build-parser diagnostics as `diagnostic` facts, and concept profiles consuming canonical build targets for stage evidence. Deeper per-ecosystem semantics (Cargo profile→dep-graph application, CMake cache/generator-expression remainder, Meson `run_command` remainder, npm semver resolution) remain per the notes below.

- `core::build::cargo` parses a Cargo.toml subset (package metadata incl. `edition`/`rust-version` and other `[workspace.package]` inheritance via `package_inherited` (strings verbatim; arrays/tables/scalars rendered), workspace members with `members`/`exclude` glob verification against the filesystem (`workspace_member_dirs`/`workspace_unmatched_members`), targets with auto-discovery and `required-features` gating, dependencies, features, `[patch.<registry>]` overrides (applied to matching `DepSource::Registry` deps by package name via `Dependency::patch`, with semver version-requirement compatibility checking and unused-patch reporting surfaced on the parsed model), and `[profile.<name>]` scalar settings with `package.<spec>`/`build-override` overrides (`profiles`/`profile_overrides`)) exposed via `strata cargo <manifest>`
- `core::build::cmake` parses a documented CMakeLists.txt subset (project, `set()` variables with `${VAR}` expansion, executable/library/custom targets, per-target properties, `add_custom_command` outputs, and `include()`/`add_subdirectory()` references — recorded expanded, with resolvable files followed recursively under a once-per-file cycle guard; `include()` searches the including file's directory then `CMAKE_MODULE_PATH` entries (relative entries resolve against the including directory); `if`/`elseif`/`else`/`endif` conditions are evaluated with three-valued logic over a documented subset (variable truthiness, `NOT`/`AND`/`OR` with CMake's equal-precedence left-to-right semantics, `DEFINED`, `EQUAL`/`LESS`/`GREATER` numeric comparisons, `STREQUAL`/`STRLESS`/`STRGREATER`, `MATCHES`, `IS_DIRECTORY`/`IS_ABSOLUTE`/etc. — unevaluable conditions keep the old over-approximation of collecting all branches), `option()` declares cache variables with `CACHE`/`FORCE` handling, `add_subdirectory()` scopes child variables (child `set()` does not leak back; `PARENT_SCOPE` writes propagate), and `return()` stops processing the current directory scope) exposed via `strata cmake <CMakeLists.txt>`
- `core::build::cargo` resolves `workspace = true` dependencies against the nearest ancestor `[workspace.dependencies]` (member features union, `optional` merges, workspace `path` deps re-rooted at the workspace dir); unresolvable specs keep `DepSource::Workspace`.
- Dependency `package = "..."` renames are modeled on `Dependency::package` — workspace-side renames propagate to inherited deps while a member-side `package` key on `workspace = true` deps is ignored, matching Cargo.
- `core::build::meson` parses a documented `meson.build` subset (Python-like syntax — `#` comments, strings, arrays, dicts, calls, method calls, indexing, unary/binary/ternary operators; `project()` metadata, `executable`/`library`/`shared_library`/`static_library`/`both_libraries`/`jar` targets incl. the `target = fn(...)` idiom with sources/includes/dependencies/install/outputs, `custom_target()`/`configure_file()` outputs, `dependency()`/`subdir()` references with parent-scope variable inheritance and a once-per-file cycle guard, and `option()` declarations from `meson.options` (preferred) or `meson_options.txt` resolved via `get_option()`; `if`/`elif`/`else` conditions select decidable branches and `foreach` iterates evaluable arrays/dicts — undecidable conditions and non-iterables keep over-approximation) exposed via `strata meson <meson.build>`
- `core::build::package_json` parses a documented `package.json` subset (package metadata — name/version/description/license/`private`/`type`, `main`/`module`/`types`/`typings` entry points, normalized `bin` in string and object forms, `scripts`, four dependency sections (`dependencies`/`devDependencies`/`peerDependencies`/`optionalDependencies`) with verbatim version specs classified by `PackageDependency::spec_kind` (semver range vs `workspace:`/`file:`/`git:`/`npm:`/URL protocol vs dist-tag — `strata package` tags non-semver specs; no range resolution), `workspaces` array/object forms resolved against the filesystem to member `package.json` dirs, `engines` ranges, and `exports`/`imports` conditional maps modeled structurally — `ExportMap`/`ExportTarget` record subpath/`#`-specifier keys mapping to path/`null`-blocked/condition-object/array-fallback target trees (string and bare-conditions `"."` sugars handled) — and `ExportTarget::resolve`/`ExportMap::resolve` evaluate conditions in declaration order against a `ResolutionContext` (`node_import`/`node_require`/`browser_import` presets; exact-name matching, `"default"` always matches, fallback arrays try entries in order) with `ExportMap::resolve` matching wildcard subpath patterns (`"./features/*"` — longest-prefix wins, `*` substituted in targets), `ResolutionContext::condition_matches` evaluating versioned conditions (`"node@>=18"`) against `ResolutionContext::versions` via a minimal semver-range evaluator (`||`, comparator sets, `^`/`~`/partial versions; prerelease/hyphen ranges unmodeled), and `strata package` printing import/require resolutions incl. pattern probes with an optional `--node <version>` flag, `PackageModel::script_sequence` expanding `pre`/`post` lifecycle hooks (`strata package --run <name>` prints the sequence; semver spec resolution for dependency ranges and filesystem existence checks for fallback arrays unmodeled)) exposed via `strata package <package.json|dir>` and gated on the `build-model` engine.
- `core::build::maven` parses a documented `pom.xml` subset via a minimal XML DOM (`quick-xml`): project coordinates with `${...}` property/`project.*`/`parent.*` interpolation and one-level `<parent>` groupId/version fallback, `<packaging>` (default `jar`), `<modules>` entries resolved against the filesystem (`module_dirs`/`unmatched_modules`), `<dependencies>` across all four sections (`DepSection`: dependencies, dependencyManagement, profile dependencies, profile dependencyManagement) with scope/optional/type/classifier/exclusions, `<properties>` verbatim, `<profiles>` (id + activation child-name hints + their deps/properties — conditions not evaluated), `<build><plugins>` coordinates (pluginManagement excluded), and `<repositories>`/`<pluginRepositories>` — exposed via `strata maven <pom.xml>` gated on the `build-model` engine.
- `core::build::gradle` parses a documented `build.gradle`/`build.gradle.kts` subset with a tolerant Groovy/Kotlin DSL scanner (comment/string-aware, brace tracking — not a Groovy parser): `plugins {}` entries (`id 'x' version 'v' apply false`), `apply plugin: 'x'`, Kotlin `alias(libs.plugins.x)` catalog references, `group`/`version`/`archivesBaseName` assignments, `dependencies {}` in string (`'g:a:v[:classifier][@ext]'`) and map (`group:`/`name:`/`version:`/`classifier:`/`ext:`/`transitive:`) notations plus opaque `platform(...)`/`libs.*` forms with configuration-name kind classification (normal/test/build/other), nested `constraints {}`/`buildscript { dependencies {} }` blocks, `repositories {}` (`mavenCentral`/`google`/`gradlePluginPortal`/`ivy`/`maven { url }`), `java { toolchain.languageVersion }`/`sourceCompatibility`/`targetCompatibility`, `sourceSets` srcDirs, and `task`/`tasks.register`/`tasks.create` names — exposed via `strata gradle <build.gradle|build.gradle.kts>` gated on `build-model`; `settings.gradle` and version-catalog resolution (`libs.versions.toml`) are not modeled.
- `core::build::tsconfig` parses a documented `tsconfig.json`/`jsconfig.json` subset (2C TS-ecosystem slice): JSONC-tolerant parsing (comments/trailing commas stripped before `serde_json`), `extends` string|array chains resolved and merged DFS-order with a cycle guard — relative/absolute specs resolved on disk, package specifiers (`@tsconfig/*`, `tsconfig/bases`) resolved via bounded `node_modules` ancestor lookup (`<spec>`/`<spec>.json`/`<spec>/tsconfig.json`, eight-level bound stopping after `.git`; only the referenced file is read — [`decisions/tsconfig-package-extends.md`](../decisions/tsconfig-package-extends.md), Proposed) — a typed `CompilerOptions` model (target/lib/types/module/moduleResolution/jsx/baseUrl/paths/rootDirs/strictness/emit flags; unknown keys survive the merge but drop from the typed view) with tsc overwrite-not-concat list semantics, and effective `include`/`exclude`/`files`/`references`/`compileOnSave` — exposed via `strata tsconfig <file|dir> [--json]` gated on the `build-model` engine; `compilerOptions.target`/`lib` feed `core::versions` detection (ECMAScript targets emit `typescript` version declarations). `find_tsconfig` prefers `tsconfig.json` over `jsconfig.json` in a directory. `TsConfig::field_sources` records per-field originating config paths for extends-merged fields (AUDIT-BUILD-002 resolved 2026-12-11).
- `core::build::project` implements the canonical `BuildProject` layer (2B/B1, decision `canonical-build-model` now Accepted): `BuildProject`/`BuildUnit`/`CanonicalTarget`/`BuildEdge`/`CanonicalPackage`/`BuildCommand`/`VariantSource` types versioned by `BUILD_MODEL_SCHEMA_VERSION`, `lower_*` projections for Makefile/Cargo/CMake/Meson/package.json/compile_commands/CMakePresets, `BuildProject::merge` for multi-manifest roots, `project::lower_manifest`/`MANIFEST_FILE_NAMES` as the shared parse+lower dispatch, and `strata build-model <path> [--json]`; compile_commands entries now also yield per-entry `Artifact` targets so "which build step compiles this file?" is answerable canonically. Concept profiles consume canonical build targets for stage evidence: `cli::buildmodel::discover` lowers every recognized manifest in the scanned repo and `cli::concepts` unions canonical target mentions (name/sources/outputs/command consumes+produces, with `depends_on` edge closures) with the existing Makefile recipe-text evidence — files compiled by Cargo/CMake/Meson/npm/compile-DB targets now carry stage evidence without a Makefile (2B acceptance). Build-parser diagnostics persist as `diagnostic` facts via `strata analyze`'s `build-model` pass (`cli::buildmodel::store_diagnostics`, `build-model` producer, replace-on-rerun; 2B/B5). Maven/Gradle `BuildProject` lowerings landed 2026-12-11 (`lower_maven`/`lower_gradle` project `MavenModel`/`GradleModel` into the canonical layer — modules and Gradle sourceSets become members/targets, real dependency sections become `CanonicalPackage`s with `pkg:maven`/`pkg:gradle` purls, profiles/toolchain become `VariantSource`s, plugin/task declarations become commands/targets); `BuildProject` fact-family persistence landed 2026-12-11 (`cli::buildmodel::store_projects` via `strata analyze`'s `build-model` pass — `build_project` summary facts plus canonical `build_target`/`build_edge`/`package_dependency` facts under the `build-model` producer with one scoped replace covering diagnostics too; `BuildCommand`/`BuildUnit`/`VariantSource` facts remain unimplemented).
- Remaining deeper semantics: profile application to the dep graph for Cargo (dependency `registry = "..."` keys are recorded on `Dependency::registry` and select the matching `[patch.<registry>]` table — crates.io index URLs normalize to `crates-io`, registry names stay verbatim/unresolved); compiler/generator introspection variables for CMake (platform-identity variables resolve under `strata cmake --platform`; the statically-decidable generator-expression subset is evaluated during `${VAR}` expansion; `CACHE` variables, `unset()`, and cross-directory cache semantics are modeled); Meson `run_command()`/`generator()` result objects are modeled for the common idioms — `check: true` makes `.returncode()` statically `0` (deciding `if` arms), `.process()` yields the generator's declared `output:` names into `sources:`/`custom_target()` `input:`/`command:` (per-input generator-output mapping stays unmodeled; `custom_target()` `command:` `@INPUT@`/`@OUTPUT@`/`@INPUT<n>@`/`@OUTPUT<n>@` placeholders expand against the declared `input:`/`output:` lists; captured `run_command` output text stays unknown), and calls nested inside method receivers/arguments/collections/`if`/`foreach` expressions are recorded via `record_nested_calls`; `meson.options` new-style files are modeled — preferred over `meson_options.txt`, with `options_file` provenance on the model); npm semver spec resolution (concrete version lookup needs a registry — out of scope for the static model) for package.json.

### 2.5 Plugin system
- Design and implement plugin API
- Implement sandboxing for plugins
- Create example plugins

**Status:** Started — first slice implemented: `core::plugin` provides the plugin runtime per [`decisions/plugin-runtime.md`](../decisions/plugin-runtime.md) — out-of-process plugins discovered via `plugin.toml` manifests (`name`/`version`/`protocol`/`command` argv/`description`/`capabilities`), speaking a versioned JSON protocol (v1) over stdin/stdout (one request, one response; `input`/`output` are opaque per-command JSON). Extended since (verified 2026-12-19): per-command `[commands.<name>]` specs with host-side JSON-Schema-subset validation, `SUPPORTED_PAYLOADS` negotiation advertising six `strata-*/1` payload schemas, plugin-fact provenance write path (`plugin run --db`), env scrubbing + POSIX rlimits (roadmap 4.4), and a second example plugin `plugins/classify-report`.

- `plugin::run_plugin` spawns the plugin with the plugin dir as cwd, enforces the declared capability list, drains stdout/stderr on threads (bounded), kills on timeout (default 10s, `--timeout` override), and validates the response protocol version.
- `plugin::discover_plugins` finds manifest dirs for `strata plugin list <dir>`; `strata plugin run <dir> <command> [--input file.json] [--timeout secs]` invokes a plugin and prints the decoded output.
- Per-command specs (`[commands.<name>]` with `description` and `input`/`output` schemas in a documented JSON-Schema subset — `type`/`required`/`properties`/`items`/`enum`) are validated host-side before spawn and on the response; `strata plugin list` prints them.
- Example plugin at `plugins/echo/` (Python; `ping`/`echo` commands) demonstrates language-agnostic plugins and declares schemas for both commands.
- Plugin environment scrubbing + POSIX rlimits (2026-12-15, roadmap 4.4; [`decisions/plugin-env-and-rlimits.md`](../decisions/plugin-env-and-rlimits.md)): plugin children spawn with `env_clear()` plus a fixed base set (`PATH`/`HOME`/locale/tmp vars + Windows `SYSTEMROOT`/`WINDIR`), manifest-declared `env = [...]` passthrough names, and host-set `STRATA_PLUGIN`/`STRATA_PLUGIN_NAME` markers; on Unix, `pre_exec` applies `RLIMIT_CPU` (timeout + 5s), `RLIMIT_NOFILE` (4096), and `RLIMIT_CORE` (0) — ambient-authority reduction and runaway limits, still not confinement.
- Remaining: stronger sandboxing (v1 is process isolation + timeout + scrubbed env/rlimits for trusted local plugins, not a security boundary), persistent/streaming protocol (v2), and richer integrations with concepts/analyses.
- Serialized strata entities now exist: `semantic_model`/`concepts`/`scan::Language`/`fact_store::Provenance` types derive serde, `strata concepts --export` emits the `strata-entities/1` document (entity profiles + classifications), and `plugins/classify-report` demonstrates consumption via `summarize`/`navigate` commands.

### 2.6 CLI and tooling
- Implement CLI for common operations
- Add export/import capabilities
- Add configuration management

**Status:** Mostly complete (verified 2026-12-19) — fact-store export/import (`strata export`/`import`, lossless verbatim rows) plus ~50 query/analysis commands, the `strata-result/1` envelope on every `--json` command, `strata-error/1` stderr errors, keyset/offset cursor pagination across list commands, the `strata analyze` umbrella (entities/concepts/versions/deps + `--with-callgraph`/`--with-dataflow`), the full per-project `strata.toml` config system (discovery, nested configs, `[analysis] enabled` engine gating, `default_variant`, generated-file tagging, `concepts.disable`/`[concepts] paths`), and `concept_override` consumption. Remaining noted in the log below: per-command payload normalization.

- Structured CLI output (G1) first slice implemented (2026-12-11): `core::result` provides the `strata-result/1` envelope (`ResultEnvelope`/`SnapshotInfo`/`ResultStatus`/`PageInfo`) wrapping every `--json` command payload with schema name, normalized request parameters, snapshot identity (root + variant), status (`partial` on warnings/errors where known), limitations (populated for `dataflow`), coverage, and conservative `page` truncation metadata; `strata-result/1` is advertised in `plugin::SUPPORTED_PAYLOADS` realizing the payload catalog's query-result row. `export`/`import`/`concepts --export`/corpus baseline files bypass the envelope by design. `--json` command failures emit `strata-error/1` objects on stderr (`core::error::ErrorEnvelope` via the `cli_error` helper; stable snake-case codes, kebab-case classes usage/not-found/analysis-failed/internal); `--format json|text` is accepted as an alias for `--json`/text output via `normalize_format_args` (`--json` retained). Decision: [`decisions/structured-query-results.md`](../decisions/structured-query-results.md) (Accepted); snapshot `revision` is populated from the enclosing git worktree (`core::vcs`, `.git` metadata reads) and `config_fingerprint` carries the `strata.toml` `ProjectConfig::fingerprint` on config-discovered commands; keyset cursor pagination landed for `strata facts` (`FactQuery::after_id`/`FactStore::query_page`, `--cursor` flag, `page.cursor`); plugin-fact provenance write path landed (`plugin run --db`); `strata analyze` umbrella command landed (`cli::analyze::run` — entities/concepts/versions/deps into one store; the `strata dataflow` pipeline was extracted to `cli::dataflow::run` (output-sink parameter) and `--with-callgraph`/`--with-dataflow` run those passes per repo); keyset cursor pagination extended to `strata callers`/`callees` (`FactStore::callers_of_page`/`callees_of_page`, `--limit`/`--cursor`, `page.cursor`); cursor pagination for `strata search`/`reach` ordered outputs landed via offset cursors (`FactStore::search_page`/`reachable_page`, `--cursor N`, `page.cursor`); remaining: per-command payload normalization.

- Per-project configuration is implemented (first slice): `core::config` discovers a `strata.toml` by upward search (stops at VCS root), parses schema v1 (`[scan] extra_excludes` gitignore-style patterns, `[analysis] default_variant`, `root` marker, warn-on-unknown-keys), and `scan_repository_filtered` applies exclusions in `strata scan`, `concepts`, `query`, and `diff`.
- `strata config <dir>` prints the discovered config; `.gitignore`/`.ignore` files are honored at every tree level (deeper files and `.ignore` take precedence; `!` whitelists apply except beneath ignored directories), as are git's global `core.excludesFile` and the enclosing repo's `.git/info/exclude` (both lower precedence than `.gitignore`); `analysis.default_variant` supplies the fact-tagging variant when `--variant` is absent; config path + FNV-1a fingerprint are recorded in fact provenance across producers (`concept_classification`, `call_edge`, `language_version`, data-flow facts).
- `[analysis] enabled` engine selection is implemented: a whitelist of engine names (`versions`, `dataflow[.<analysis>]`, `callgraph`, `concepts`, `diff`, `build-model`) gates the corresponding commands, which print a notice and skip when disabled.
- Decision: [`decisions/per-project-config-file.md`](../decisions/per-project-config-file.md); research: [`research/per-project-config-files.md`](../research/per-project-config-files.md).
- Generated-file tagging is implemented: `[scan] include_generated` (default `true`) and `[scan] generated_dirs` mark files via header markers (`@generated`, `DO NOT EDIT`, `AUTOGENERATED` in the first 8 KiB) or gitignore-style dir patterns; `FileEntry::generated` feeds `EntityProfile.generated`, and `include_generated = false` excludes generated files from the scan.
- Config changes surface in `strata diff` via a `project-config` domain (`ConfigRecord` fingerprint + canonical modeled fields).
- A user-global `strata.toml` (`$STRATA_CONFIG`, `$XDG_CONFIG_HOME/strata/`, or `~/.config/strata/`) supplies `[analysis]` defaults beneath the project config (project wins; global `scan.*`/`root` warn as project-only).
- Per-directory nested `strata.toml` configs are implemented for config-driven scans: `ScanOptions::nested_configs` makes the scanner load `strata.toml` files inside the tree and apply their `[scan]` settings per subtree — `extra_excludes`/`generated_dirs` are additive, `include_generated` is nearest-explicit-wins, `[analysis]`/`root` are ignored with warnings, malformed nested configs warn and are skipped, and warnings collect into `Repository::warnings` (decision: [`decisions/nested-strata-config.md`](../decisions/nested-strata-config.md)).
- `[analysis] enabled` engine gating now covers `strata analyze` per pass (entities/versions/deps/concepts/callgraph/`dataflow.<name>` on `--with-dataflow`), and `deps` is its own engine family in `KNOWN_ENGINES` (`strata deps` previously checked the `versions` gate) (2026-12-11 verification-audit fixes).
- Recorded `concept_override` facts are consumed: `strata concepts --db` applies human verdicts to displayed classifications and `strata query --db` applies them before filtering — inferred `concept_classification` facts are never mutated (2F/F5 consumption slice, 2026-12-11).
- 2F/F5 remainder landed (2026-12-11): override disputes are surfaced — `apply_overrides` records `human override (inferred: <verdict>)` in the evidence note when the asserted verdict differs from the inferred one — and `strata.toml` `[concepts] disable = [...]` drops named builtin concept definitions before `--definitions`/`[concepts] paths` file definitions compose, so a disabled builtin name can be redefined by file (`strata config` prints `concepts.disable`).

### 2.7 Semantic fabric foundations (from 2026-12-06 scaling audit)
- Promote `no-universal-ir` decision and define the canonical "language semantic model" schema in `core` (symbols, imports, call sites, doc comments) that frontends lower into — before adding language #4
- Add a `Variant`/configuration dimension (platform, feature flags, build type, language/tool version) to `core`; tag facts by variant instead of enumerating combinations
- Record declared language/tool versions (Cargo `edition`/`rust-version`, `requires-python`, go.mod `go` directive, `cmake_minimum_required`, toolchain files) as facts; model version differences as capability facts
- Make `EntityProfile`/concept predicates consume the canonical semantic model rather than per-frontend shapes

**Status:** Complete (foundations verified 2026-12-19) — all four bullets landed: `no-universal-ir` Accepted; canonical `SemanticFile` schema lowered into by all eight frontends and consumed by `strata concepts`/`diff`/`entities`; `core::variant` + `variant` fact column with `allows`/`for_configuration` queries; `core::versions` + `core::capabilities` + `language_version`/`language_capability` facts; `core::cfgexpr` cfg-predicate→variant lowering (Rust `#[cfg]`/`cfg_attr`, Go build tags + filename constraints, C `#if` regions); concept definition files; Python facts deliberately agnostic per decision. `core::versions` detects declared language/toolchain versions (Cargo `edition`/`rust-version`, `rust-toolchain[.toml]`, go.mod `go`/`toolchain`, pyproject `requires-python`/Poetry python, `.python-version`, `cmake_minimum_required`, `.nvmrc`/`.node-version`) via `strata versions <dir> [--db <path>]`, persisting `language_version` facts.

- The canonical semantic-model schema is implemented: `core::semantic_model` (`SemanticFile` — symbols, normalized `Import`s, call sites, comments, derived docs) is lowered into by all three frontends via `semantic_model()`, and `strata concepts`/`strata diff` consume it exclusively (decision: [`decisions/canonical-semantic-model.md`](../decisions/canonical-semantic-model.md)).
- The `Variant` dimension is implemented: `core::variant` defines a canonical variant (platform, build type, feature flags, named tool/language versions) with deterministic canonical-string encoding and `allows` constraint-satisfaction; `FactStore` tags every fact via `insert_with_variant` (schema migrated with a `variant` column), filters via `query_by_type_for_variant` (exact canonical match) and `query_by_type_for_configuration` (constraint satisfaction via `Variant::allows`), preserves variants through export/import, and treats legacy NULL rows as agnostic (decision: [`decisions/variant-dimension.md`](../decisions/variant-dimension.md)).
- `core::cfgexpr` now parses Rust/Cargo `cfg(...)` predicates into positive variant constraints, `Variant::merge` conjoins invocation and gate variants, and Rust data-flow lowering tags `strata dataflow <file.rs>` facts with each function's merged variant from `#[cfg]`, `cfg_attr`-applied `cfg`s (guard not modeled — the applied `cfg`'s constraints are a sound under-approximation), and inner `#![cfg]` attributes
- Go `//go:build`/`// +build` file constraints derive data-flow fact variants via `frontends::go::build`, and C `#if`/`#ifdef`/`#ifndef`/`#elif`/`#else` regions derive per-function variants via `frontends::c::preproc`
- Go filename-implied constraints (`_GOOS`/`_GOARCH`/`_test.go`) are conjoined via `go::build::filename_variant`
- `call_edge` facts carry variants derived from merged endpoint constraints for Go (file build variants), Rust (per-function `#[cfg]` variants), and C (per-function preprocessor-conditional variants)
- `concept_classification` facts carry per-entity variants via `cli::concepts::entity_variants`.
- Python build-configuration derivation is resolved by decision: Python facts remain agnostically tagged (no conditional-compilation analog; [`decisions/python-variant-agnostic.md`](../decisions/python-variant-agnostic.md)).
- Concept definitions are no longer in-code only: `core::concept_file` parses versioned TOML definition files (`op`-tagged predicate tables over the `Predicate` vocabulary) loaded via `--definitions <file-or-dir>` on `strata concepts`/`query`, composed additively with builtins under unique-name enforcement and definition-path provenance (decision: [`decisions/concept-definition-files.md`](../decisions/concept-definition-files.md)).
- Version/capability detection coverage expanded (2026-12-11): `core::versions` now also detects `package.json` `engines.*` ranges + `typescript` dependency specs, `pom.xml` compiler properties, `build.gradle(.kts)` toolchain/`sourceCompatibility`, `compile_commands.json` `-std=` flags, and CMake `CMAKE_C_STANDARD`/`CMAKE_CXX_STANDARD` (C/C++ standards normalized to publication years); `core::capabilities` gained Java, TypeScript, C, and C++ feature entries so `strata versions --capabilities`/`language_capability` facts cover all detected ecosystems.
- See `docs/audits/2026-12-06-scaling-architecture-review.md` (findings F1–F3).

## Phase 3: Editor integration and UI

### 3.1 Language server protocol
**Status:** Not started (verified 2026-12-19 — no LSP server code exists; CLI-only surface today)
- Implement LSP server
- Provide navigation, diagnostics, and queries
- Support incremental updates

### 3.2 Graph explorer
**Status:** Not started (verified 2026-12-19 — no explorer/UI code exists)
- Implement visualization for graphs
- Support filtering and clustering
- Add provenance overlays

### 3.3 Web UI (optional)
**Status:** Not started (verified 2026-12-19 — no web UI code exists)
- Build web interface for exploration
- Add dashboard for project overview
- Support comparison views

## Phase 4: Scale and production

### 4.1 Performance optimization
- Profile and optimize hot paths
- Improve caching effectiveness
- Add parallel processing where beneficial

**Status (2026-12-13):** Lossless batches through the eleventh
increment have landed — `FactStore::transact` batch transactions +
`prepare_cached` statement reuse collapsed per-fact autocommits;
`cli::dataflow::run_many` shares one parse + CFG lowering + store
connection per file across the analysis set; `tree_key` memoizes
content digests across overlapping project-loader roots; `rayon`
parallelism now covers `entities` per-file compute, call-graph seed
project loads (`analyze --with-callgraph`, `corpus run
--with-callgraph`), concepts profile/entity-variant extraction,
corpus data-flow metric compute, and the `analyze --with-dataflow`
compute/store split (per-file compute in `par_iter` chunks, analyses
within a file in `par_iter`, serial ordered fact writes) — all with
ordered collects and serial fact writes/merges; and B8 digest-skip
incremental reruns landed for every `analyze` pass — per-file input
digests for `entities` and `--with-dataflow`, whole-pass input
digests for `concepts` and `--with-callgraph` (all in the
`input_digests` fact-store table, invalidated on any store-backed
rewrite) — plus the unsupported-language cache-key skip. The forward
performance plan — measured corpus baseline, shared analysis-session
design, cache completion, store read/write paths, parallelism, and
incremental reruns — is in
[`../planning/performance-and-efficiency.md`](../planning/performance-and-efficiency.md).

### 4.2 Real-project corpus
- Collect diverse test projects
- Measure performance across corpus
- Identify and fix scalability issues

**Status (2026-12-14):** Full-corpus baselines refreshed for all nine
manifest entries (`corpus/baselines/*.json`) with `--with-callgraph
--with-dataflow --with-concepts` on the release binary. Scalability
fixes landed along the way: data-flow const-env fixpoint is now a
worklist (was O(n²) sweeps — hung on redis `cluster.c`), concept
`classify` evaluates profiles in parallel with pre-lowered evidence,
and JS/TS/Python call-evidence project seeds are deduplicated to
top-level directories (was one recursive project per directory —
~1.3k overlapping loads on vscode). JS/TS file accessors
(symbols/imports/exports/requires/call_sites) and `resolve_exported`
are memoized; each previously re-walked the tree per call. The
vscode entry exceeds ~8 GiB host memory in the callgraph/concepts
project loaders, so its baseline covers entities+dataflow only (see
manifest `known_limitations`); a streaming or bounded project-load
design is the follow-up for full coverage.

### 4.3 Reliability improvements
- Improve error handling
- Add better failure recovery
- Implement resource limits

**Status (2026-12-14):** First reliability slices landed — `strata corpus run`
now reports scan and `--with-concepts` definition/context failures as
per-entry errors instead of `ok` entries with empty or partial metrics, and
call-graph metrics carry `first_seed_error` when a project-loader seed fails.
Corpus-run resilience landed same-day: text mode streams per-entry report
lines as entries finish (`run_with_progress`), `--results-dir` persists one
atomic `<slug>.json` result per entry as it completes, `--baselines` files
are written per entry inside the run loop, and `--max-rss-mb` skips
remaining entries (`skipped` status, failing exit code) once peak RSS
exceeds the limit — the guard motivated by the vscode entry's >8 GiB
callgraph/concepts footprint on memory-constrained hosts.
`--resume` (requires `--results-dir`) reuses a stored `ok` per-entry
result only when its manifest revision and run-options fingerprint
(`with_callgraph`/`with_dataflow`/`with_concepts`) still match, so
interrupted or OOM-skipped runs continue where they stopped while
`error`/`skipped` entries and changed pins/options rerun.

### 4.4 Security hardening
- Audit input handling
- Improve plugin sandboxing
- Add security tests

**Status (2026-12-14):** First input-hardening slices landed — a scoped
review of untrusted-input paths found plugin execution already bounded
(capability check, trust-level gate, 10s timeout kill, response/stderr
byte caps, schema validation in `core::plugin`) but build-file
include-following recursed without a depth bound. `MAX_INCLUDE_DEPTH`
(64) now caps Makefile `include` chains and CMake
`include()`/`add_subdirectory()` chains (over-deep links error), and
`MAX_EXTENDS_DEPTH` caps tsconfig `extends` chains (over-deep links are
recorded with an `extends depth limit exceeded` note and skipped, like
circular extends); Meson `subdir()` was already bounded
(`MAX_SUBDIR_DEPTH`). Same-day continuation: the Meson expression
grammar's recursive descent gained `MAX_EXPR_DEPTH` (64 — each level
costs ~10 parser frames, so the bound stays safe on small thread
stacks; covers parentheses, arrays, dicts, indexes, call args, ternary
branches, and unary chains — `eval`/`record_nested_calls` inherit the
bound), and `parse_xml` gained `MAX_XML_DEPTH` (256) so hostile POMs
cannot build drop-recursion-deep trees; serde-based parsers
(tsconfig/package.json/cargo/compile_commands/tsconfig) inherit
serde_json/toml recursion limits. Same-day continuation: the
`unwrap`/`expect`/`unreachable!` audit of `core::build` non-test code
found every site guarded or filesystem-derived except the Cargo
workspace glob matcher, which was exponential on crafted
`members`/`exclude` patterns — `comp_match` is now iterative O(p·n),
`path_components_match` memoizes `**` splits,
`MAX_MEMBER_EXPANSIONS` (50k) budgets `descend_members`, and
`MAX_GLOB_PATTERN_LEN` (1024) bounds pattern size. Regression tests
cover deep chains and deep expression/XML nesting in all touched
parsers plus hostile glob patterns. Same-day continuation: the
dedicated security test suite landed as
`core/tests/security_inputs.rs` — ten timeout-guarded cases exercising
the public path-based parser entry points end-to-end (Meson expression
depth, Maven XML depth, Makefile/CMake include chains, tsconfig
extends chains, Cargo glob bounds, serde recursion limits on
compile_commands/package.json/CMakePresets, and Gradle's iterative
brace scanner), covering parsers that previously had no hostile-input
tests. `strata.toml`/`plugin.toml` toml-recursion coverage and the
`core::ingest` rustc/ruff/eslint JSON parsers (which document that
serde_json skips unknown fields iteratively — deep nesting there is
linear work, not recursion). Same-day continuation: plugin
sandboxing first slice —
`trusted-local` plugin children now run with a scrubbed environment
(fixed base vars + manifest `env` passthrough + `STRATA_PLUGIN*`
markers) and Unix `RLIMIT_CPU`/`RLIMIT_NOFILE`/`RLIMIT_CORE` bounds
per [`decisions/plugin-env-and-rlimits.md`](../decisions/plugin-env-and-rlimits.md);
ambient secrets no longer leak to plugins and runaway CPU/FD use hits
kernel limits. Remaining: real sandboxing for `sandbox-required`
plugins (WASM per the sandboxing research note).

## Prioritization principles

1. **Vertical slice first:** Don't build breadth before depth
2. **Make it work for one case:** Generalize after proving the concept
3. **Test continuously:** Don't leave testing for the end
4. **Document as you go:** Keep documentation in sync with code
5. **Validate architecture:** Use the vertical slice to validate architectural decisions

## Open questions

- **Sample project choice:** Which project to use for the vertical slice?
- **Storage technology:** When to move from SQLite to production storage?
- **Language priorities:** Which languages to support first?
- **Performance targets:** What are acceptable performance characteristics?

## Related documentation

- [`implementation-planning.md`](implementation-planning.md) — Template for planning specific tasks
- [`lifecycle.md`](lifecycle.md) — Overall development process
- [`../planning/README.md`](../planning/README.md) — Forward-looking near/mid/long-term planning layer
- [`../architecture/overview.md`](../architecture/overview.md) — Technical architecture

## Evidence basis

This roadmap is based on the technical blueprint's recommendation for a vertical slice and is updated as increments land; Phase 1 is complete and Phase 2 is underway.

## Last updated

2026-12-19 (work session — `dataflow_evidence` family-coverage fix (planning-session defect): `cli::concepts::DATAFLOW_FINDING_FAMILIES` + the index-projection guard now cover all nine `core::findings::FINDING_FACT_TYPES` — `null_use` was fetched-but-skipped since the family list gained it, and `none_use`/`err_use`/`uninitialized_use` were never counted; regression coverage in `dataflow_evidence_flows_from_fact_store_to_profiles`; `docs/architecture/concepts.md`/`project-status`/`near-term` family lists synced)

2026-12-19 (work session — test-marker matcher refinement: `cfg_attr(G, ...)` applied attributes recognized by `is_test_marker_attribute`; new `is_direct_test_marker_attribute` distinguishes direct markers (`#[test]`/`@Test`/applied forms) from `cfg(...)` test-context gates — `deadcode`/`testimpact` attribute-root scans now require direct markers so `#[cfg(test)]`-gated helpers/fixtures stay subject to reachability instead of rooting as tests (2026-12-19 batch-audit observations 2–3))

2026-12-19 (work session — capability X18 attribute-suppression slice + X19 `strata api --variant-diff`: `suppresses_finding` matcher over `symbol_attribute` facts (`deadcode.unreachable-function` ← Rust `allow`/`expect`, Java `@SuppressWarnings("unused")`, C/C++ `[[maybe_unused]]`/`__attribute__((unused))` via shared `frontends::c::c_attributes`); `api --variant-diff` reports shared vs conditional API-surface entities across observed variants; decision `docs/decisions/attribute-level-suppressions.md`)

2026-12-19 (plan-session reconciliation — Phase 2 status annotations fact-checked against code: 2.1 eight-frontend Tier 1–3-lite status, 2.2 analysis count corrected to 26 (`ANALYSES`), 2.3/2.4/2.6 marked substantially landed, 2.5 plugin extensions noted, 2.7 marked Complete (all four foundation bullets verified), Phase 3 items annotated Not started (no LSP/explorer/UI code exists); `risks-and-unknowns.md` resolved four Unknowns — storage technology, compiler integration priorities, concept representation, graph-db-vs-indexes)

2026-12-18 (roadmap 2.2 interval-analysis extension — per-edge guard strengthening generalized from `var <cmp> const` to `var <cmp> expr`: the other operand's interval supplies the bound (`x < n` caps `x` at `n.hi - 1`, `x == n + 1` confines `x` to the compound interval), `var <cmp> var` refines both sides against the pre-refinement environment; decision `docs/decisions/interval-analysis.md` updated)

2026-12-15 (roadmap 4.4 plugin sandboxing first slice — scrubbed plugin environment + Unix rlimits per `decisions/plugin-env-and-rlimits.md`; roadmap 2.5 status updated)

2026-12-14

2026-12-13 (roadmap 4.3 first reliability slices — corpus run failure propagation: `collect_metrics` now returns `Result`, so repository-scan failures mark the entry `error` with the IO detail instead of producing an `ok` entry containing only `scan_warnings=1`; `--with-concepts` context/definition load failures (`strata.toml [concepts] paths`, duplicate/missing concept files) likewise fail the entry rather than silently omitting `metrics.concepts`; call-graph metrics now retain `first_seed_error` for failed project-loader seeds; regression coverage exercises an unreadable scan root, a missing concept-definition path, and a missing call-graph seed)

2026-12-13 (roadmap 4.1 eleventh lossless performance batch — B8 digest-skip extension to the remaining `analyze` passes: `entities` gained per-file input digests (`entities` scope — content, compile-command provenance, config provenance, semantic-model cache inputs; unsupported-language files excluded from digest inputs since they produce no entity facts, landing the recorded unsupported-language cache-key skip for this pass); `concepts` gained a whole-pass digest (`concepts` scope — scanned file set+contents, definition files, dataflow evidence, constants provenance, compile_commands ancestors; the fact store and its SQLite `-wal`/`-shm`/`-journal` sidecars excluded as pass outputs); `callgraph` gained a whole-pass digest (`callgraph.analyze` scope keyed by canonical root — scanned file fingerprints plus loader-scope files the scan misses, seeds, C/C++ compile-command fingerprints, variant, config provenance) with `store_call_edges` invalidating the row on every store-backed rewrite; semantic-model cache keys skip reading files in languages without a semantic model; new `entities_skipped`/`concepts_skipped`/`callgraph_skipped` summary fields; verified lossless — warm ripgrep `analyze --with-dataflow --with-callgraph` 18.1s → 0.93s (all passes skipped), a `build.rs` content change invalidated exactly the affected passes, integration tests cover rerun skip + invalidation for all three passes; remaining: B6 re-scoped — every analyze pass now has digest-skip coverage)

2026-12-13 (roadmap 4.1 tenth lossless performance batch — B8 digest-skip incremental: `analyze --with-dataflow` computes each file's dataflow input digest in `par_iter` (`cli::dataflow::file_digest`/`DigestContext` — content bytes, extension, compile-command defines + db path for C/C++, effective project-config provenance string, variant, profile, entity base, cache dir, ordered analysis set, crate version) and skips files whose digest matches the new `input_digests` fact-store table (`FactStore::input_digests`/`put_input_digest`/`delete_input_digest`, keyed `(scope, source)` with the variant folded into the digest value since fact replacement is variant-agnostic); digests record only after a fully successful per-file emit, and every store-backed `emit_file_computation` invalidates the row so `strata dataflow`/`eval` rewrites can never leave a stale skip justification; `summary.dataflow_skipped` reports file×analysis skips in text/`--json`; verified lossless — warm ripgrep fact-store set identical to a fresh cold run (112,666 unique rows excl. `id`/`created_at`, 0 diffs), warm dataflow stage 30.06s → 0.003s (1785 runs → 1785 skipped), a `strata dataflow --db` rewrite of one file invalidated exactly that file's digest (17 runs / 1768 skipped next analyze), total analyze 45.3s → 18.1s warm with entities/concepts now dominant; remaining: B6 re-scoped, unsupported-language cache-key skip, digest-skip for the other analyze passes)

2026-12-13 (roadmap 4.1 ninth lossless performance batch — B7 dataflow compute/store split: `cli::dataflow::run_analysis_inner` no longer touches `FactStore` — a `FactDestination` (`Collect`/`Sink`) gathers `(fact, variant)` pairs while output renders into a buffer; new `compute_file`/`compute_prepared`/`emit_file_computation` API computes analyses per file under `par_iter` (ordered collect) and `analyze --with-dataflow` fans file compute across `par_iter` chunks (128 files) with serial per-file `transact` writes; `strata dataflow`/`eval` route through the same compute→emit pipeline; verified lossless — ripgrep `analyze --with-dataflow` fact store identical excl. `created_at` (114,581 rows), pytest identical modulo pre-existing `use-def-chains` nondeterminism (baseline differs from itself); warm ripgrep dataflow stage 34.55s → 30.19s (debug, 6 cores) — serial emit (~72k inserts) is now co-dominant; remaining: B6 re-scoped, B8 digest-skip, unsupported-language cache-key skip)

2026-12-13 (roadmap 4.1 eighth lossless performance batch — B7 continuation: `corpus run --with-dataflow` now computes per-file CFG lowering + the full analysis set in parallel (`collect_file_dataflow` via `par_iter`) with serial count merges; verified lossless — ripgrep corpus metrics identical excluding runtime/memory (71492 dataflow facts / 3341 graphs), warm dataflow stage 7.66s → 4.37s and total corpus 18.24s → 15.19s; the `strata analyze --with-dataflow` fact-store compute/store split remains open)

2026-12-13 (roadmap 4.1 seventh lossless performance batch — B7 continuation: `rayon` now parallelizes call-graph seed project loads for `strata analyze --with-callgraph` and `corpus run --with-callgraph` (ordered collect, serial fact writes/merge) and concepts per-file profile construction + entity-variant extraction (`compute_file_profiles`/`file_entity_variants` via `par_iter`, serial variant attach/merge); verified lossless — ripgrep `corpus run --with-callgraph --with-dataflow --with-concepts` metrics identical excluding runtime/memory (7966 edges / 71492 dataflow facts / 3251 classifications / 3767 profiles), `c-sample` `concepts --export` byte-identical, fmt warm concepts stage 3.23s → 2.70s; warm ripgrep corpus only 18.75s → 18.26s because dataflow and a generated `.strata/facts.db` scan outlier dominate — remaining: B6 re-scoped, B7 dataflow compute/store split, B8 digest-skip)

2026-12-13 (roadmap 4.1 sixth lossless performance batch — `tree_key` memoization: `ContentCache::tree_key` is now an instance method that memoizes per-file content digests for the cache's lifetime (shared across clones), so overlapping project-loader roots read each file once per run instead of once per seed; call-graph cache keys fold digests under a `tree-digest-v1` scheme marker (pre-change `calls`-kind entries are never reused; file-kind keys unchanged); simulated exact walk on the postgres checkout's 290 C seeds: ~1.44M file reads / ~31 GB per run → ~10.8k reads / ~230 MB — pytest `analyze` A/B neutral as expected (6.6 MB of seed-walk reads); remaining: B6 re-scoped, B7 dataflow compute/store split, B8 digest-skip)

2026-12-13 (roadmap 4.1 fifth lossless performance batch — read-path projection + first parallelism: `load_dataflow_evidence` uses `FactStore::query_index_rows_for_types` (`fact_type IN (...)` projection of index columns + variant — no `data` payload deserialization); `rayon` added per [`decisions/rayon-parallelism.md`](../decisions/rayon-parallelism.md) and `entities::extract_entities` computes per-file products in parallel with serial ordered store writes (analyze `entities` stage 26.4s → 15.2s on ripgrep); warm-run measurement shows dataflow fact compute/store (~70s) is now the dominant remaining cost — B6 session re-scoped, dataflow compute/store split is the next batch)

2026-12-13 (roadmap 4.1 fourth lossless performance batch — default cache + per-kind metrics + analyze timings + store pragmas: `analyze`/`concepts`/`entities` now default to a shared `<root>/target/.strata-cache` artifact cache with `--cache` override, `--no-cache`/`STRATA_NO_CACHE` opt-out, and `STRATA_CACHE_DIR` env override ([`decisions/default-analysis-cache.md`](../decisions/default-analysis-cache.md)); `ContentCache` records per-kind hit/miss counters (`CacheKindStats`) surfaced as `cache_kinds` in `corpus run` metrics; `strata analyze` reports per-pass `stages_ms` in text and `--json` output; `FactStore::open` applies best-effort `journal_mode=WAL` + `synchronous=NORMAL` ([`decisions/fact-store-pragmas.md`](../decisions/fact-store-pragmas.md)) — safe because the store is fully derived)

2026-12-13 (roadmap 4.1 third lossless performance batch — determinism + memoization + cache completion + read-path pushdown: `reaching_definitions` sorts reaching sets by source position (fixes pre-existing `reaching` array-order nondeterminism that made identical-output verification impossible); `frontends::callgraph` memoizes per-file function maps/imports and `project::module_of` gained a reverse index (ripgrep corpus callgraph stage 33.1s → 10.5s cold); `concepts::stage_evidence` hoists Makefile target text expansion out of the per-file loop; `FactStore::insert_with_variant`/`import_facts` derive caller/callee/function/index columns from one JSON parse and skip parsing entirely for column-free fact types; `findings`/`explain --function` and `strata eval` expectation matching push filters into SQL (`function` column, `instr` substring); `ContentCache` gained a `variants` artifact kind plus `Clone`, `concepts` call evidence routes through cached no-define project graphs (`calls-concepts:` key seed), per-file semantic models/entity variants/project call graphs are cached via `ProjectContext::set_cache`, corpus `collect_dataflow`/`collect_callgraph`/`collect_concepts` consume the shared corpus cache, `strata analyze`/`concepts` accept `--cache <dir>` sharing one cache across all phases, and analyze's dataflow+callgraph passes share one plain scan; measured ripgrep `corpus run --with-callgraph --with-dataflow --with-concepts`: ~104s → ~40s cold / ~5.9s fully warm with byte-identical metrics (7966 edges, 71492 dataflow facts, 3250 classifications))

2026-12-13 (roadmap 4.1 second lossless batch — concept/call-graph hot spots: `RustFile::function_node` switched from a whole-tree DFS to `descendant_for_byte_range` (O(depth)); it is queried once per call edge during `call_graph()` variant stamping, which dominated `strata concepts`/`calls`/`analyze --with-callgraph` on large crates; `classify` now hoists lowercased predicate haystacks to once per `EntityProfile` (`LoweredProfile`) instead of once per predicate evaluation; `build_profiles_and_variants` returns the variant map it already computes so `classify_repository` stops recomputing `entity_variants`; measured ripgrep `strata concepts`: ~240s → 56.6s wall with byte-identical classification output)

2026-12-13 (roadmap 4.1 first lossless performance batch — fact-store write batching: `FactStore::transact` (`unchecked_transaction`; commits on return including error results, rolls back on panic) plus `prepare_cached` on the hot `facts`/`search_fts` INSERT and `delete_for_source*` DELETE paths; `cli::dataflow` split into `prepare` + `run_analysis_inner` with new `run_many` sharing parse/CFG/store per file across the analysis set; `cli::analyze::run_dataflow`, `cli::eval`, `cli::entities` (per-file), `cli::concepts::store_classifications`, `cli::calls::store_call_edges`, `cli::buildmodel::store_projects`, and analyze's versions/dependencies stores all write through transactions; measured ripgrep `analyze --with-dataflow --with-callgraph`: 29m13s → 8m28s wall, identical 137,034-fact store modulo pre-existing `reaching` array-order nondeterminism)

2026-12-12 (2D/D6 item 5 first slice — `effect_analysis` resource/effect summaries: per-language call-name vocabularies classify recorded `CallRecord`s into `Io`/`Allocation`/`Lock` kinds (state mutation deferred to the LT2 effect model); direct kinds union over reachable-block sites (bounded `EffectSite` lists), resolved same-scope callees propagate to a fixpoint, deferred contexts summarize but never resolve; `function_effects` facts via `strata dataflow --analysis effect-analysis`, `dataflow.effect-analysis` pass at file scope; decision `docs/decisions/effect-analysis.md`; owed decision records landed for `null-analysis` and keyset-cursor tokens)

2026-12-12 (2G/G1 remainder — keyset cursors for `strata search`/`reach`/`reach --build`: `FactStore::search_keyset_page`/`reachable_keyset_page`/`reachable_build_keyset_page` resume strictly after `SearchCursor {rank,id}`/`ReachCursor {depth,entity}` positions in the deterministic orderings (subquery-wrapped FTS rank; grouped-CTE depth/entity), emitted as `sk:`/`rk:` `page.cursor` tokens; `--cursor` also accepts legacy integer offsets via the unchanged `*_page` offset variants)

2026-12-12 (capability X1 first slice — `uninitialized_uses` definite-assignment analysis: forward may-analysis over `reaching_definitions` reporting uses with no reaching def as `uninitialized_use` facts (`uninitialized`/`possibly uninitialized` certainty); CFG-generic across all eight languages; `dataflow.uninitialized-uses` pass; Rust `is_variable_use` gained `.`/`:` token-tree field-name exclusions; known lowering-approximation noise documented in `docs/decisions/uninitialized-use-analysis.md`)

2026-12-12 (2D/D6 item 4 first slice — `null_analysis` definitely-null reasoning: `ConstValue::Null` records `None`/`null`/`undefined`/`nil`/`null_literal`/`null`/`nullptr` literals in `Definition.value` across all eight CFG lowerings; a forward must-analysis (Var copies inherit, other defs kill, joins intersect) reports `null_use` facts with taint-style `call_context`; `Null` is falsy for `branch_pruning`, `!null` folds under constant propagation, interval analysis maps it to `Top`; maybe-null tracking and Rust `Option` remain out of scope)

2026-12-12 (tsconfig `extends` package specifiers (`@tsconfig/*`) resolve via bounded `node_modules` ancestor lookup — [`decisions/tsconfig-package-extends.md`](../decisions/tsconfig-package-extends.md), Proposed)

2026-12-11 (strata diff canonical build-model domain: `SemanticSnapshot.build_entities` carries `BuildEntityRecord` family-prefixed entities — units/targets/edges/packages/commands/variants/diagnostics — collected from discovered `BuildProject`s in `cli::diff` and diffed via `core::diff::diff_domain("build-model", ...)`; `strata diff` now reports canonical build changes across all nine lowered build systems, not just Makefile targets)

2026-12-12 (night session batch 3 — `reference` facts complete 2E/E2: `Fact::Reference` records non-declaration name occurrences (call targets + import targets as written, with positions) persisted by `strata entities --db` via `SemanticFile::references`, `text` indexed under the `name` column; 2H/H3 metrics gaps closed: `strata corpus run` reports per-entry semantic-artifact cache hit/miss counters and opt-in `--with-concepts` concept-classification profile/classification/verdict-distribution metrics; 2E/E5 build-graph projection slice: `strata reach --build [--dependencies]` traverses persisted `build_edge` facts both directions via `cli::buildmodel::reachable_build` (kind-agnostic adjacency, `build_target` name seeds, depth/limit/cursor/JSON parity with call-graph reach); scoped batch audit `docs/audits/2026-12-12-night-session-3-batch-audit.md` — AUDIT-STORE-001 (stale `entities` pass metadata) resolved in-batch, AUDIT-STORE-002 (`reachable_build` unbounded edge materialization) open/latent)

2026-12-12 (D2 CFG identity first slice — `FunctionGraph::function_id` carries the canonical `function:{file}::{entity}` id via `FunctionGraph::assign_function_id`, stamped in all eight CFG lowerings (deferred contexts keep `None`) and propagated through `interprocedural_summaries` as `InterproceduralSummary::entity` → `function_summary` fact payloads + `--json` output; per `decisions/analysis-orchestration.md` §2)

2026-12-12 (D5 profiles first slice — `core::profiles` defines the named profiles `editor`/`cli`/`ci`/`corpus`/`deep` per `decisions/analysis-orchestration.md` §1; `strata analyze --profile <name>` selects the profile's `--with-dataflow` analysis set (only `editor` narrows today) and records `analysis-profile=<name>` in fact provenance `configuration`)

2026-12-12 (2H/H4 baseline schema extension — `CorpusBaseline`/`BaselineDelta` gain cache hit/miss and concept-classification profile/classification fields so `strata corpus run --baselines` regression diffs cover the H3 metrics gaps; optional serde fields keep older baseline JSON readable)

2026-12-12 (2D/D1 pass-graph slice — `AnalysisPass::depends_on` ordering edges join `invalidation_deps` on the pass contract; `core::passes::pass_order` topologically sorts `PASSES` via Kahn's algorithm with `PassGraphError::{UnknownDependency,Cycle}` contract errors (deterministic, registry-order ties); only real edge today is `concepts → entities`, matching the `producer=entities` invalidation coupling; `strata passes` text output gains a `deps=` column and `--json` exposes the field; scheduler remains open per `decisions/analysis-orchestration.md` §1)

2026-12-12 (2D/D4 consumer slice — `constant_propagation_interprocedural` seeds `value: None` defs paired with exactly one call + one such def per statement from resolved callees' `Const` return cells, with `(block, statement, def)`-position seeds so cloned defs in branch leaves meet correctly; `strata analyze --with-dataflow --profile deep|corpus` selects the mode via an `interprocedural mode` provenance assumption, all other profiles/direct runs stay intraprocedural; per `decisions/analysis-orchestration.md` §3)

2026-12-12 (2F/F2 predicate vocabulary v2 — `EntityProfile::variant` carries the entity's recorded `Variant`; `build_profiles` attaches `entity_variants` by canonical entity id; new `variant_contains` predicate op matches rendered atoms `platform:`/`build-type:`/`cfg:`/`version:` for variant/config applicability; `PREDICATE_VOCABULARY_VERSION` bumped to 2)

2026-12-12 (capability batch — X5 remainder (ruff/eslint ingestion via `ingest_spec`, linters `Likely`), X3 remainder (`strata findings --compare <db>` two-live-store diff), X7 first slice (`core::oracles` + `strata oracles [--store]` model consistency checks → `strata-oracles` diagnostics; decision `docs/decisions/model-consistency-oracles.md`))

2026-12-12 (capability batch — X6 first slice (`FactStore::query_by_type_with_variants` + `core::findings::variant_diff`; `strata findings --variant-diff` reports config-conditional findings; decision `docs/decisions/variant-differential-findings.md`) and X7 remainder (`strata oracles --root <dir>` `file_exists` filesystem-existence oracle over file/semantic_entity/diagnostic paths))

2026-12-12 (capability batch — finding explanation surfaces: X27 `strata explain` provenance/derivation endpoint (`Fact::provenance()` accessor + variant-aware queries), X35 `strata explain-debt` per-family provenance coverage (`core::explain::provenance_debt`), X29 `strata clusters` taint root-cause grouping (`core::findings::taint_source_clusters`); decision `docs/decisions/finding-explanation-surfaces.md`)

2026-12-12 (capability batch — X27/X29 remainders + X2 first slice: canonical `fact:{type}:{key}` `derived_from` scheme (`core::explain::fact_ref`/`positional_ref`/`resolve_links`, `MAX_DERIVED_FROM`=32) with oracle + use-def/uninitialized dataflow premise producers and `strata explain` link resolution; `core::findings::finding_clusters` union-find clustering across taint-source/`(function, variable)`/function causes; `core::deadcode` + `strata dead-code` project dead-code reachability (`main`/test roots over `call_edge`+`call_candidate`); decisions `docs/decisions/finding-derivation-links.md`, `docs/decisions/dead-code-entry-points.md`)

2026-12-12 (capability batch — X7 spec-satisfiability remainder (`core::oracles::dependency_spec_sanity` per-ecosystem plausible-spec check on `dependency_version` facts) and X34 first slice (`strata findings --base <git-ref>` temp worktree + `analyze` base store, `--with-dataflow`/`--with-callgraph` forwarded, CI-gate findings diff))
