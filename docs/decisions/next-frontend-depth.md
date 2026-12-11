# Decision: Next frontend-depth milestone is C/C++, with JS/TS ecosystem work folded into build-model/config

**Status:** Proposed
**Date:** 2026-12-09

## Context and forces

Phase 2C requires evidence-based ordering for frontend depth. State on
2026-12-09:

- **JavaScript/TypeScript:** both frontends exist at Tier 1–3-lite
  (symbols, ESM/`require` imports, project call graphs, CFGs for all data-flow
  analyses). Remaining ecosystem work is mostly *build/config evidence*, not
  frontend depth: `tsconfig.json` detection, `engines`/lockfile integration
  (lockfile versions already land via `strata deps`), `node_modules`
  boundary policy refinement, and the optional TypeScript-Compiler-API
  producer (explicitly deferred — Node tooling must not be a prerequisite).
- **C:** Tier 1–3-lite frontend + call graph + CFGs + `c::preproc`
  per-function variants exist. `compile_commands.json` parsing landed
  (`strata compile-commands`), which the substrate research identified as
  the highest-value portable C/C++ build evidence.
- **C++:** no frontend. The dominant real-world C-family corpus (Linux,
  PostgreSQL, Redis, most systems software) is C++.
- **Java:** no frontend; research recommends it after TypeScript/C++ unless
  corpus evidence changes priority.

`research/frontend-and-search-substrate-options.md` recommends: compile-DB
import before parser expansion (done), tree-sitter for syntax-level C/C++
coverage, optional libclang tier behind compile commands, and each compile
command modeled as a variant context.

## Decision (proposed)

1. **The next frontend-depth milestone is C/C++.** Concretely, in order:
   - **C++ syntax frontend** via `tree-sitter-cpp` covering the C subset
     plus classes, templates (syntax-level), namespaces, and `new`/`delete`
     — lowering into the same `SemanticFile`/CFG/call-graph machinery as
     the C frontend, with documented subset limitations.
   - **Compile-command-driven variants:** `strata dataflow`/`calls` on C/C++
     consume `compile_commands.json` entries so `-D` defines, `-std`,
     include paths, and per-TU flag sets become `Variant` dimensions and
     per-function variant tags (extending `c::preproc`).
   - **Preprocessor strategy decision:** evaluate macro expansion depth —
     start with the existing conditional-variant model plus object-like
     macro *recording* (already partially present via `#define` symbols);
     function-like macro expansion and `#include` resolution improvements
     are a separate recorded decision, not assumed.
   - **Optional libclang spike (research-gated):** only after the
     tree-sitter + compile-DB baseline exists and corpus evidence shows a
     concrete semantic gap (types, template instantiation, real
     preprocessing) that justifies a native dependency. The spike must
     produce facts with toolchain provenance and structured
     backend-unavailable diagnostics.

2. **JS/TS ecosystem completion is not a frontend milestone.** Its
   remaining items (`tsconfig.json` version/module detection, `engines`
   variants, workspace links, node boundary policy) are build-model and
   variant work that lands naturally alongside the canonical
   `BuildProject` model (`canonical-build-model.md`) and variant
   derivation — schedule them there, not as a "frontend" task.

3. **Java stays behind C/C++.** Revisit only if corpus selection or user
   demand changes priority; the tiered shape (tree-sitter-java + optional
   JavaParser/JDT tier) is already recorded in the substrate research.

## Alternatives considered

### Alternative 1: JS/TS ecosystem depth first (literal near-term order)

**Pros:** smallest remaining delta; TS frontend just landed.
**Cons:** most remaining TS work is build-model/config, not frontend; doing
it "as a frontend task" duplicates the canonical-build-model work and
delays the larger C/C++ corpus gap. The near-term doc's ordering predates
the TS frontend landing.

### Alternative 2: Java next

**Pros:** large ecosystem, clear build systems (Maven/Gradle).
**Cons:** research explicitly deprioritizes it; JVM-backed semantic tiers
add toolchain complexity before C/C++ compile-DB evidence is exploited;
C++ covers more of the flagship-corpus surface.

### Alternative 3: Compiler-backed producers first (rust-analyzer/libclang/tspc)

**Pros:** highest semantic fidelity.
**Cons:** substrate research recommends tiered optional producers *after*
build evidence; native toolchains conflict with Strata's
dependency-free baseline; corpus value unproven. Rejected as the *next*
step, retained as a later tier.

## Consequences and trade-offs

### Positive consequences

- Exploits the just-landed `compile_commands.json` importer immediately —
  the research-identified highest-value C/C++ evidence.
- C++ via tree-sitter-cpp reuses the entire existing machinery (semantic
  model, CFG lowering pattern, call-graph resolution, variant tagging).
- Keeps the dependency-free baseline; libclang/tsc stay optional producers.

### Negative consequences

- C++ templates/macros will remain largely unmodeled at Tier 1–3-lite —
  honest `UnsupportedConstruct` diagnostics required, not silent gaps.
- Compile-command consumption needs a variant-mapping design
  (`-D` → feature atoms, `-std` → versions dimension) that must be decided
  before implementation.
- `tree-sitter-cpp` grammar quality for error recovery should be
  fixture-tested early.

### Trade-offs

- Depth over breadth: Java and long-tail languages wait; accepted per
  master-plan principle "depth before surface area."

## Evidence or research links

- `docs/research/frontend-and-search-substrate-options.md` — tiered
  frontend recommendation, compile-DB priority, libclang trade-offs.
- `docs/research/programming-language-landscape.md` — corpus sizing.
- `docs/research/real-world-corpus-projects.md` — C/C++ flagship targets.
- `docs/research/compiler-backed-semantic-extraction.md` — optional
  backend tiering.
- `docs/research/cpp-libclang-semantic-tier.md` — libclang C-API coverage
  evaluation for the gated spike (2026-12-11).
- `docs/planning/near-term-phase-2.md` §2C — the ordering this refines.

## Assumptions and conditions

### Assumptions

- `tree-sitter-cpp` is maintained and covers the C++ grammar surface
  adequately for Tier 1–2 (verify with a fixture spike before committing).
- compile_commands coverage on real C/C++ projects is good enough to be
  the primary variant source (Bear for non-CMake builds is a known gap).

### Conditions for revisiting

- `tree-sitter-cpp` proves unmaintained or too error-prone → fall back to
  C-only depth + libclang spike.
- Corpus pilots show JS/TS projects dominate user value → reorder.
- A concrete consumer (LSP/UI) needs TS type resolution badly enough to
  pull the compiler-backed TS producer forward.

## Related decisions

- [`canonical-semantic-model.md`](canonical-semantic-model.md)
- [`canonical-build-model.md`](canonical-build-model.md)
- [`variant-dimension.md`](variant-dimension.md)
- [`python-variant-agnostic.md`](python-variant-agnostic.md)
- [`typescript-semantic-producer.md`](typescript-semantic-producer.md) —
  proposed adapter boundary for the deferred TS compiler-backed producer

## Evidence basis

Based on the substrate research note, project-status inventory of shipped
frontends/build parsers, and near-term planning doc as of 2026-12-09. This
record proposes sequencing; the first increment — a `frontends::cpp`
Tier 1–2 slice (symbols, imports, call sites, semantic model, shared
`c::preproc` variant tagging; no CFG/call graph yet) — landed the same
day.

## Last updated

2026-12-11
