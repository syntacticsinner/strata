# Night session batch audit (2026-12-12)

## Audit metadata

**Audit title:** Night session batch — `BuildProject` merge semantics, fact-family persistence, and `strata diff` build-model domain

**Audit type:** Change-level audit

**Audit scale:** Change-level audit

**Auditor:** Devin

**Date:** 2026-12-12

**Scope:** Commits `3ba416a` (AUDIT-BUILD-005 merge dedup fix), `858bda3` + `890af9e` (canonical `BuildProject` fact-family persistence via `strata analyze`), `0b33a04` (`strata diff` canonical build-model domain), `d9d531f` (doc-comment/stats corrections). Includes immediate consumers: `cli::buildmodel::store_projects`/`discover_entries`, `cli::analyze::run` build-model pass, `cli::diff::collect_canonical_build_entities`, `core::diff::diff_domain("build-model")`, and the new `Fact` variants/`deserialize_fact` arms in `core::fact_store`.

**Timebox:** Single session

## Context and objectives

**Why this audit?**
Agent-cadence trigger: every 3–5 completed roadmap items within a phase requires a scoped audit. This session completed four bounded increments in the Phase 2B build-model area.

**What are we trying to learn?**
- Do the new fact families round-trip losslessly and replace cleanly on rerun?
- Do the synthesized diff record ids stay stable and checkout-location independent?
- Do the merge dedup semantics change introduce collisions anywhere downstream?

**What triggered this audit?**
Cadence rule in `docs/development/agent-cadence.md` (3–5 roadmap items per scoped audit).

## Evidence inspected

**Files and directories:**
- [x] `core/src/build/project.rs` — `BuildProject::merge` dedup rewrite, `MANIFEST_FILE_NAMES`/`lower_manifest` dispatch, `lower_compile_commands` payload contents, `BuildProject::new`/`target_id` id construction
- [x] `core/src/fact_store.rs` — new `Fact` variants (`BuildProject`, `CanonicalTarget`, `BuildEdge`, `PackageDependency`, `BuildUnit`, `BuildCommand`, `VariantSourceFact`), `canonical_payload` project injection, `index_columns` name coverage, all `deserialize_fact` arms
- [x] `cli/src/buildmodel.rs` — `discover_entries`, `store_projects` (scoped delete + per-family inserts), `store_diagnostics`, `relativize`
- [x] `cli/src/analyze.rs` — `AnalyzeSummary` build_* fields, build-model pass wiring
- [x] `cli/src/diff.rs` — `collect_canonical_build_entities`, `rewrite_entity_strings`, record-id synthesis for all seven families
- [x] `core/src/diff.rs` — `BuildEntityRecord`, `diff_domain("build-model")`, `build_entity_change_detail`
- [x] `cli/src/concepts.rs` — `load_context` canonical discovery (ungated, shared with diff)

**Documentation:**
- [x] `docs/development/implementation-roadmap.md` §2.4 — 2B status claims verified against code
- [x] `docs/audits/findings-index.md` — prior findings checked for duplicates (AUDIT-BUILD-001–005 all resolved)
- [x] `docs/decisions/canonical-build-model.md` — id scheme context (project id = `<kind>:<root>`)

**Tests:**
- [x] `cargo test --workspace` — all green (425 core + 352 cli + frontend suites)
- [x] New tests reviewed: `merge_edge_dedup_includes_conditions`, `merge_dedups_variants_and_diagnostics`, `store_projects_persists_canonical_facts_and_replaces_on_rerun`, `snapshot_includes_canonical_build_entities`, `diff_reports_canonical_build_model_changes`

**Coverage limits:**
- Did not run `strata analyze`/`strata diff` against large real-world repos; multi-manifest collision behavior verified by code inspection, not reproduction.
- Did not audit the pre-existing `store_diagnostics` path beyond its interaction with the new scoped delete.
- Plugin/payload-catalog consumers of the new fact types not exhaustively checked (facts are queryable via `strata facts`; no dedicated query surface added).

## Findings

### AUDIT-BUILD-006 — Same-kind manifest aliases collide on canonical project id

- **Finding:** Multiple manifest filenames that lower to the same `BuildProjectKind` in one directory produce `BuildProject`s with identical ids (`<kind>:<root>`). Affected alias sets: `Makefile`/`makefile`/`GNUmakefile` (make), `build.gradle`/`build.gradle.kts` (gradle), `CMakePresets.json`/`CMakeUserPresets.json` (cmake-presets). Consequences: `store_projects` writes duplicate `build_project` facts with the same id and duplicate `build_target`/`build_edge`/etc. facts whose canonical target ids (`build-target:<project-id>:<kind>:<name>`) collide with divergent payloads; `collect_canonical_build_entities` assigns both projects the same `key`, so synthesized record ids collide and `diff_domain`'s id-keyed map keeps only the last record — silently dropping entities and masking diffs.
- **Affected area:** `core/src/build/project.rs` (`BuildProject::new` id scheme, `MANIFEST_FILE_NAMES`), `cli/src/buildmodel.rs::store_projects`, `cli/src/diff.rs::collect_canonical_build_entities`
- **Evidence and locations inspected:** `lower_manifest` dispatch (project.rs ~491) maps all alias filenames to the same lowering; `kind_id(BuildProjectKind::Gradle, &root)`/`Make`/`CMakePresets` derive id from kind+root only; `discover_entries` performs no per-directory dedup; `diff_domain` collects records into `BTreeMap` keyed by id (core/src/diff.rs ~455).
- **Impact and likelihood:** Impact Medium — silent fact duplication and invisible diff changes on affected repos. Likelihood Medium-Low — `GNUmakefile`+`Makefile` coexisting is plausible (make prefers `GNUmakefile`); dual Gradle scripts and dual CMake preset files are rarer.
- **Confidence:** High — id construction and dispatch read directly; collision is deterministic when aliases coexist.
- **Type:** Observed gap
- **Recommended action:** Decide between (a) discovery-time precedence dedup per `(kind, root)` matching each tool's own preference order, or (b) manifest filename in the project id — option (b) changes the canonical id scheme and needs a decision record per `docs/decisions/canonical-build-model.md`.

### AUDIT-BUILD-007 — Synthesized `edge:` diff record id omits `conditions`

- **Finding:** `collect_canonical_build_entities` synthesizes edge record ids as `edge:{key}:{kind}:{from}->{to}` with no `conditions` component. `BuildProject::merge` now treats edges differing only in `conditions` as distinct (AUDIT-BUILD-005 fix), but the diff record id collapses them: two same-`(kind,from,to)` edges with different conditions produce duplicate record ids within one snapshot, and `diff_domain` keeps only the last — condition-only edge changes are invisible to `strata diff`.
- **Affected area:** `cli/src/diff.rs::collect_canonical_build_entities` (~line 240)
- **Evidence and locations inspected:** edge id format string; `BuildEdge.conditions` field (project.rs ~201); merge dedup key including `conditions` (project.rs ~426); `diff_domain` id-keyed `BTreeMap` collection.
- **Impact and likelihood:** Impact Low today — no current lowering emits `conditions: Some` on edges (verified: all `BuildEdge` constructions use `conditions: None`; only `CanonicalTarget.conditions` is populated from `required_features`). Likelihood Medium once target-specific/conditional edges land (Cargo `[target.'cfg()']` deps, Maven profiles).
- **Confidence:** High — latent by construction, not yet triggerable.
- **Type:** Observed gap
- **Recommended action:** Include a stable serialization of `conditions` in the synthesized edge id (or a per-edge index disambiguator) before any lowering starts emitting conditioned edges.

### AUDIT-BUILD-008 — Canonical build facts embed absolute paths; only top-level fields are relativized

- **Finding:** `store_projects` relativizes only the `build_project` fact's `manifest`/`root` and each diagnostic's `file`. Nested payloads persist verbatim: `BuildUnit.root` ("manifest-relative or as provided" — absolute when the lowering records absolute roots), compile-command `BuildCommand.argv`/`workdir` and resolved `CanonicalTarget.sources`/`outputs` (compile_commands entries are typically absolute), and any other lowering that records absolute paths. Stored facts are therefore non-portable across checkouts/machines and leak local paths into `.strata` databases and `strata export` output — inconsistent with the entity-id relativization precedent applied to `call_edge`/`call_candidate` facts.
- **Affected area:** `cli/src/buildmodel.rs::store_projects`, `core/src/build/project.rs` (`lower_compile_commands`, `BuildUnit.root`)
- **Evidence and locations inspected:** `store_projects` insert loop — `unit: u.clone()`, `target: t.clone()`, `command: c.clone()` with no path rewriting; `lower_compile_commands` stores `entry.arguments()` verbatim, `resolved_file()`/`resolved_output()` absolute paths (project.rs ~1270–1330); `relativize` helper only applied to manifest/root/diagnostic.file.
- **Impact and likelihood:** Impact Low-Medium — facts still query correctly locally; portability/export cleanliness and path leakage are the costs. Likelihood Certain for compile_commands-bearing repos (absolute paths are the norm in that format).
- **Confidence:** High — payload contents traced from lowering to insert.
- **Type:** Observed gap
- **Recommended action:** Relativize known path-bearing fields (`BuildUnit.root`, target `sources`/`outputs`, command `argv`/`workdir` entries under the project root) at store time, or record absolute-path retention as an explicit limitation in the `canonical-build-model` decision.

### AUDIT-BUILD-009 — `variant-source` record id uses the unrewritten `expression`

- **Finding:** `push("variant-source", format!("variant-source:{key}:{dim}:{}", v.expression), ...)` builds the record id from the raw `VariantSource.expression` before `rewrite_entity_strings` runs (rewriting applies only to the JSON `data`). If an expression ever embeds an absolute path (e.g. a cache-variable value in a future CMake preset lowering), the id leaks checkout-absolute paths and breaks cross-revision comparison — the same invariant the surrounding code enforces for `data`.
- **Affected area:** `cli/src/diff.rs::collect_canonical_build_entities` (~line 280)
- **Evidence and locations inspected:** id construction vs. `push`/`rewrite_entity_strings` ordering; current expressions are preset names (`"configure preset {name}"`, `"build preset {name}"`) so nothing leaks today.
- **Impact and likelihood:** Impact Low — latent robustness gap. Likelihood Low-Medium — depends on future expression producers.
- **Confidence:** High — code path read directly; no current trigger.
- **Type:** Observed gap
- **Recommended action:** Rewrite `v.expression` through `replacements` before formatting the id, or hash the rewritten expression into the id.

## Summary

**Overall assessment:**
The batch is solid: merge dedup semantics are now precise and tested, all seven canonical fact families round-trip through `deserialize_fact` and replace cleanly on rerun, and the `build-model` diff domain correctly relativizes ids/payloads for the common cases. Four latent gaps were found — all in id/path canonicalization at the edges (manifest aliases, edge conditions, nested absolute paths, unrewritten id components) rather than in the core lowering or storage logic.

**Key themes:**
- Canonical identity (`<kind>:<root>` project ids, synthesized diff record ids) is the fragile seam: every new consumer must re-derive stability that the model does not fully guarantee.
- Relativization is applied inconsistently: top-level fact fields and diff `data` are rewritten; nested payloads, synthesized ids, and manifest-alias disambiguation are not.

**Positive observations:**
- `store_projects` uses a single scoped delete covering all `build-model` fact families — replace-on-rerun is atomic per pass and the doc comment correctly warns against double-storing diagnostics.
- `canonical_payload` project injection + `deserialize_fact` discrimination (canonical `build_target` vs. legacy `{name, makefile}` payload via `id` presence) is backward compatible.
- Tests cover rerun idempotency, cross-checkout diff stability, and the merge dedup semantics directly.

**Areas of concern:**
- AUDIT-BUILD-006 is the only finding triggerable today (repos with manifest aliases); recommend prioritizing the dedup/precedence decision.

## Recommendations

**Immediate actions (high priority):**
- [ ] Resolve AUDIT-BUILD-006 before the next manifest family lands — decision record if the project-id scheme changes

**Short-term actions (medium priority):**
- [ ] AUDIT-BUILD-008: relativize path-bearing nested fields at store time or document the limitation
- [ ] AUDIT-BUILD-007 + AUDIT-BUILD-009: fold id-canonicalization fixes into the next diff-domain change

**Long-term actions (low priority):**
- [ ] Consider a canonicalization pass over `BuildProject` itself (single source of truth for id stability) rather than per-consumer rewriting

**Process improvements:**
- [ ] When new fact families or diff domains are added, add a checklist item: "are ids stable across checkouts and free of unrewritten embedded paths?"

## Follow-up

**Who is responsible for follow-up?**
Next `work` session; findings tracked in `findings-index.md`.

**When should this audit be repeated?**
After AUDIT-BUILD-006 is resolved, or at the next 3–5-item cadence trigger.

**How will findings be tracked?**
`docs/audits/findings-index.md` (AUDIT-BUILD-006 through AUDIT-BUILD-009).

## Related documentation

- [`finding-format.md`](finding-format.md) — finding format
- [`audit-scales.md`](audit-scales.md) — scale definitions
- [`findings-index.md`](findings-index.md) — finding status
- [`../decisions/canonical-build-model.md`](../decisions/canonical-build-model.md) — canonical id scheme

## Evidence basis

Change-level audit of the 2026-12-12 night session batch (PR pending on `feature/night-session-batch`). Evidence is direct code inspection of the diff plus the new unit tests; no runtime reproduction of the collision findings (deterministic by construction).

## Last updated

2026-12-12
