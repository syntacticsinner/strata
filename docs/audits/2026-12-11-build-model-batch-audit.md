# Change-Level Audit — PRs #248–#251 (canonical build model batch)

## Audit metadata

**Audit title:** Session-batch change-level audit — canonical `BuildProject`, concept stage evidence, `strata-build-model/1`

**Audit type:** Build, configuration, and variant-model audit (with data-model/provenance aspects)

**Audit scale:** Change-level audit (batch of four merged PRs)

**Auditor:** Devin

**Date:** 2026-12-11

**Scope:** PRs #248 (`673ebf6`, audit-finding fixes), #249 (`c15199d`, canonical `BuildProject` + tsconfig `field_sources`), #250 (`b444bfe`, docs-only report — no code inspected), #251 (`4d46bcf`, concept stage evidence + build diagnostics facts + `strata-build-model/1` payload). Inspected the merged diffs and the resulting files on `main`.

**Timebox:** Single session checkpoint (cadence trigger deferred from the prior session)

## Context and objectives

**Why this audit?**
Session cadence requires a scoped audit every 3–5 completed roadmap items; the prior session deferred it pending #251's merge. With #251 merged, PRs #248–#251 represent ~3 distinct roadmap items (2B/B1 canonical model, 2B acceptance + B5 diagnostics, 2G/G2 payload).

**What are we trying to learn?**
- Do the new canonical lowerings produce correct repo-relative paths and stable ids?
- Do the new fact producers (build diagnostics) and payload (`strata-build-model/1`) honor provenance/replace-on-rerun contracts?
- Did the audit-finding fixes (#248) introduce regressions?

**What triggered this audit?**
Deferred cadence trigger recorded in `docs/reports/handoff-2026-12-11-canonical-build-evidence.md`.

## Evidence inspected

**Files and directories:**
- [x] `core/src/build/project.rs` (full file, ~1570 lines) — all seven `lower_*` functions, `lower_manifest`/`MANIFEST_FILE_NAMES`, `BuildProject::merge`
- [x] `core/src/build/cmake.rs` (target/source recording, `follow_include`/`follow_subdirectory`, `process_file_scoped`) — to verify what path basis `CMakeTarget.sources`/`CMakeGenerated` outputs use
- [x] `core/src/build/compile_commands.rs` (`resolved_file`/`resolved_output`/`defined_macros`) — path-resolution basis for lowered commands/targets
- [x] `core/src/build/tsconfig.rs` diff in #249 — `field_sources` provenance mechanics
- [x] `cli/src/buildmodel.rs` (full file) — `discover`, `store_diagnostics`, `payload`
- [x] `cli/src/concepts.rs` diff in #251 — `canonical_indexes`, `canonical_closures`, `canonical_rel_path`/`normalize_lexical`, `stage_evidence` union
- [x] `cli/src/concepts.rs` + `core/src/build/tsconfig.rs` diff in #248 — `apply_overrides` rank routing, byte-verbatim JSONC stripping
- [x] `cli/src/analyze.rs` — build-model pass placement, engine gating, provenance scope
- [x] `cli/src/main.rs` diff — `canonical_build_project` refactor onto `lower_manifest`, `--json` payload wiring, analyze summary field
- [x] `core/src/plugin.rs` — `SUPPORTED_PAYLOADS` additions
- [x] `core/src/scan.rs` — `SKIP_DIRS` (`.git`, `target`, `node_modules`, `.svn`, `.hg`), root canonicalization in `scan_repository_inner`
- [x] `cli/src/diagnostics.rs` — confirms `strata-diagnostics/1` payload exists (advertised in #251)

**Tests:**
- [x] New unit tests in `project.rs` (makefile/cargo/package_json/compile_commands lowerings), `buildmodel.rs` (discover/payload/store_diagnostics replace-on-rerun), `concepts.rs` (stage-evidence union assertion on the fixture), `tsconfig.rs` (`field_sources` provenance, non-ASCII regression)
- [x] CI green on all four PRs (build/test/clippy/fmt/cargo-deny/unused-deps)

**Coverage limits:**
- Did not run the corpus pilot (`strata corpus run`) against real repos — lowerings are fixture-tested only.
- Did not exhaustively re-audit the pre-existing native parsers (`cargo.rs`, `meson.rs`, `package_json.rs`); scope was the delta plus the lowering layer.
- `cli/tests/integration.rs` additions reviewed via diff stat and targeted reads, not line-by-line.

## Findings

**Finding 1:**
- **ID:** AUDIT-BUILD-003
- **Finding:** `lower_cmake` joins every target/custom-command path against the *root* manifest directory, but `CMakeTarget.sources`, `CMakeGenerated.outputs`, and `CMakeGenerated.depends_on` are stored verbatim relative to whichever file declared them — targets declared in `add_subdirectory()`'d `CMakeLists.txt` files (and, per the parser's own `dir` tracking, `include()`'d files) get wrong repo-relative paths in the canonical model.
- **Affected area:** `core/src/build/project.rs` (`lower_cmake`, ~lines 861–931); root cause spans `core/src/build/cmake.rs` (`CMakeTarget`/`CMakeGenerated` record no declaring directory)
- **Evidence:** `make_target` stores `args` verbatim (`cmake.rs:903-910`); `process_file_scoped` sets `Processor.dir` to each followed file's parent (`cmake.rs:365-368`) but nothing propagates that dir onto the recorded target; `lower_cmake` does `join_slash(&root, s)` for sources, generated outputs, and `depends_on` consumes (`project.rs:896, 922-927`). For `add_subdirectory(sub)` + `add_executable(app main.c)` inside `sub/CMakeLists.txt`, CMake resolves `main.c` against `sub/`, but the canonical target claims `<root>/main.c`.
- **Impact:** Medium — `strata build-model`/`strata-build-model/1` emits incorrect `sources`/`outputs`/`consumes`/`produces` for subdirectory-declared targets, and `cli::concepts` canonical stage evidence misses the real files (mentions keyed on wrong paths).
- **Likelihood:** Certain for any CMake project using `add_subdirectory` with file-relative sources — a very common layout.
- **Confidence:** High — directly observed in code; no test covers subdirectory target lowering.
- **Type:** Observed defect
- **Recommended action:** Record the declaring directory (or pre-joined root-relative path) on `CMakeTarget`/`CMakeGenerated` at parse time — e.g. resolve sources against `Processor.dir` when the command is recorded — then have `lower_cmake` join against the manifest root only for already-relative entries. Add a fixture test with `add_subdirectory`.
- **Status:** Open
- **Follow-up link:** TBD (roadmap 2B hardening)

**Finding 2:**
- **ID:** AUDIT-BUILD-004
- **Finding:** `lower_compile_commands` derives each `Artifact` target's canonical id name from the output's *file name* (or source stem fallback). Two entries whose outputs share a basename (`build/a/main.o`, `build/b/main.o`) or whose sources share a stem produce duplicate `build-target:<proj>:artifact:<name>` ids within one `BuildProject`.
- **Affected area:** `core/src/build/project.rs` `lower_compile_commands` (~lines 1254–1279)
- **Evidence:** `name` is `Path::new(o).file_name()` of the resolved output, else `file_stem()` of the source; `project.target_id(Artifact, &name)` embeds only that basename. `targets` is a `Vec` with no intra-lowering dedup (unlike `merge`, which dedups by id later-wins). Downstream, `canonical_closures`/`canonical_indexes` key closures by target id, so colliding entries overwrite each other's dependency closures.
- **Impact:** Low–Medium — duplicate canonical ids in the payload; stage-evidence closures for colliding entries are lost; consumers keying on target id see ambiguous identity.
- **Likelihood:** Medium — real compile DBs routinely emit same-basename objects in different directories.
- **Confidence:** High — directly observed in code; no collision test exists.
- **Type:** Observed gap (latent identity defect)
- **Recommended action:** Disambiguate the canonical name — e.g. use the output/source path relative to the database directory (or append the entry index on collision). Add a two-entry same-basename test.
- **Status:** Open
- **Follow-up link:** TBD

**Finding 3:**
- **ID:** AUDIT-BUILD-005
- **Finding:** `BuildProject::merge` dedups `edges` on `(kind, from, to)` and `targets`/`commands` later-wins by id, silently discarding the loser's `conditions`/payload differences; `members`/`variants`/`diagnostics` always append (possible duplicates).
- **Affected area:** `core/src/build/project.rs` `BuildProject::merge` (~lines 407–453)
- **Evidence:** edge dedup compares only `kind`/`from`/`to` — two `depends_on` edges differing only in `conditions` collapse to the first; target dedup replaces wholesale so a later fragment's target silently wins; `variants`/`diagnostics` have no dedup at all.
- **Impact:** Low — `merge` is currently unused by the CLI (single-manifest `strata build-model`; `discover` keeps projects separate), so this is latent until a merged multi-manifest command lands.
- **Likelihood:** Medium once merge is wired to a repo-wide command.
- **Confidence:** High — directly observed; behavior is documented in the doc comment but the conditions-dropping is not called out.
- **Type:** Improvement opportunity / latent risk
- **Recommended action:** When wiring `BuildProject::merge` to a CLI surface, decide edge-merge semantics for `conditions` (union? keep both as separate edges?) and dedup `variants`/`diagnostics` by content. Record the choice in `canonical-build-model` or a follow-up note.
- **Status:** Open
- **Follow-up link:** TBD

**Positive observations:**
- `store_diagnostics` provenance is correct: producer `build-model`, `source` = canonicalized repo root, replace-on-rerun via `delete_for_source` scoped to that producer+prefix; variant handling matches the established `delete_for_source` semantics.
- `strata-diagnostics/1` was genuinely implemented before being advertised — the `SUPPORTED_PAYLOADS` fix in #251 is accurate, not aspirational.
- `canonical_rel_path`/`normalize_lexical` correctly reject paths escaping the repo root and handle `.`/`..`; scanner `SKIP_DIRS` already excludes `node_modules`/`target`/`.git`, bounding manifest discovery.
- #248's fixes are tight: byte-verbatim JSONC stripping with a non-ASCII regression test, and override downgrade notes routed to `relation_notes` with a dedicated test.
- `field_sources` provenance in tsconfig correctly implements tsc's per-origin relative-path rule, including the `absorb` overwrite semantics.

## Summary

**Overall assessment:**
The batch is in good shape — contracts (schema version, provenance, replace-on-rerun, payload versioning) are honored and CI is green. Two real defects found, both in the new lowering layer: CMake subdirectory path rebasing (AUDIT-BUILD-003, the more significant one) and compile-command target-id collisions (AUDIT-BUILD-004). One latent merge-semantics concern (AUDIT-BUILD-005) to settle before `BuildProject::merge` gets a CLI surface.

**Key themes:**
- Path-basis correctness is the weak point of the lowering layer: parsers record paths relative to different bases (manifest dir, declaring file dir, entry `directory`), and lowerings must rebase carefully. CMake is the current gap.
- Canonical id stability needs collision handling as soon as real-world inputs (same-basename objects, merged projects) arrive.

**Areas of concern:**
- `lower_cmake` path rebasing (AUDIT-BUILD-003)
- compile_commands id collisions (AUDIT-BUILD-004)
- `merge` semantics unexercised (AUDIT-BUILD-005)

## Recommendations

**Immediate actions (high priority):**
- [ ] Fix `lower_cmake` subdirectory path rebasing (AUDIT-BUILD-003) — candidate for the next 2B-hardening increment
- [ ] Disambiguate compile_commands artifact target ids (AUDIT-BUILD-004)

**Short-term actions (medium priority):**
- [ ] Decide `merge` edge/variant/diagnostic semantics before exposing a merged-project command (AUDIT-BUILD-005)
- [ ] Run `strata corpus run` once the corpus checkouts exist to exercise lowerings on real repos

**Long-term actions (low priority):**
- [ ] Consider a shared "declaring file dir" field across native build models so lowerings never guess path bases

**Process improvements:**
- [ ] Add a lowering-fixture convention: each `lower_*` should have a test with inputs declared in a non-root file (subdir/include) before the parser family is considered done

## Follow-up

**Who is responsible for follow-up?**
Recorded in `findings-index.md`; next `work` session should pick up AUDIT-BUILD-003/004 as roadmap-adjacent fixes.

**When should this audit be repeated?**
After the next 3–5 roadmap items, or immediately after AUDIT-BUILD-003/004 land (change-level re-check).

**How will findings be tracked?**
`docs/audits/findings-index.md`.

## Related documentation

- [`finding-format.md`](finding-format.md)
- [`findings-index.md`](findings-index.md)
- [`../decisions/canonical-build-model.md`](../decisions/canonical-build-model.md)
- Prior audit: [`2026-12-11-session-batch-audit.md`](2026-12-11-session-batch-audit.md)

## Last updated

2026-12-11
