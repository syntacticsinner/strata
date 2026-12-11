# Handoff — Night Session: BuildProject Fact Persistence, Diff Domain, and Batch Audit

## Task Summary

**What was the task?**
Autonomous `work` session, `night` effort, no focus — work through Phase 2 roadmap items per `agent-kickoff-prompt.md` + `agent-cadence.md`, with audits/decisions/handoff at their triggers.

**What did you accomplish?**
- Fixed **AUDIT-BUILD-005**: `BuildProject::merge` now dedups edges on `(kind, from, to, conditions)` and dedups exact-duplicate `variants`/`diagnostics` (`core/src/build/project.rs`).
- **2B fact-family persistence**: `strata analyze` now stores all canonical `BuildProject` collections — `build_project` summaries plus `build_unit`/`build_target`/`build_edge`/`package_dependency`/`build_command`/`variant_source` facts under the `build-model` producer via `cli::buildmodel::store_projects` (single scoped delete = replace-on-rerun; `build_target` shares its fact type with the legacy payload, discriminated by `id` presence).
- **`strata diff` build-model domain**: `SemanticSnapshot.build_entities` carries `BuildEntityRecord`s for every lowered build system; ids/payloads are relativized to the snapshot root so revisions at different absolute paths compare equal.
- **Cadence audit**: `docs/audits/2026-12-12-night-batch-audit.md` — 4 findings; **AUDIT-BUILD-006** (manifest-alias project-id collisions) resolved same-day by merging same-id projects in `store_projects`/`collect_canonical_build_entities`.
- Housekeeping: `MavenModel.dependencies` doc comment corrected; findings-index stats corrected (was stale: Open 1→0, Resolved 17→18 before the new audit); effort-level docs committed (`8159f0d`).

**Status:**
- [x] Complete (session scope for this batch; night scope is open-ended — see What Remains)

**PR:** https://github.com/syntacticsinner/strata/pull/254 — `feature/night-session-batch` → `main`, 8 commits. CI: conventional-title, cargo-deny, unused-deps passed; `build, test, clippy, fmt` was pending at handoff time — check `gh pr checks 254` before merging. **Merge was NOT performed** (PR skill stops at creation; kickoff autonomy permits merge at coherent boundaries — merge once green if continuing the batch workflow).

## What You Inspected

**Files examined:**
- `core/src/build/project.rs` — merge semantics, `MANIFEST_FILE_NAMES`/`lower_manifest` dispatch, id construction (`<kind>:<root>`), `lower_compile_commands` payload contents
- `core/src/fact_store.rs` — new `Fact` variants, `canonical_payload` project injection, `index_columns`, all `deserialize_fact` arms
- `cli/src/buildmodel.rs` — `discover_entries`, `store_projects`, `merge_alias_entries`, `store_diagnostics`, `relativize`
- `cli/src/diff.rs` — `collect_canonical_build_entities`, `rewrite_entity_strings`, record-id synthesis
- `core/src/diff.rs` — `BuildEntityRecord`, `diff_domain("build-model")`, `build_entity_change_detail`
- `cli/src/concepts.rs` — `load_context` canonical discovery (ungated, shared with diff)
- `cli/src/analyze.rs`, `cli/src/main.rs` — analyze wiring + JSON/human summary output

**Documentation read:**
- `docs/development/agent-session-types.md`, `agent-kickoff-prompt.md`, `agent-cadence.md` — session procedure
- `docs/development/implementation-roadmap.md` §2.1–2.7 — Phase 2 state
- `docs/audits/*` — audit program docs for the cadence audit

## What You Changed

**Files created:**
- `docs/audits/2026-12-12-night-batch-audit.md` — change-level audit report

**Files modified:**
- `core/src/build/project.rs` — `Eq` derives on canonical types; merge dedup fix; regression tests
- `core/src/fact_store.rs` — 7 new `Fact` variants + serialize/deserialize/index arms
- `core/src/diff.rs` — `BuildEntityRecord` + `build-model` diff domain
- `cli/src/buildmodel.rs` — `discover_entries`, `BuildFactCounts`, `store_projects`, `merge_alias_entries`
- `cli/src/analyze.rs` — build-model pass stores all fact families; new summary fields
- `cli/src/diff.rs` — canonical entity collection with checkout-relative ids
- `cli/src/main.rs` — analyze output fields
- `core/src/build/maven.rs` — doc comment fix only
- Docs: `project-status.md`, `repository-map.md`, `implementation-roadmap.md`, `findings-index.md`, `agent-session-types.md`, `agent-kickoff-prompt.md`, `agent-cadence.md`, `near-term-phase-2.md`

## What Remains

**Open audit findings (all Low/latent except where noted):**
- **AUDIT-BUILD-007** — `edge:` diff record id omits `conditions`; fix before any lowering emits conditioned edges
- **AUDIT-BUILD-008** — absolute paths persist in nested fact payloads (`BuildUnit.root`, compile-command `argv`/`workdir`, target `sources`/`outputs`); relativize at store time or document
- **AUDIT-BUILD-009** — `variant-source` record id uses unrewritten `expression`; rewrite through replacements first
- Older open items unchanged: F1/F3 (variant/version-gated checks, in progress), AUDIT-PERF-001 (#57), AUDIT-SEC-001 (#42, python parser nesting)

**Roadmap candidates for next session:**
- 2C frontend depth (type info, `#[cfg]` awareness gaps per roadmap 2.1 tail)
- 2.4 remaining deeper semantics (Cargo profile application to dep graph, CMake cache vars, npm semver resolution — mostly documented as out-of-scope/unmodeled)
- 2.5 plugin system remainder (stronger sandboxing, v2 protocol)
- 2.6 CLI/tooling continuation
- `@tsconfig/*` package-specifier resolution in tsconfig `extends` — blocked on a decision record (node_modules boundary policy)

## Where to Look

- Fact persistence: `cli/src/buildmodel.rs::store_projects`, `core/src/fact_store.rs` (`Fact` enum ~line 287, `deserialize_fact` ~line 2812)
- Diff domain: `cli/src/diff.rs::collect_canonical_build_entities`, `core/src/diff.rs::diff_snapshots`
- Merge semantics: `core/src/build/project.rs::BuildProject::merge` (~line 409)
- Audit findings: `docs/audits/findings-index.md` rows AUDIT-BUILD-006–009; report `docs/audits/2026-12-12-night-batch-audit.md`
- Prior handoff: `docs/reports/handoff-2026-12-11-maven-gradle-buildmodel.md`

## Verification Performed

```bash
cargo build --workspace --all-targets
cargo test --workspace        # all green (425 core, 352 cli, frontend suites)
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

- `strata analyze` on `tests/fixtures/vertical-slice`: 2 projects, 10 targets, 6 edges persisted; rerun replaces cleanly
- New tests: `merge_edge_dedup_includes_conditions`, `merge_dedups_variants_and_diagnostics`, `store_projects_persists_canonical_facts_and_replaces_on_rerun`, `store_projects_merges_manifest_aliases`, `snapshot_includes_canonical_build_entities`, `diff_reports_canonical_build_model_changes`

## What You Learned

- **Canonical identity is the fragile seam**: `<kind>:<root>` project ids and synthesized diff record ids must be stabilized per consumer; manifest aliases proved this concretely (AUDIT-BUILD-006).
- **`build_target` fact-type sharing** works but is subtle: canonical and legacy payloads coexist, discriminated by `id` presence — documented in the variant doc comments.
- **`load_context` discovers canonical projects ungated** — `strata diff`/`concepts` lower every manifest regardless of `[analysis] enabled`; consistent with existing concept-evidence behavior but worth knowing.
- Process note: two test failures mid-increment were assertion bugs (wrong id-prefix expectation; package spec embedded in record id making version bumps look like remove+add) — package identity is now name+section kind so spec changes read as `Modified`.
