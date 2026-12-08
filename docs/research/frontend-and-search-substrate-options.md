# Frontend options for TypeScript, Java, C/C++, and search substrate

## Question

Which external frontend and search technologies should near-term planning prioritize for TypeScript/JavaScript depth, Java, C/C++, and SQLite-backed search/graph queries?

## Context

Strata currently uses Rust tree-sitter frontends and a shared canonical `SemanticFile`. The near-term plan recommends TypeScript/package-aware JavaScript first, then C/C++ depth, and leaves Java as a later language decision. Storage/query work is approaching the point where text search, graph traversal, and structured results need a deliberate substrate. This note checks the practical trade-offs among tree-sitter grammars, compiler/language-server-backed extraction, compile databases, libclang, and SQLite FTS5/recursive queries.

## Sources

### Tree-sitter
- Type: Official documentation
- URL: https://tree-sitter.github.io/tree-sitter/
- Date accessed: 2026-12-08
- Key findings:
  - Tree-sitter is a parser generator and incremental parsing library for concrete syntax trees.
  - It is designed to be general, fast enough for per-keystroke parsing, robust to syntax errors, and dependency-free at runtime.
  - Official parser list includes TypeScript, JavaScript, Java, C, C++, and Rust.

### TypeScript compiler API and VFS
- Type: Official TypeScript documentation/wiki
- URLs:
  - https://github.com/microsoft/TypeScript/wiki/Using-the-Compiler-API
  - https://www.typescriptlang.org/dev/typescript-vfs/
  - https://www.typescriptlang.org/tsconfig/
- Date accessed: 2026-12-08
- Key findings:
  - The TypeScript Compiler API provides `Program`, `CompilerHost`, and `SourceFile` objects; programs can produce diagnostics and emit declarations.
  - TypeScript VFS can create self-contained compiler environments, run programs, emit files, and use language-service/editor APIs.
  - `tsconfig.json` controls module resolution, paths, package exports/imports, JSX, strictness, target, and many semantic settings.
  - The current wiki warns that the documented API describes TypeScript 6.0 and earlier and that TypeScript 7.1 will have a different API.

### Java frontend options
- Type: Official project documentation and API references
- URLs:
  - https://github.com/tree-sitter/tree-sitter-java
  - https://javaparser.org/getting-started.html
  - https://www.javadoc.io/static/com.github.javaparser/javaparser-core/3.27.0/com/github/javaparser/resolution/TypeSolver.html
  - https://www.javadoc.io/static/com.github.javaparser/javaparser-core/3.27.0/com/github/javaparser/resolution/SymbolResolver.html
- Date accessed: 2026-12-08
- Key findings:
  - `tree-sitter-java` is a maintained grammar for Java with Rust bindings.
  - JavaParser is a Java library for parsing, AST manipulation, and symbol/type resolution; its `TypeSolver`/`SymbolResolver` APIs resolve symbols and types but require configuring type solvers and dependencies.
  - JavaParser's strength is semantic resolution; its cost is JVM/toolchain integration and setup complexity.

### C/C++ compile database and libclang
- Type: Official Clang documentation
- URLs:
  - https://clang.llvm.org/docs/JSONCompilationDatabase.html
  - https://clang.llvm.org/docs/LibClang.html
  - https://clang.llvm.org/doxygen/group__CINDEX.html
- Date accessed: 2026-12-08
- Key findings:
  - `compile_commands.json` records per-translation-unit compile commands, working directories, files, arguments/command, and output paths.
  - Multiple command objects may exist for the same file when configurations differ, making it naturally variant-aware.
  - libclang exposes a stable-ish C API for parsing translation units, traversing AST cursors, and mapping source locations; it is less complete than Clang's C++ AST but designed for tools.
  - CMake can export compile databases; Bear can intercept compiler calls for some non-CMake builds; Bazel needs a dedicated extractor.

### SQLite search and graph queries
- Type: Official SQLite documentation
- URLs:
  - https://sqlite.org/fts5.html
  - https://www.sqlite.org/lang_with.html
- Date accessed: 2026-12-08
- Key findings:
  - FTS5 is an SQLite virtual table module for full-text search with MATCH, phrase, prefix, NEAR, boolean, ranking, highlighting, snippet, external-content, and contentless table modes.
  - FTS5 tokenizers include `unicode61`, `ascii`, `porter`, and `trigram`; trigram supports substring-style matching beyond ordinary token boundaries.
  - SQLite supports recursive common table expressions for hierarchical or recursive tree/graph queries.

## Conclusion

### TypeScript/JavaScript

Use a **tiered frontend** rather than choosing only one parser:

- **Tier 0:** extend the existing JavaScript tree-sitter frontend for syntax-level symbols/imports/calls and partial CFG support.
- **Tier 1:** add `tree-sitter-typescript`/`tsx` for TypeScript and TSX syntax coverage without requiring a Node toolchain.
- **Tier 2:** add an optional compiler-backed adapter using the TypeScript Compiler API or language service for resolved imports/exports, type-aware call targets, package resolution, and diagnostics.
- **Build-model layer:** parse `tsconfig.json`, `package.json`, lockfiles, and workspace metadata as variants/configuration inputs rather than hard-coding module rules into the frontend.

Rationale: tree-sitter matches Strata's dependency-free, error-tolerant, incremental model and existing frontend architecture. The TypeScript Compiler API is the highest-fidelity option for semantics, but it introduces a Node/TypeScript toolchain boundary and API-version churn. Keeping it behind a producer/plugin boundary preserves Strata's canonical model and lets syntax-only mode remain useful.

### Java

If Java is selected after TypeScript/C++:

- Use `tree-sitter-java` for the default syntax-level frontend.
- Treat JavaParser/JDT/javac-backed extraction as an optional semantic tier for resolved types, overloads, inheritance, annotations, and build-aware symbol resolution.
- Do not make JVM setup a prerequisite for basic Java syntax coverage.

### C/C++

Prioritize **build evidence before parser depth**:

- Implement `compile_commands.json` import and normalization first.
- Use tree-sitter-C/C++ for syntax-level coverage where no compile database exists.
- Add an optional libclang/Clang tooling-backed tier for translation-unit-aware parsing when compile commands are available.
- Model each compile command as a variant/configuration context; do not collapse different flag sets into one file-level analysis.

Rationale: C/C++ correctness depends heavily on preprocessing, include paths, defines, standards, and compiler flags. `compile_commands.json` is the most practical portable evidence source. libclang is more stable and tool-oriented than full Clang internals, but still adds native/toolchain complexity.

### Storage/search

SQLite remains sufficient for the next storage/search increment if fact families are normalized deliberately:

- Use ordinary tables for entity/reference/diagnostic/build facts that need joins and traversal.
- Use FTS5 for symbol names, file paths, snippets, and eventually content search; consider trigram only after measuring substring-search needs.
- Use recursive CTEs for bounded graph traversals such as callers/callees, imports, build dependencies, and concept evidence.
- Keep JSON payloads for rich/variant-specific fields until query patterns justify normalization.

Do **not** introduce a separate graph database or search service yet. The current risk is schema/query design, not SQLite throughput.

## Caveats and limitations

- TypeScript Compiler API and language-service behavior are version-sensitive; TypeScript 7 API changes are explicitly warned about.
- Tree-sitter grammars provide syntax trees, not semantic resolution; all call/type/import resolution remains Strata's responsibility or an optional backend's job.
- JavaParser symbol resolution requires correct classpath/type-solver setup; real projects may need Maven/Gradle/build integration.
- libclang coverage depends on compile database quality and translation-unit completeness; it will not magically resolve missing generated files or dependencies.
- FTS5 trigram indexes increase storage/write cost; they should be added only for measured substring-search requirements.
- Recursive CTEs are powerful but can be expensive or hard to bound; query APIs need depth/node/edge limits.
- These findings do not decide the Java frontend; they only define the likely shape if Java is chosen.

## Assumptions

- Strata's near-term priority remains broad useful coverage with explicit uncertainty, not compiler-perfect semantics.
- Rust remains the core implementation language.
- Optional language/toolchain adapters are acceptable if they are isolated and provenance-tagged.
- SQLite remains the default fact store until measurements justify otherwise.

## Project consequence

- Update `near-term-phase-2.md` so TypeScript depth is explicitly tiered: JS/TS syntax via tree-sitter, package/build-model evidence, optional compiler-backed semantic producer.
- Add `compile_commands.json` importer before C/C++ parser expansion.
- Add search/graph query design tasks: normalized entity/reference tables, FTS5 symbol/content indexes, bounded recursive traversals, and structured query payloads.
- Keep Java behind TypeScript and C/C++ unless corpus evidence changes priority.
- Record frontend tier, toolchain requirements, and unsupported constructs in provenance/diagnostics.

## Date

2026-12-08

## Related decisions

- [`../decisions/no-universal-ir.md`](../decisions/no-universal-ir.md)
- [`../decisions/canonical-semantic-model.md`](../decisions/canonical-semantic-model.md)
- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)
- [`../decisions/variant-dimension.md`](../decisions/variant-dimension.md)

## Related planning documents

- [`../planning/near-term-phase-2.md`](../planning/near-term-phase-2.md)
- [`../planning/integration-contracts.md`](../planning/integration-contracts.md)
- [`../research/programming-language-landscape.md`](programming-language-landscape.md)
- [`../research/code-intelligence-interchange-schemas.md`](code-intelligence-interchange-schemas.md)
