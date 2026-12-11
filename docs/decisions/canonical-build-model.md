# Decision: Canonical build-project model above the per-system parsers

**Status:** Accepted
**Date:** 2026-12-09

## Context and forces

Strata now parses six build-system surfaces — Makefile (`BuildModel`),
Cargo.toml (`CargoModel`), CMakeLists.txt (`CMakeModel`), CMakePresets.json,
meson.build (`MesonModel`), package.json (`PackageModel`), and
compile_commands.json (`CompileDatabase`) — each into its own native model.
Consumers (concepts, variants, generated artifacts, workflows, UIs, plugins)
currently consume whichever native model exists, so cross-build-system
questions ("what produces this artifact?", "which targets depend on this
source?", "what packages does this project declare?") cannot be asked
uniformly.

`integration-contracts.md` §7 and roadmap 2B/B1 call for a canonical
`BuildProject` layer that all parsers lower into, preserving native details
in extensions per `no-universal-ir`. The risk is lowest-common-denominator
flattening: the canonical layer must carry shared structure without losing
what each build system uniquely knows.

## Decision (proposed)

### 1. New module `core::build::project`

A canonical model, versioned (`BUILD_MODEL_SCHEMA_VERSION`), serde-serializable,
deterministic (sorted/deduped collections):

```text
BuildProject
  id            # canonical project/workspace id, e.g. "cargo:app/" or "cmake:build/"
  kind          # cargo-workspace | cargo-package | cmake | meson | npm | make | compile-db | unknown
  root          # repo-relative root directory
  name/version  # display metadata where declared
  members       # Vec<BuildUnit> (workspace members, subdirs, workspaces)
  targets       # Vec<CanonicalTarget>
  edges         # Vec<BuildEdge>
  packages      # Vec<CanonicalPackage>  (declared deps, all ecosystems)
  commands      # Vec<BuildCommand>      (tools invoked, incl. generators)
  variants      # Vec<VariantSource>     (conditions → variant constraints)
  diagnostics   # Vec<Diagnostic>        (unsupported/over-approximated)
  extensions    # BTreeMap<String, Value> # native-model payload per parser
```

```text
CanonicalTarget
  id            # "build-target:<project>:<name>" style canonical id
  name, kind    # lib | bin | test | bench | example | custom | phony |
                # script | artifact | unknown
  sources       # repo-relative inputs (best-effort; may be empty)
  outputs       # produced artifacts/paths
  required_features / conditions  # gating → Variant constraints
  commands      # indices/ids into BuildProject.commands
```

```text
BuildEdge
  kind          # depends_on | generates | consumes | provides
  from, to      # canonical target/artifact/package ids
  conditions    # optional Variant constraints on the edge
```

```text
CanonicalPackage
  name, package # local name vs real package name (renames)
  kind          # normal | dev | build | peer | optional-meta
  spec          # verbatim spec string + spec_kind (semver/protocol/tag)
  source        # registry | path | git | workspace | bundled | unknown
  resolved_version  # Option — from lockfiles/deps detection when known
  purl          # Option — PURL when ecosystem mapping is known
```

```text
BuildCommand
  tool, argv_template, working_dir, produces/consumes artifact ids,
  conditions → Variant
```

```text
VariantSource
  dimension     # platform | build_type | features | versions | custom
  expression    # the native condition text (cfg predicate, cmake if,
                # go:build expr, package engines range, preset name)
  variant       # the Variant constraint it contributes
  origin        # which parser/file produced it (provenance)
```

### 2. Lowering, not rewriting

- Each existing parser keeps its native model and gains a `lower()` (or
  `to_canonical()`) function producing `BuildProject` fragments.
- Native detail that has no canonical home goes into `extensions`
  (`"cargo.profiles"`, `"cmake.generator_expressions"`, ...), consistent
  with `no-universal-ir`.
- A `BuildProject::merge()` composes fragments from multiple manifests in
  one tree (e.g. Cargo workspace + Makefile wrapper + compile_commands).
- Lowering is pure and deterministic; parse diagnostics flow through
  unchanged.

### 3. Per-parser mapping (first slice)

| Parser | Canonical targets | Canonical packages | Variant sources |
|---|---|---|---|
| Makefile | targets + pattern-rule inferred targets (`phony`, `custom`) | — | target-specific vars, conditionals (already arm-selected) |
| Cargo.toml | lib/bin/example/test/bench targets + `required-features` gating | dependencies (normal/dev/build, target-specific, optional) + `[patch]` | `cfg(target)` tables → platform/features; features |
| CMakeLists | executable/library/custom targets + properties | — (external `find_package` deps → `CanonicalPackage source: unknown`) | `if()` conditions, `option()`/cache vars, genex results |
| CMakePresets | — (configure/build/test invocations → `BuildCommand`) | — | preset `cacheVariables`, generator, platform/toolset |
| meson.build | executables/libraries/jars/custom_targets | `dependency()` refs | `option()` values, `get_option()` |
| package.json | scripts → `BuildCommand`; bins/exports metadata | four dep sections + workspaces | `engines`, conditional `exports` resolution |
| compile_commands.json | per-entry compile commands → `BuildCommand` | — | `-D` flags → features/versions dims |

### 4. Fact families (deferred to a follow-up slice)

`build_project`, `build_target`, `build_edge`, `package_dependency` facts
with the standard provenance envelope. Not part of this decision's first
implementation.

### 5. Rules

- The canonical model is a *projection* of native parses; native models
  remain authoritative for parser-specific detail.
- Every `lower()` must be total: unmodelable constructs produce
  `diagnostics`, never silent drops (extends the existing build-parser
  diagnostics rule).
- Canonical ids must be stable within a snapshot and use `/`-separated
  repo-relative paths.
- Variant contributions record their origin expression so consumers can
  audit where a constraint came from.
- No build-script execution; parsing only (sandboxing rules unchanged).

## Alternatives considered

### Alternative 1: Pick one build system as canonical (e.g. CMake everywhere)

**Pros:** simpler.
**Cons:** most projects don't use CMake; makes Strata useless for Cargo/npm
projects — violates shared-concepts-not-lowest-common-denominator.

### Alternative 2: Keep per-system models and teach each consumer all six

**Pros:** no new abstraction.
**Cons:** every consumer (concepts, diff, UI, plugins, workflows)
reimplements six lowerings; guarantees divergence — the exact problem the
semantic model solved for languages.

### Alternative 3: Full unified IR including recipes/commands semantics

**Pros:** maximum expressiveness.
**Cons:** drifts toward universal-IR territory; recipes are strings today
and command semantics differ wildly; keep commands as opaque templates
with artifact edges instead.

## Consequences and trade-offs

### Positive consequences

- Concepts, diff, query, plugins, and future workflow modeling consume one
  build vocabulary.
- Package/dependency facts get a canonical home feeding the supply-chain
  research direction (PURL boundary).
- Variant sources become enumerable per project — feeds `strata.toml`
  `[analysis] default_variant` and variant-aware queries.

### Negative consequences

- A new module + six `lower()` implementations is real work; ordering
  matters (Makefile/Cargo first since they have the richest models).
- Canonical target ids need a collision/disambiguation story for
  same-named targets across subdirectories (mitigate: include project id
  prefix).
- Two models per parser (native + canonical) can drift; mitigated by
  lowering tests per parser.

### Trade-offs

- Canonical layer is deliberately shallow on command semantics (opaque
  argv templates) to avoid a DSL trap; richer command modeling waits for a
  concrete consumer (workflow model, LT5).

## Evidence or research links

- `docs/research/ecosystem-dependency-and-supply-chain-modeling.md` —
  package/dependency fact requirements (PURL, SBOM adapters).
- `docs/research/code-intelligence-interchange-schemas.md` — external
  build/index formats stay adapters.
- `docs/decisions/no-universal-ir.md`, `docs/decisions/variant-dimension.md`.
- `docs/planning/integration-contracts.md` §7; roadmap 2B/B1–B5.

## Assumptions and conditions

### Assumptions

- Native parser models remain the authoritative detail layer.
- A shallow canonical layer is sufficient for near-term consumers
  (concepts evidence, diff, queries); deep command semantics are not yet
  needed.

### Conditions for revisiting

- Workflow/effect modeling (LT2/LT5) needs command semantics the shallow
  layer can't express.
- Corpus projects show the canonical id scheme colliding or proving
  unstable.
- A consumer needs build facts in the fact store before `lower()` exists —
  then persist canonical fragments directly.

## Related decisions

- [`no-universal-ir.md`](no-universal-ir.md)
- [`variant-dimension.md`](variant-dimension.md)
- [`per-project-config-file.md`](per-project-config-file.md)
- [`references-and-external-symbols.md`](references-and-external-symbols.md)

## Evidence basis

Based on inspection of `core/src/build/{mod,cargo,cmake,cmake_presets,
meson,package_json,compile_commands}.rs` on 2026-12-09. This record
proposes the canonical layer; no `core::build::project` module exists yet.

**Implemented 2026-12-11:** `core::build::project` (`BuildProject`/
`BuildUnit`/`CanonicalTarget`/`BuildEdge`/`CanonicalPackage`/
`BuildCommand`/`VariantSource`, `BUILD_MODEL_SCHEMA_VERSION`) with
`lower_*` projections for all seven surfaces and `BuildProject::merge`;
exposed via `strata build-model <path> [--json]`. Maven/Gradle parsers are
outside this record's surface list and have no lowering yet; fact-family
persistence (decision §4) remains deferred.

## Last updated

2026-12-11
