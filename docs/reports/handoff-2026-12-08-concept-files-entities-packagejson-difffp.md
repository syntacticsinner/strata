# Handoff: Phase 2 — Concept Definition Files, Plugin Entity Payloads, package.json Parser, Diff Body Fingerprints

**Date:** 2026-12-08
**Session:** Autonomous multi-task session per [`../development/agent-kickoff-prompt.md`](../development/agent-kickoff-prompt.md) (continuation of the session that produced PRs #108–#111)

## Task Summary

**What was the task?**
Pick and complete multiple larger Phase 2 roadmap items autonomously, one PR per coherent boundary, merging after CI.

**What did you accomplish?**
Four slices, all merged to `main`:

1. **Versioned TOML concept definition files (roadmap 2.7 / concepts "versioned definition storage")** — PR [#113](https://github.com/syntacticsinner/strata/pull/113), merged `f286ade`. New `core::concept_file` parses `strata-concept/1` TOML files: `name`/`version`/`applies_to`/`min_supporting` plus `required`/`supporting`/`disqualifying` predicate tables using the same vocabulary as builtins (`op`-tagged: `has-symbol-kind`, `name-matches`, `has-doc`, `imports-from`, `calls`, `called-by`, `evidence-count`, etc.). `Predicate`/`applies_to` payloads refactored to owned `String`s so file-loaded definitions share the type. `--definitions <file-or-dir>` (repeatable) on `strata concepts` and `strata query` composes builtins + files via `cli::concepts::load_definitions`; duplicate names across builtins+files are errors, and the file path is recorded in classification provenance. Fixture `tests/fixtures/concept-defs/entry-point.toml`; decision [`../decisions/concept-definition-files.md`](../decisions/concept-definition-files.md).
2. **Serialized strata entities for plugin payloads (roadmap 2.5)** — PR [#114](https://github.com/syntacticsinner/strata/pull/114), merged `90a3fde`. Serde derives added across `core::semantic_model`, `core::concepts`, `scan::Language`, and `fact_store::Provenance` types. `cli::concepts::export_entities` + `strata concepts --export <file.json>` emit a `strata-entities/1` JSON document (entity profiles + classifications). New example plugin `plugins/classify-report/` (`plugin.toml`, `report.py`) consumes the payload via `summarize`/`navigate` commands; `docs/decisions/plugin-runtime.md` updated. Integration test `entities_export_round_trips_and_feeds_plugin`.
3. **package.json build-model parser (roadmap 2.4)** — PR [#115](https://github.com/syntacticsinner/strata/pull/115), merged `21998f3`. `core::package_json` (~440 lines): documented `package.json` subset — metadata (name/version/description/license/`private`/`type`), `main`/`module`/`types`/`typings` entry points, `bin` in string form (binds unscoped name) and object form, `scripts`, four dependency sections with verbatim specs, `workspaces` array/object forms resolved against the filesystem to member `package.json` dirs (single-segment `*`; `**` recorded but unresolved), `engines`, and `exports` as a presence flag. `strata package <package.json|dir>` gated on `build-model`, following the cargo/cmake/meson print-model pattern. Fixture `tests/fixtures/package-json-sample/` (workspace monorepo, 3 members).
4. **Semantic-diff body fingerprints (roadmap 1.10 limitation)** — PR [#116](https://github.com/syntacticsinner/strata/pull/116), merged `b3e5ada`. `SymbolRecord::body_fingerprint`: FNV-1a hash of each symbol's declaration span with comment bytes masked and whitespace collapsed, computed in `cli::diff::snapshot_repository` from the parsed `SemanticFile` (source re-read + `Comment` ranges). Body-only edits report `body changed`; comment/formatting-only edits stay invisible. Reported only when signature/detail are unchanged (the span covers the signature). Works uniformly across all five frontends without touching the canonical model.

**Status:** Complete.

## What You Inspected

- `docs/development/agent-kickoff-prompt.md`, `docs/development/implementation-roadmap.md` (1.10/2.2/2.4/2.5/2.7), `docs/architecture/{concepts,analysis-engines,representations}.md`, `docs/decisions/{plugin-runtime,per-project-config-file}.md`
- `core/src/{concepts,concept_file,package_json,semantic_model,diff,dataflow,fact_store,plugin,config,cache}.rs`, `cli/src/{main,concepts,diff,calls,facts}.rs`, `frontends/src/{model,rust,cfg}.rs`, `cli/tests/integration.rs`
- `tests/fixtures/{vertical-slice,vertical-slice-r2,cargo-sample,go-sample,c-sample,js-sample,concept-defs,package-json-sample}/`

## What You Changed

- Created: `core/src/concept_file.rs`, `core/src/package_json.rs`, `tests/fixtures/concept-defs/entry-point.toml`, `tests/fixtures/package-json-sample/` (4 manifests), `plugins/classify-report/{plugin.toml,report.py}`, `docs/decisions/concept-definition-files.md`, this report
- Modified: `core/src/{concepts,lib,semantic_model,fact_store,scan,diff}.rs`, `cli/src/{main,concepts,diff}.rs`, `cli/tests/integration.rs`, docs (project-status, repository-map, implementation-roadmap, architecture/concepts, architecture/representations, decisions/README + plugin-runtime, project-status)

## Verification Performed

- `cargo build --workspace --all-targets`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check` — all green on every PR; CI (`build, test, clippy, fmt`) passed on #113–#116
- Manual smoke: `strata concepts --definitions tests/fixtures/concept-defs`, `strata concepts --export`, `strata package tests/fixtures/package-json-sample`, `strata plugin run classify-report summarize`

## What Remains / Suggested Next Tasks

- **Expression uses in conditions/call args (roadmap 2.2)** — the largest remaining documented dataflow gap: condition and call-argument expressions are not recorded as `Expr` uses for `available_expressions`. Scoped but deferred: it touches all five CFG lowerings (`frontends/src/{rust,python,go,c,js}/cfg.rs`, ~10.7k lines total) plus `core::dataflow` result types. Each frontend already has `DefValue::Expr` summarizers that could be reused.
- **package.json deeper semantics** — `exports`/`imports` conditional maps, semver spec resolution, lifecycle-script ordering (noted in roadmap 2.4 status).
- **Concept files**: directory recursion is implemented; consider whether nested `strata.toml`-style scoping or per-directory concept packs are wanted.
- **Plugin runtime**: sandboxing beyond process isolation + timeouts remains proposed (roadmap 2.5).
- Other roadmap Phase 2 items untouched this session: richer CFG subsets, corpus/differential testing, graph indexes, additional languages.

## Where to Look

- Concept files: `core/src/concept_file.rs`, `cli/src/concepts.rs::load_definitions`, `docs/decisions/concept-definition-files.md`
- Entity export: `cli/src/concepts.rs::export_entities`, `plugins/classify-report/report.py`
- package.json: `core/src/package_json.rs`, `cli/src/main.rs` (`package` arm), `tests/fixtures/package-json-sample/`
- Diff fingerprints: `core/src/diff.rs::SymbolRecord::body_fingerprint`, `cli/src/diff.rs::body_fingerprint`/`fnv1a`

## Uncertainty

- `body_fingerprint` covers the whole declaration span (signature + body); a signature change also changes the fingerprint, so the "body changed" detail is suppressed whenever signature/detail differ — a combined signature+body edit reports only the signature change.
- Workspace glob resolution supports literal segments and single-segment `*`; `**`/extglob patterns are recorded but resolve to nothing.
- `bin` string form binds the package's *unscoped* name per npm convention; scoped names (`@scope/pkg`) bind `pkg`.
- Fingerprint normalization is language-agnostic (comment ranges from `SemanticFile` + whitespace collapse); string literals containing comment-like text are unaffected since only parsed comment nodes are masked.
