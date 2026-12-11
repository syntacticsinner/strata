# Handoff — 2026-12-12: Language capabilities (F3), corpus expansion to 9 projects, search/reach pagination

## What shipped (all merged to `main`, CI green)

| PR | Commit | Scope |
|----|--------|-------|
| #236 | `8aca26b` | `core::capabilities` — language-feature KB + `strata versions --capabilities` (audit F3 first slice) |
| #237 | `c2a0142` | `language_capability` fact type; `versions --db --capabilities` persists verdicts |
| #238 | `7a5ebdf` | Corpus pilot +2: fmt 12.1.0 (C++/CMake), axios v1.13.3 (JS/npm) |
| #239 | `899ee50` | Corpus Java call-graph coverage (`callgraph_seeds` + `Language::Java`) + gson 2.13.2 entry |
| #240 | `aea9ce3` | Corpus Java data-flow metrics (`cfg_graphs` + `Language::Java` via `java::cfg`) |
| #241 | `8e06f8d` | Offset cursor pagination for `strata search`/`reach` (`search_page`/`reachable_page`) |
| #242 | `c470133` | `strata analyze` stores `language_capability` facts |

## Key implementation notes

- **`core::capabilities`** (`core/src/capabilities.rs`): `FEATURES` const registry of version-gated features (Rust 6, Python 7, Go 5, CMake 4, Node 3). `availability(declared, since)` parses version requirement strings conservatively: bare versions = pins, `>=`/`^`/`~` compare floor (below `since` → `Unknown` not `Unavailable`), `<`/`<=`/`!=` upper bounds, year-like single-component declarations (Rust editions `2021`) → `Unknown`. `for_language`/`find`/`evaluate` helpers.
- **`Fact::LanguageCapability`** fields: language/feature/since/availability/source_file + provenance. Serialized `name` = `"<language>/<feature>"` for the `name` index column. Stored under producer `version-detection` with the declaration's source file — the existing `delete_for_source_and_variant` scoped delete covers both `language_version` and `language_capability` families (rerun without `--capabilities` clears stale verdicts; verified E2E).
- **`strata analyze`** stores capability facts unconditionally in `store_versions` (returns count → `AnalyzeSummary.language_capabilities`, surfaced in text + `--json`).
- **Corpus**: pilot now 9 projects covering every frontend family with full pipeline support. Java needed two corpus-runner wirings that already existed for `strata dataflow`/`strata calls` but were skipped by metrics: `callgraph_seeds` language set + recursive-dir dedup group, and `cfg_graphs` `Language::Java` arm. gson baseline: 118 Java files, 2650 symbols, 3359 call sites, 8/8 seeds, 840 functions, 3359 edges (1030 resolved), 23972 dataflow facts.
- **fmt baseline caveat**: 7392 tree-sitter C++ error-recovery diagnostics across 16 files — recorded as known limitation in manifest; real C++ produces many ERROR nodes the frontend tolerates.
- **Offset cursors**: `search_page`/`reachable_page` use `OFFSET` because FTS5 rank scores and BFS depth-ordering can't keyset. `ORDER BY rank` gained `f.id` tiebreak for determinism. Cursor emitted only on full pages (same convention as keyset).

## State

`main` at `c470133`, zero open PRs/dependabot. 810+ tests passing.

## Remaining large items (unchanged)

- Audit F1: variant derivation for remaining producers / build-configuration variants (CMake `if()` already evaluates at parse time; residual gap is per-producer tagging)
- Audit F3 remainder: version-gated *semantic checks* (capability facts exist; nothing consumes them yet — e.g., diagnostics when code uses features unavailable under declared version)
- `strata-build-model/1` producer — blocked on `core::build::project` canonical model (decision still Proposed)
- 2.3 finer invalidation (per-function/dependency-aware invalidation; no scheduler yet per analysis-orchestration decision)
- 2.7 semantic fabric, plugin sandboxing (WASM-blocked), per-command payload normalization (deferred until consumers)
- Corpus: disabled candidates fd/httpx/curl still unpinned; flagship-tier projects (Linux/Firefox/K8s) are Phase 3+ scope

## Where to look

- `core/src/capabilities.rs` — KB + availability semantics (conservative `Unknown` posture is deliberate)
- `core/src/fact_store.rs` — `LanguageCapability` variant, `search_page`/`reachable_page`
- `cli/src/corpus.rs` — `callgraph_seeds`/`cfg_graphs` language coverage
- `cli/src/analyze.rs` — `store_versions` capability insertion
- `docs/audits/findings-index.md` — F1/F3 follow-up text updated
