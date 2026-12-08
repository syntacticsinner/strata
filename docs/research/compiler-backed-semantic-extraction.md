# Compiler-backed semantic extraction options for Strata

## Question

Which compiler- or language-tool-backed extraction paths should Strata evaluate for long-term semantic depth, and how should those backends feed Strata's canonical model without becoming unstable core dependencies?

## Context

Strata's near-term frontends are tree-sitter-based and intentionally approximate. Long-term goals include resolved references, types, macros/templates, generated code, variants, and deeper analyses. Prior art shows that compiler/tool APIs differ sharply by language: some expose stable semantic models, some expose JSON/documentation exports, and some require build integration. This note checks concrete extraction options before planning compiler-backed frontends.

## Sources

### Rust: rustdoc JSON and rust-analyzer
- Type: Official documentation/source discussion
- URLs:
  - https://docs.rs/about/rustdoc-json
  - https://doc.rust-lang.org/rustdoc/unstable-features.html
  - https://rust-lang.github.io/rfcs/2963-rustdoc-json.html
  - https://rust-analyzer.github.io/book/contributing/architecture.html
- Date accessed: 2026-12-08
- Key findings:
  - `rustdoc --output-format json` emits structured crate documentation/types; docs.rs hosts JSON output for crates and notes `format_version` must be checked because output is versioned and may be built by older rustdoc.
  - Rustdoc JSON is unstable/experimental and oriented around documented/public items; it is useful for crate/dependency semantics but not a complete source-body fact stream.
  - rust-analyzer separates input state from derived semantic state and keeps low-level types non-serializable by design; consumers needing stable snapshots must define their own serialization boundary.
  - rust-analyzer/rustdoc JSON are complementary: rust-analyzer is interactive/incremental; rustdoc JSON is a batch artifact for public API/type/documentation facts.

### Go: `go/types`, `go/analysis`, and related packages
- Type: Official Go package documentation
- URL: https://pkg.go.dev/go/analysis@master
- Date accessed: 2026-12-08
- Key findings:
  - `go/analysis` defines a modular static-analysis framework with `Analyzer`, `Pass`, diagnostics, facts, prerequisites, and serializable facts for cross-package analysis.
  - The `Analyzer` model separates horizontal dependencies (`Requires`, same package) from vertical dependencies (`FactTypes`, across packages), which is directly relevant to Strata's analysis-pass contract.
  - Related packages such as `go/types`, `go/packages`, `go/ssa`, and `go/callgraph` provide type checking, loading, SSA, and call graphs.
  - Go's toolchain model makes compiler-backed extraction more practical than in many languages because package loading and type info are first-class APIs.

### C/C++: compile database and libclang
- Type: Official Clang documentation
- URLs:
  - https://clang.llvm.org/docs/JSONCompilationDatabase.html
  - https://clang.llvm.org/docs/LibClang.html
- Date accessed: 2026-12-08
- Key findings:
  - `compile_commands.json` records exact per-translation-unit commands, working directories, files, arguments, and outputs; multiple entries for the same file represent different configurations.
  - libclang exposes a C API for parsing translation units, traversing AST cursors, and mapping source locations; it is more stable/tool-oriented than Clang internals.
  - Compile databases are the prerequisite for accurate C/C++ preprocessing, include resolution, macros, and variant extraction.

### Python: Pyright and ty
- Type: Official project documentation
- URLs:
  - https://microsoft.github.io/pyright/
  - https://github.com/microsoft/pyright/blob/main/docs/getting-started.md
  - https://docs.astral.sh/ty/
  - https://docs.astral.sh/ty/type-checking/
- Date accessed: 2026-12-08
- Key findings:
  - Pyright is a full-featured static type checker and language server for Python with configurable environments, imports, stubs, and diagnostics.
  - Pyright emphasizes incremental/watch-mode checking and rich type-checking coverage for modern Python typing features.
  - `ty` is a Rust-based Python type checker/language server with fine-grained incremental analysis, configurable rules, project discovery, and watch mode.
  - Python semantic extraction should treat type checkers as optional producers because Python remains dynamic and type information may be absent or partial.

### TypeScript/JavaScript: TypeScript Compiler API/VFS
- Type: Official TypeScript documentation/wiki
- URLs:
  - https://github.com/microsoft/TypeScript/wiki/Using-the-Compiler-API
  - https://www.typescriptlang.org/dev/typescript-vfs/
  - https://www.typescriptlang.org/tsconfig/
- Date accessed: 2026-12-08
- Key findings:
  - The TypeScript Compiler API exposes `Program`, `CompilerHost`, `SourceFile`, diagnostics, module resolution, emit, and language-service-like operations.
  - TypeScript VFS supports self-contained virtual compiler environments, useful for controlled analysis.
  - The API is version-sensitive; the current wiki warns TypeScript 7.1 will have a different API.
  - A compiler-backed TS producer should be an optional adapter behind Strata's canonical semantic model, not the only way to parse TS/JS.

### Java/.NET: JavaParser/JDT/javac and Roslyn
- Type: Official documentation/API references
- URLs:
  - https://javaparser.org/getting-started.html
  - https://learn.microsoft.com/en-us/dotnet/csharp/roslyn-sdk/get-started/semantic-analysis
  - https://learn.microsoft.com/en-us/dotnet/csharp/roslyn-sdk/compiler-api-model
- Date accessed: 2026-12-08
- Key findings:
  - JavaParser provides AST/symbol/type-resolution APIs but requires type-solver/classpath configuration.
  - Roslyn exposes a compiler pipeline model: syntax trees, declarations/symbols, semantic models, and emit; semantic models answer name/type questions in compilation context.
  - Compiler-platform APIs are powerful but ecosystem/toolchain-specific; they should be adapters rather than core assumptions.

## Conclusion

### Recommended long-term strategy

Use **tiered compiler-backed producers** rather than a single compiler-integration architecture:

1. **Keep tree-sitter/syntax frontends as the universal baseline.**
   They provide coverage, error tolerance, incremental parsing, and graceful degradation when builds/toolchains are unavailable.

2. **Add build-evidence producers before deep compiler semantics.**
   Compile databases, manifests, lockfiles, `tsconfig`, `pyrightconfig`, Cargo metadata, and CMake presets should feed variants and file/target mappings before expensive semantic extraction.

3. **Add compiler-backed semantic producers per language where the API is stable enough.**
   Priority candidates based on practicality:
   - **Go:** `go/types`/`go/packages`/`go/analysis`-style extraction is highly promising because Go's toolchain exposes package/type/analysis APIs directly.
   - **Rust:** rustdoc JSON for public API/type/documentation facts; rust-analyzer-style internals only through a replaceable adapter if needed.
   - **C/C++:** libclang + `compile_commands.json` for translation-unit-aware parsing and AST facts.
   - **TypeScript:** TypeScript Compiler API/VFS behind an optional adapter, with explicit API-version pinning.
   - **Python:** Pyright/ty or Python `ast`/`symtype`-style producers as optional semantic layers; do not require type checking for baseline coverage.
   - **Java/.NET:** JavaParser/JDT/javac or Roslyn-style semantic APIs only after build-model support exists.

4. **Normalize into Strata facts, not compiler ASTs.**
   Compiler backends should emit canonical entities, references, types, diagnostics, variants, provenance, and mappings. They must not leak compiler-specific AST shapes into the core.

5. **Version every backend boundary.**
   Compiler/tool versions, flags, working directory, target, environment, package versions, and output schema versions are part of provenance and cache keys.

### What Strata should not do

- Do not make rustc/clang/tsc/javac a mandatory dependency for basic analysis.
- Do not treat compiler output as ground truth without recording toolchain/version/configuration.
- Do not attempt to reimplement full compiler semantics in tree-sitter frontends.
- Do not let unstable APIs (rustdoc JSON, TypeScript 7 transition, compiler internals) become canonical schemas.
- Do not assume one semantic snapshot format fits all languages; preserve language-specific extensions.

## Caveats and limitations

- Compiler APIs are version-sensitive and may change; rustdoc JSON and TypeScript APIs are explicitly unstable or in transition.
- Build-integrated extraction can be expensive and may fail on incomplete/generated/missing dependencies.
- Public API exports such as rustdoc JSON omit private/body-level details needed for some analyses.
- Type checkers may require dependency installation, stubs, or environment configuration.
- Semantic snapshots can become large; storage/query design must decide what is persisted versus recomputed.
- Some compiler ecosystems provide facts only through processes/services rather than stable libraries.

## Assumptions

- Strata's long-term differentiator is cross-language evidence and concepts, not replacing every compiler frontend.
- Optional high-fidelity producers are acceptable if provenance and trust levels are explicit.
- Build evidence and variants will be mature before compiler-backed extraction is broadly adopted.
- The canonical semantic model can absorb compiler facts without becoming a universal IR.

## Project consequence

- Add compiler-backed extraction candidates to `long-term-vision.md` and `research-backlog.md`.
- Prioritize Go and C/C++ compile-database-backed extraction experiments after near-term contracts stabilize.
- Treat rustdoc JSON as a Rust dependency/public-API producer, not a complete Rust semantic frontend.
- Keep TypeScript compiler integration optional and version-pinned.
- Require every compiler-backed producer to emit schema-versioned Strata facts with toolchain provenance.

## Date

2026-12-08

## Related decisions

- [`../decisions/no-universal-ir.md`](../decisions/no-universal-ir.md)
- [`../decisions/canonical-semantic-model.md`](../decisions/canonical-semantic-model.md)
- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)
- [`../decisions/variant-dimension.md`](../decisions/variant-dimension.md)

## Related planning documents

- [`../planning/long-term-vision.md`](../planning/long-term-vision.md)
- [`../planning/mid-term-phase-3-4.md`](../planning/mid-term-phase-3-4.md)
- [`../planning/research-backlog.md`](../planning/research-backlog.md)
- [`frontend-and-search-substrate-options.md`](frontend-and-search-substrate-options.md)
- [`../architecture/frontend-model.md`](../architecture/frontend-model.md)
