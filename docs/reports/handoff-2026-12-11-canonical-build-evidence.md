# Handoff — Canonical Build Evidence + `strata-build-model/1`

## Task Summary

**What was the task?**
Autonomous `work` session at **large** effort, continuing roadmap Phase 2 from the prior session's report (`agent-session-2026-12-11-audit-followups-build-model.md`): complete 2B acceptance criteria (concept profiles consuming canonical `BuildProject` targets), B5 build diagnostics-as-facts, and the `strata-build-model/1` payload.

**What did you accomplish?**
All three items landed on `feature/canonical-build-evidence` (PR #251, two commits):

- **2B acceptance** — `cli::buildmodel::discover` lowers every recognized build manifest in a scanned repo via the new shared `core::build::project::lower_manifest`/`MANIFEST_FILE_NAMES` dispatch; `cli::concepts` unions canonical target mentions (name, sources, outputs, command consumes/produces, `depends_on` edge closures) with the existing Makefile recipe-text stage evidence. Concept profiles are no longer Makefile-only.
- **compile_commands** — entries now yield per-entry `Artifact` targets.
- **2B/B5** — `strata analyze` persists `BuildProject` diagnostics as `diagnostic` facts under the `build-model` producer (`cli::buildmodel::store_diagnostics`, `delete_for_source` replace-on-rerun, gated on the `build-model` engine).
- **2G/G2** — `strata build-model --json` emits `{"schema":"strata-build-model/1","project":{...}}` as the `strata-result/1` envelope payload via `cli::buildmodel::payload`; `plugin::SUPPORTED_PAYLOADS` now advertises `strata-build-model/1` and `strata-diagnostics/1` (the latter was already implemented but unadvertised).

**Status:**
- [x] Complete (PR #251 open; merge pending CI/review)

## What You Inspected

**Files examined:**
- `core/src/build/project.rs` — lowering API surface; added `MANIFEST_FILE_NAMES`, `lower_manifest`, per-entry compile-command targets
- `cli/src/concepts.rs` — `ProjectContext`/`load_context`/`stage_evidence`; union of canonical + Makefile-text evidence
- `cli/src/main.rs` — `build_model_command`, `print_model_json`, `canonical_build_project`/`manifest_kind_for_file` (refactored to shared `lower_manifest`)
- `cli/src/analyze.rs` — pass composition; added `build-model` diagnostics pass
- `core/src/plugin.rs` — `SUPPORTED_PAYLOADS`
- `core/src/fact_store.rs` — `delete_for_source`/`delete_for_source_and_variant` semantics
- `docs/architecture/payload-catalog.md`, `docs/decisions/plugin-payload-catalog.md` — payload contract

**Documentation read:**
- `docs/development/agent-session-types.md`, `agent-kickoff-prompt.md`, `agent-cadence.md` — session procedure + cadence
- `docs/planning/near-term-phase-2.md` — 2B/B5/2G scope
- `docs/decisions/canonical-build-model.md` — canonical model fields

**Areas investigated:**
- `cli::buildmodel` (new module) — repo-wide manifest discovery + diagnostics fact persistence + payload producer
- Fact-store diagnostic pipeline — `dataflow.parse`/`entities.parse` precedent for producer-tagged `diagnostic` facts

## What You Changed

**Files created:**
- `cli/src/buildmodel.rs` — `discover`, `store_diagnostics`, `payload` (`strata-build-model/1`), `DIAGNOSTICS_PRODUCER`, unit tests

**Files modified:**
- `core/src/build/project.rs` — `MANIFEST_FILE_NAMES`, `lower_manifest`, per-entry `Artifact` targets in `lower_compile_commands`
- `core/src/concepts.rs` — supporting type/test updates for stage-evidence union
- `core/src/plugin.rs` — `SUPPORTED_PAYLOADS` += `strata-build-model/1`, `strata-diagnostics/1`
- `cli/src/concepts.rs` — `ProjectContext` lowers all manifests; `stage_evidence` returns canonical+text union
- `cli/src/analyze.rs` — `build-model` pass persists diagnostics; `AnalyzeSummary.build_diagnostics`
- `cli/src/lib.rs` — `pub mod buildmodel`
- `cli/src/main.rs` — `build-model --json` emits versioned payload; uses shared `lower_manifest`
- `cli/tests/integration.rs` — updated stage-evidence/compile_commands assertions; new `analyze_stores_build_diagnostics_facts`
- `docs/development/implementation-roadmap.md`, `docs/planning/near-term-phase-2.md`, `docs/project-status.md`, `docs/repository-map.md`, `docs/architecture/payload-catalog.md`, `docs/decisions/plugin-payload-catalog.md` — freshness updates

**Dependencies added:** none.

## What Remains

**Unfinished work:**
- [ ] PR #251 merge — CI/review pending at handoff time
- [ ] 2C frontend depth — next roadmap item per prior report
- [ ] Maven/Gradle `BuildProject` lowerings — explicitly deferred (parsers exist as `strata maven`/`strata gradle`)
- [ ] `BuildProject` fact-family persistence (`build_project`/`build_target`/`build_edge`/`package_dependency` facts) — deferred; only diagnostics persist today

**Known issues:**
- `strata build-model` detects a single manifest (first match wins); `cli::buildmodel::discover` covers the repo-wide case for concepts/analyze but there is no CLI command emitting a merged multi-manifest `BuildProject` (`BuildProject::merge` exists unused by CLI)

**Follow-up tasks:**
- [ ] Change-level audit over PRs #248–#251 once #251 merges (see cadence note below)
- [ ] 2C frontend depth items from `near-term-phase-2.md`

## Where to Look

**For the next person working on this:**
- Start here: `cli/src/buildmodel.rs` — discovery, diagnostics persistence, payload producer
- Key files: `core/src/build/project.rs` (`lower_manifest`, `MANIFEST_FILE_NAMES`), `cli/src/concepts.rs` (`stage_evidence`, `ProjectContext`), `cli/src/analyze.rs` (build-model pass)
- Key functions: `project::lower_manifest`, `buildmodel::discover`, `buildmodel::store_diagnostics`, `buildmodel::payload`, `concepts::stage_evidence`
- Related decisions: `docs/decisions/canonical-build-model.md` (Accepted), `docs/decisions/plugin-payload-catalog.md`, `docs/decisions/structured-query-results.md`

**For understanding the context:**
- Background: `docs/planning/near-term-phase-2.md` (2B/2G sections), `docs/architecture/payload-catalog.md`
- Prior work: `docs/reports/agent-session-2026-12-11-audit-followups-build-model.md`

## Verification Performed

**Tests run:**
```bash
cargo build --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
cargo run -q -p strata-cli -- build-model tests/fixtures/cargo-sample --json
```

**Results:**
- All tests passed; build succeeded; clippy clean; fmt clean
- `--json` smoke test confirms `results.schema == "strata-build-model/1"` with `project` nested

**Manual checks:**
- [x] `analyze_stores_build_diagnostics_facts` — compile-commands fixture yields exactly 1 `build-model` diagnostic fact; rerun replaces
- [x] Stage-evidence union — cargo-sample `app/src/lib.rs` now carries canonical stage evidence (previously asserted empty)

## What You Learned

**Surprises or discoveries:**
- `Diagnostic.producer` inside `BuildProject.diagnostics` is `"build-project"` while the fact-level provenance producer is `"build-model"` — two different tags on the same fact; tests assert the inner one
- `strata-diagnostics/1` was implemented (CLI + facts) but missing from `SUPPORTED_PAYLOADS`; fixed alongside the build-model payload

**Things that didn't work:**
- None blocking; `cargo fmt --check` initially failed on import ordering/line wraps — resolved with `cargo fmt --all`

## Uncertainty

**What you couldn't verify:**
- Real-world manifest coverage beyond fixtures — `lower_manifest` dispatch is unit-tested per kind but not exercised against a large polyglot repo
- Whether consumers want `strata-build-model/1` also emitted by a repo-wide merged-project command (does not exist yet)

**Assumptions made:**
- Per-parser `--json` commands stay unversioned per payload-catalog — only `strata build-model` emits `strata-build-model/1`

## Risks

**Risks introduced:**
- Stage evidence now unions canonical targets — profiles may gain stage tags on repos with non-Makefile manifests; intended behavior per 2B, but concept-suite goldens could shift on external repos (none in-repo failed)

**Existing risks this affects:**
- `SUPPORTED_PAYLOADS` grew by two entries — additive per plugin-payload-catalog rules; plugins negotiating payloads see new options

## Documentation Updates

**Documentation updated:**
- `docs/development/implementation-roadmap.md` — 2B status bullet
- `docs/planning/near-term-phase-2.md` — 2B current-state bullet
- `docs/project-status.md` — new canonical-build-evidence bullet
- `docs/repository-map.md` — `cli/src/buildmodel.rs`, updated `concepts.rs`/`analyze.rs` entries
- `docs/architecture/payload-catalog.md` — `strata-build-model/1` status → implemented
- `docs/decisions/plugin-payload-catalog.md` — payload table rows → implemented/advertised

## Cadence Notes

- **Audit trigger — deferred (recorded):** last session-batch audit covered PRs #245/#246 (2026-12-11). Items landed since: #248 (audit-resolution fixes, not new scope), #249 (2B/B1 — one roadmap item), #251 pending merge (2B acceptance + B5 + G2 ≈ two more items once merged). Total ≈ 3 distinct roadmap items — low end of the 3–5 threshold, and #251 is unmerged so its items aren't "completed" on `main` yet. **Next session should run a change-level audit over PRs #248–#251 after merge.**
- **Decision/research triggers:** none hit — `canonical-build-model` already Accepted; no new external questions.
- **Report trigger:** this handoff + session summary satisfies the work-session stop condition; no separate milestone report warranted (single-phase increment, not a mission).

## Commits

**Commit messages:**
```
4ea1b57 - feat(concepts): canonical build targets feed stage evidence + build diagnostics facts (2B)
75471e2 - feat(cli): emit strata-build-model/1 payload + advertise in SUPPORTED_PAYLOADS (2G/G2)
```

**Branch:** `feature/canonical-build-evidence` → PR #251
