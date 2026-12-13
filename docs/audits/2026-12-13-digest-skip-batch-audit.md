# Digest-skip batch audit — entities/concepts/callgraph input digests + unsupported-language cache-key skip (2026-12-13)

## Audit metadata

**Audit title:** Digest-skip extension batch audit — per-file `entities` input digests, whole-pass `concepts` input digest, whole-pass `callgraph` input digest, and the unsupported-language semantic-model cache-key skip (roadmap 4.1 B8 extension, PR #334)

**Audit type:** Change-level audit

**Audit scale:** Change-level audit

**Auditor:** Devin

**Date:** 2026-12-13

**Scope:** Branch `perf/digest-skip-entities` (PR #334): `cli/src/entities.rs` (`EntitiesDigestContext`/`file_digest`/skip logic/`language_has_semantic_model` use), `cli/src/concepts.rs` (`pass_input_digest`, `pass_exclusion_sets`, `scanned_file_fps`, `DIGEST_SCOPE` invalidation in `store_classifications_inner`, `semantic_file_and_diagnostics_cached_hit` gate), `cli/src/calls.rs` (`ANALYZE_DIGEST_SCOPE`, `analyze_pass_input_digest`, `collect_loader_files`, `call_graph_key_scope`/`compile_commands_fingerprint` visibility, `store_call_edges_inner` invalidation), `cli/src/analyze.rs` (summary fields + skip wiring for all three passes), `cli/src/main.rs` (JSON/text output), `core/src/cache.rs` (`SKIP_DIRS` visibility), `cli/tests/integration.rs` (three rerun tests), plus the correctness question "does each digest cover every input its pass can observe?"

**Timebox:** Single session

## Context and objectives

**Why this audit?**
Agent-cadence trigger: every 3–5 completed roadmap items within a phase requires a scoped audit (`docs/development/agent-cadence.md`). This session completed four bounded increments (entities digest-skip, concepts whole-pass digest, unsupported-language cache-key skip, callgraph whole-pass digest). The perf plan flags digest-skip as "the riskiest correctness surface" (§6), so input-coverage completeness was the primary question.

**What are we trying to learn?**
- Does each pass digest cover every input the pass can observe (file contents, loader-scope files outside the scan, config/variant provenance, fact-store inputs, pass outputs excluded)?
- Do all store-backed rewrite paths invalidate the digests they could stale?
- Are the skip semantics consistent with the per-seed/per-file cache behavior they bypass?

**What triggered this audit?**
Cadence rule in `docs/development/agent-cadence.md` (3–5 roadmap items per scoped audit).

## Evidence inspected

**Files and directories:**
- [x] `cli/src/entities.rs` — `DigestContext` constants (crate version, `SEMANTIC_SCHEMA_VERSION`, variant, config provenance), per-file digest inputs (content, language via semantic-model gate, compile-command defines + db path), skip wiring in `extract_entities`
- [x] `cli/src/concepts.rs` — `pass_input_digest` field list vs `load_context`/`classify_repository_with_cache`/`stage_evidence` consumers; `*_call_evidence` functions seeding `cached_concept_call_graph` per language; `store_classifications_inner` digest invalidation; `semantic_file_and_diagnostics_cached_hit` language gate
- [x] `cli/src/calls.rs` — `call_graph_key_scope` roots/exts per language, `compile_commands_fingerprint` probe locations, `analyze_pass_input_digest` (file fps + seed fps + non-scanned scope-file fps), `collect_loader_files` walk vs `core::cache::collect_files`, `store_call_edges_inner` invalidation
- [x] `cli/src/analyze.rs` — pass ordering (dataflow → concepts → callgraph), `plain_repo` scan opts vs concepts' discovered-config scan opts, `excluded_paths` plumbing, digest keys
- [x] `core/src/fact_store.rs` — `input_digests` schema/API (`input_digests`/`put_input_digest`/`delete_input_digest`/`clear_input_digests`)
- [x] `core/src/scan.rs` — scanner file set (all files incl. `Unknown`; `SKIP_DIRS`, ignore files, generated markers, `MAX_DEPTH`)
- [x] `core/src/cache.rs` — `tree_key`/`collect_files`/`SKIP_DIRS` semantics the digests mirror
- [x] `frontends/src/project.rs` (`RustProject::load` follows `mod` declarations on the raw filesystem), `frontends/src/{python,go}_project.rs` loaders
- [x] `cli/src/main.rs` — `analyze` arm `dataflow_db`/`cache_dir` defaults; `strata calls`/`strata concepts` store paths and scope arguments
- [x] `cli/tests/integration.rs` — three digest-skip tests

**Documentation:**
- [x] `docs/planning/performance-and-efficiency.md` — B8 landed-status contract (digest covers "every input the compute can observe", invalidation on any store-backed rewrite)
- [x] `docs/development/agent-cadence.md` — audit trigger

**Tests:**
- [x] `cargo test --workspace` — 1,104 tests green; three new rerun/invalidation tests pass
- [x] Manual ripgrep A/B — warm `analyze --with-dataflow --with-callgraph` 18.1s → 0.93s; `build.rs` content change invalidated exactly the affected passes

**Coverage limits:**
- Did not exhaustively re-verify every frontend loader's read set (e.g. `#[path]` escapes, cargo registry sources, `include!` macros) — treated as the documented "outside scope roots" residual shared with `tree_key`.
- Did not test C/C++ compile-command-heavy repos end-to-end (noted in prior handoff as unmeasured); digest coverage for those inputs was verified by inspection against `call_graph_cache_key`/`CompileCommandResolver` probe locations.
- `strata concepts`/`strata calls` invalidation was verified by code-path inspection, not a live mixed-command repro.

## Findings

**Finding 1 (AUDIT-PERF-001):**

- **ID:** AUDIT-PERF-001
- **Finding:** The `concepts` whole-pass input digest covered only `repo.files` — but the pass's call-evidence stage seeds per-language project loaders (`cached_concept_call_graph` from `rust_call_evidence`/`python_call_evidence`/`go_call_evidence`/`c_call_evidence`/etc.) that walk the raw filesystem and can read sources the scanner excludes (gitignored files, `generated`-marked files, `[scan]`-excluded files). A change to such a file could alter call evidence — and therefore classifications — while the digest stayed constant, producing a stale skip.
- **Affected area:** `cli/src/concepts.rs` (`pass_input_digest`), consumers `cli/src/concepts.rs` `*_call_evidence` functions
- **Evidence and locations inspected:** `pass_input_digest` hashed `repo.files` fingerprints only; `RustProject::load` (`frontends/src/project.rs:57`) follows `mod` declarations via `is_file()` probes ignoring ignore rules; scanner excludes generated files unless `include_generated` (`core/src/scan.rs:513-525`) and honors `.gitignore`/`.ignore` (`core/src/scan.rs:504`). The sibling `callgraph` digest already handled this class via non-scanned scope-file fingerprints — the concepts digest lacked the equivalent.
- **Impact and likelihood:** Medium impact (stale `concept_classification` facts until any other input changes), Low likelihood (requires ignored/generated loader-read sources in a repo using call-evidence concepts).
- **Status:** Resolved — `pass_input_digest` now walks the canonical root (`collect_loader_files`, all extensions) and hashes every file not in the scanned set or excluded outputs (`O\x1f` fingerprints), matching the callgraph digest's coverage argument. Documented residual unchanged: loader reads *outside* the scan root remain uncovered (same boundary as `tree_key`).

**Finding 2 (AUDIT-PERF-002):**

- **ID:** AUDIT-PERF-002
- **Finding:** The `callgraph.analyze` digest row was keyed by the canonical analysis root (`rel_base`), and `store_call_edges_inner` invalidated only that key — but `strata calls --db <same-store>` rewrites the same per-seed `call_edge`/`call_candidate` fact rows (provenance `source` = seed path, independent of `rel_base`) from any working directory. Run from a different cwd, its `rel_base` differs, the digest row survived, and the next `analyze --with-callgraph` could skip over facts rewritten under different provenance/variant.
- **Affected area:** `cli/src/calls.rs` (`store_call_edges_inner`, `ANALYZE_DIGEST_SCOPE`), `cli/src/analyze.rs` (`run_callgraph` digest key)
- **Evidence and locations inspected:** `store_call_edges` is shared by `strata calls` (`cli/src/main.rs:2507`, `rel_base` = canonical cwd or seed parent) and `analyze` (`rel_base` = canonical root); `delete_for_source(producer, seed)` rewrites identical rows regardless of caller; the old `delete_input_digest(scope, rel_base)` only matched when cwd == analysis root.
- **Impact and likelihood:** Medium impact (stale `call_edge` facts presented as current), Low likelihood (requires mixing `strata calls --db` into an analyze fact store from a different directory — a plausible workflow).
- **Status:** Resolved — new `FactStore::clear_input_digests(scope)` deletes every row in the scope; `store_call_edges_inner` calls it unconditionally on each store-backed rewrite. `analyze` re-records its row after `run_callgraph`, so the extra deletes within one run are harmless.

**Verified non-findings (inspected, no issue):**

- `entities` digest inputs match `compute_file_entities`'s observable set (content, language gate, compile-command defines + db path, run constants); unsupported-language files return `digest: None` → forced miss, preserving prior behavior.
- `concepts` invalidation is consistent by construction: the digest key, provenance `source`, and `delete_for_source` scope are all `scope.display()`, so a rewrite can only stale the row it actually replaces.
- SQLite `-wal`/`-shm`/`-journal` sidecars of the fact store are excluded from both whole-pass digests (they are pass outputs that churn while the store is open) — the bug found during development (`analyze_concepts_digest_skip_rerun` failure) is covered by `pass_exclusion_sets`.
- Cache dirs need no digest input anywhere: `ContentCache` entries are content-addressed, so hits and misses produce identical products.
- Skip reporting mirrors the B8 precedent (`runs: 0, skipped: N`); `callgraph_skipped` counts seeds, matching `entities_skipped`'s per-file unit.

## Summary

**Overall assessment:**
The digest-skip extension is sound after two same-day fixes. The dominant risk — incomplete input coverage — materialized once (concepts call-evidence loaders) and was fixed by extending the non-scanned-file fingerprinting the callgraph digest already pioneered. Invalidation coverage had one asymmetric gap (`strata calls` vs analyze keying) fixed by scope-wide clearing.

**Key themes:**
- Whole-pass digests must cover the *filesystem* inputs loaders actually read, not just the scanner's file set — the scan is a view, loaders walk raw trees.
- Digest keys and fact-rewrite scopes must be aligned; where they cannot be (whole-pass row vs per-seed facts), invalidation must be scope-wide.

**Positive observations:**
- The exclusion machinery (`pass_exclusion_sets`) correctly handles the fact store's WAL churn — a subtle failure caught by the new integration test.
- Warm ripgrep analyze is now ~0.9s with every pass skipped; invalidation granularity verified live (one-file change rebuilds only affected passes).

**Areas of concern:**
- Documented residual shared with `tree_key`: loader reads outside the scan root (e.g. `#[path]` escapes, manifests above root, cargo registry sources) are not digest-covered — acceptable today, worth revisiting if out-of-root project layouts become common.
- Digest computation itself re-reads every scanned file each run (~0.5s on ripgrep); a persisted per-file digest cache could shrink this further but adds invalidation complexity.

## Recommendations

**Immediate actions (high priority):**
- [x] Extend `concepts::pass_input_digest` with non-scanned file fingerprints — done this session
- [x] Replace keyed callgraph invalidation with scope-wide `clear_input_digests` — done this session

**Short-term actions (medium priority):**
- [ ] Add a mixed-command regression test: `analyze --with-callgraph` → `strata calls --db` from a different cwd → `analyze` must not skip (currently covered by design via scope-wide clear; a test would lock it in)
- [ ] Consider a `strata concepts`/`entities --db` ↔ `analyze` mixed-command invalidation test matrix

**Long-term actions (low priority):**
- [ ] Revisit out-of-scan-root loader reads if corpus gains sub-directory or workspace-external analyses
- [ ] Measure digest-computation cost on the largest corpus checkout (postgres) to size a possible persisted-digest optimization

**Process improvements:**
- [ ] When adding a new pass-level digest, require the audit checklist: (a) enumerate loader read sets vs scan coverage, (b) verify every store-backed writer invalidates, (c) exclude pass outputs including DB sidecars

## Follow-up

**Who is responsible for follow-up?**
Next agent session touching `cli/src/{entities,concepts,calls,dataflow}.rs` digest code or `FactStore::input_digests`.

**When should this audit be repeated?**
Before merging PR #334 (fixes already landed on the branch); again if a new pass adopts `input_digests` or loader read scopes expand beyond the scan root.
