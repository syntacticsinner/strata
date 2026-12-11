# C/C++ deeper semantic tier: libclang evaluation for a Rust host

## Question

For C/C++ semantic depth beyond the tree-sitter Tier 1–3-lite baseline, is
libclang a viable optional producer for Strata — what does its C API
actually expose for C++, what are its hard limits, and how should a Rust
host integrate it?

## Context

`next-frontend-depth.md` (Proposed) sequences C/C++ depth as: tree-sitter
syntax frontend (done for both C and C++), compile-command-driven variants
(partially done — `compile_commands.json` parsing, `-D`/`include-dirs`
consumption landed), then an **optional libclang spike gated on corpus
evidence** of a concrete semantic gap (types, template instantiation, real
preprocessing). The substrate research recommended "an optional
libclang/Clang tooling-backed tier for translation-unit-aware parsing when
compile commands are available" without evaluating libclang's actual C++
coverage. This note supplies that evaluation so the spike decision is
evidence-based rather than speculative.

## Sources

### libclang overview and stability policy
- Type: Official Clang documentation
- URLs:
  - https://clang.llvm.org/docs/LibClang.html
  - https://clang.llvm.org/doxygen/group__CINDEX.html
  - https://clang.llvm.org/doxygen/Index_8h.html
- Date accessed: 2026-12-11
- Key findings: libclang is "a relatively small API" exposing AST parsing,
  traversal, and source-location mapping; it "will never provide all of the
  information representation stored in Clang's C++ AST." The API policy is
  source and ABI compatibility — `CINDEX_VERSION_MAJOR` stays 0,
  `CINDEX_VERSION_MINOR` bumps on additions; current minor is 64. Clang's own
  tooling guide says "when in doubt LibClang is probably the interface you
  want" for cross-language consumers needing a stable API, but "do not use
  LibClang when you want full control over the Clang AST."

### Translation-unit flags and incomplete-TU semantics
- Type: Official Clang doxygen
- URL: https://clang.llvm.org/doxygen/group__CINDEX__TRANSLATION__UNIT.html
- Date accessed: 2026-12-11
- Key findings: `CXTranslationUnit_DetailedPreprocessingRecord` records all
  macro definitions and instantiations (costs memory/time). `Incomplete`
  suppresses end-of-TU semantic analysis including instantiation of
  implicitly-instantiated function templates — useful for header/PCH parsing
  but must NOT be set for fact extraction.

### libclang C++ coverage gaps (primary + community evidence)
- Type: LLVM source, open PR, community write-ups
- URLs:
  - https://github.com/llvm/llvm-project/pull/67928 (open as of 2026-03-26)
  - https://discourse.llvm.org/t/libclang-diagnostics-not-reported-for-template-instantiations/38716
  - https://atilaoncode.blog/2018/11/13/libclang-not-as-great-as-i-thought/
  - https://github.com/llvm/llvm-project/blob/main/clang/tools/libclang/CXType.cpp
- Date accessed: 2026-12-11
- Key findings:
  - Function template instantiations are not visited as children of
    `FunctionTemplateDecl` (open upstream PR; affects rust-bindgen).
    Template-instantiation diagnostics are not reported.
  - Template-argument access is partial: `clang_Type_getTemplateArgumentAsType`
    only returns *type* arguments — value/non-type template arguments are
    unreachable through the documented API (community workaround: token
    scanning). `CXTemplateArgumentKind` exists but coverage of value kinds
    (Integral, Expression, Pack) through cursors is thin.
  - Template parameter naming can degrade to `type-parameter-N-M` spellings
    in some dependent contexts.
  - libclang exposes what its authors needed; entities outside that set are
    absent or lossy. clangd deliberately bypasses libclang and uses the Clang
    C++ AST directly because of these limitations — but clangd is a full LSP
    service, not an embeddable library tier.

### Rust bindings
- Type: crates.io registry
- URLs:
  - https://crates.io/crates/clang-sys (v1.9.1, updated 2026-07-29)
  - https://docs.rs/crate/clang-sys/latest
- Date accessed: 2026-12-11
- Key findings: `clang-sys` provides Rust FFI bindings for libclang with
  per-version Cargo features (`clang_3_5` … `clang_20_0`; note Clang 15.0
  introduced a breaking `EntityKind` enum change requiring `clang_15_0`+).
  The `runtime` feature + `libloading` enables **dynamic loading of a system
  libclang at runtime** — no link-time or build-time dependency on Clang.
  `clang-rs` offers an idiomatic wrapper on top.

### Compile-command integration context
- Type: Project observation cross-checked against external docs
- URLs:
  - https://clang.llvm.org/docs/JSONCompilationDatabase.html (cited in
    substrate note, 2026-12-08)
- Date accessed: 2026-12-11
- Key findings: libclang's `clang_parseTranslationUnit2` accepts argv-style
  command lines, so Strata's existing `CompileEntry` model
  (`compile_commands.json` → args + include dirs + defines) maps directly
  onto TU construction. Multiple compile commands per file = multiple TUs =
  natural variant contexts, matching `variant-dimension.md`.

## Conclusion

**libclang is a viable optional Tier-4 producer for C/C++, with explicit and
bounded coverage — it is the right next experiment, not a foundation.**

1. **Fit is good.** libclang's stable C API, cursor-based AST traversal,
   `CXType`/`CXCursor` model, and argv-based TU construction align with
   Strata's needs: extract symbols, resolved call expressions
   (`CXCursor_CallExpr` with `clang_getCursorReferenced` for callee
   resolution), type spellings, and preprocessor records from real
   translation units. `clang-sys`'s runtime/dynamic-loading feature means
   Strata can ship without a Clang build dependency and degrade gracefully
   when libclang is absent — matching the optional-producer pattern already
   established for plugins and compiler-backed frontends.

2. **Coverage ceiling is real and must be documented, not hidden.**
   libclang will not expose: template instantiations as traversable
   entities, non-type/value template arguments reliably, full macro
   expansion semantics (only with `DetailedPreprocessingRecord`, at cost),
   or the complete Clang AST (by design). For Strata's evidence-first
   model this is acceptable: the producer emits *additional* facts with
   toolchain provenance, tagged `possible`/lower certainty where the API
   is lossy, and reports `UnsupportedConstruct`-style limitations rather
   than silently approximating.

3. **clangd is not a substitute.** clangd is a language-server process
   (LSP), not a library; extracting facts would mean driving LSP queries
   per entity — editor-shaped, lossy, and heavyweight. libclang remains the
   correct embedding interface. (clangd's `textDocument/ast` extension
   exposes richer AST dumps but is LSP-bound and nonstandard.)

4. **Invocation model:** one TU per `CompileEntry` variant. Strata already
   parses `compile_commands.json` and derives `-D`/include-dir variants;
   libclang consumes the same argv. Files without compile commands fall
   back to tree-sitter-only (documented limitation), or optionally a
   best-effort TU with discovered include paths — a decision for the spike,
   not assumed here.

5. **Sequencing confirmed:** this evidence supports
   `next-frontend-depth.md`'s ordering — tree-sitter + compile-DB baseline
   (largely landed) first, libclang spike only when corpus measurement shows
   a concrete semantic gap that syntax-level analysis cannot close
   (candidate gaps: real preprocessing effects on call graphs, resolved
   overloads, type-aware receiver calls — all currently documented as
   unresolved in `cpp_project`).

## Caveats and limitations

- libclang version skew: Strata must record the libclang/Clang version per
  fact batch (provenance) and handle `CXIndex` API differences across the
  clang_3_5…clang_20_0 feature range; the `runtime` loading feature helps
  but version-gated API calls still need care.
- Parse cost: full semantic TUs are far more expensive than tree-sitter
  parses; requires the same budget/caching discipline as other producers.
- Generated files and missing dependencies will produce incomplete or
  erroneous TUs — diagnostics must be surfaced as known-unknowns, not
  treated as clean parses.
- Community reports of template-argument and spelling degradation are from
  2018; current clang may have improved some paths, but the structural
  omissions (instantiation traversal, value template args) are confirmed by
  still-open upstream work as of 2026-03.
- `clang-sys` is Apache-2.0 and widely used (385M+ downloads), but adding it
  as a dependency is a build decision for the spike, not made here.

## Assumptions

- The optional-producer pattern (subprocess or in-process FFI behind a
  capability-gated boundary) is acceptable; libclang could be used either
  in-process via `clang-sys` or out-of-process via a small helper — the
  spike should evaluate both, preferring in-process for simplicity unless
  crash isolation argues otherwise (libclang is generally stable in-process,
  as evidenced by cquery/ycmd usage).
- Corpus pilots (Linux `src/backend/utils`, caddy, fmt per
  `corpus/manifest.toml`) provide the semantic-gap evidence that gates the
  spike.

## Project consequence

- Backlog row "Should C/C++ prioritize compile DB import before parser
  expansion?" can move to **Answered**: compile-DB import landed first
  (per decision), and this note completes the libclang evaluation —
  recommendation: proceed to a bounded spike only on corpus evidence,
  emitting provenance-tagged facts with documented coverage limits.
- No new decision record drafted: `next-frontend-depth.md` already contains
  the libclang-spike gate; this note is added to its evidence links. If the
  spike proceeds, a dedicated decision record for the producer boundary
  (in-process FFI vs subprocess) should be drafted at that point.
- `risks-and-unknowns.md` "Compiler integration instability" is partially
  informed: libclang's stable-C-API policy is materially lower-risk than
  Clang C++ internals, but version skew and coverage ceilings remain —
  recorded here rather than editing the risk entry (no status change).

## Date

2026-12-11

## Related decisions

- [`../decisions/next-frontend-depth.md`](../decisions/next-frontend-depth.md)
- [`../decisions/compile-command-variants.md`](../decisions/compile-command-variants.md)
- [`../decisions/plugin-runtime.md`](../decisions/plugin-runtime.md)
- [`../decisions/variant-dimension.md`](../decisions/variant-dimension.md)
- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)
