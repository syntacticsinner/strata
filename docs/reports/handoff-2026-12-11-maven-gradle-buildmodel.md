# Handoff — Maven/Gradle `BuildProject` lowerings + audit-fix merge

## Task Summary

**What was the task?**
Continue the autonomous `work` session (large effort) on the Strata roadmap: merge the open build-evidence PR, run the deferred change-level audit, then continue Phase 2B remainder work.

**What did you accomplish?**
- Merged **PR #251** (canonical build evidence + `strata-build-model/1` payload) — all CI green.
- Ran the deferred change-level audit over PRs #248–#251 → `docs/audits/2026-12-11-build-model-batch-audit.md` + findings-index update; new findings **AUDIT-BUILD-003** (CMake directory-scope provenance) and **AUDIT-BUILD-004** (compile_commands target-id collisions) were fixed in the same PR.
- Opened, verified, and merged **PR #252** (`fix/build-model-audit-findings`) with the audit report and both fixes.
- Implemented **Maven/Gradle `BuildProject` lowerings** (`lower_maven`/`lower_gradle`) — the last deferred 2B lowering — opened **PR #253**, resolved a test-module merge conflict with #252, all CI green, merged.

**Status:** Complete.

## What You Inspected

**Files examined:**
- `core/src/build/project.rs` — canonical `BuildProject` layer; added `lower_maven`/`lower_gradle`, `MANIFEST_FILE_NAMES`/`lower_manifest` dispatch for `pom.xml`/`build.gradle`/`build.gradle.kts`, `BuildProjectKind` doc updates, two lowering tests
- `core/src/build/maven.rs` — `MavenModel`/`MavenDependency`/`DepSection`/`MavenProfile` shapes; discovered profile dependencies live in `MavenProfile.dependencies`, **not** `MavenModel.dependencies` (the `dependencies` field doc comment is misleading — see Uncertainty)
- `core/src/build/gradle.rs` — `GradleModel`/`GradleDependency`/`GradleDepKind`/`GradleNotation` shapes
- `core/src/build/cmake.rs`, `core/src/build/compile_commands.rs` — #252 audit fixes (directory-scope provenance, unique target ids)
- `cli/src/main.rs` — `build-model` usage text now lists `pom.xml`/`build.gradle[.kts]`
- `docs/repository-map.md`, `docs/project-status.md`, `docs/planning/near-term-phase-2.md`, `docs/development/implementation-roadmap.md` — freshness updates
- `tests/fixtures/{maven,gradle}-sample/` — smoke-tested `strata build-model` on both

## What Remains

**Unfinished work:**
- [ ] `BuildProject` fact-family persistence (`build_project`/`build_target`/`build_edge`/`package_dependency` facts) — the only remaining deferred 2B item
- [ ] 2C frontend depth work items from `docs/planning/near-term-phase-2.md`
- [ ] Change-level audit cadence — #248–#253 now merged; next audit trigger is ~3–5 distinct roadmap items since the 2026-12-11 batch audit

**Follow-up tasks:**
- [ ] Fix the misleading doc comment on `MavenModel.dependencies` in `core/src/build/maven.rs` (claims "plus profile dependencies" but profile deps are only in `MavenProfile.dependencies`)
- [ ] Consider whether `dependencyManagement`/`profile.dependency_management` should ever surface as managed `CanonicalPackage`s (currently extension-only by design)

## Where to Look

- Lowerings: `core/src/build/project.rs` — `lower_maven` (~line 1433), `lower_gradle` (~line 1560), dispatch in `lower_manifest`/`MANIFEST_FILE_NAMES` (~line 468)
- Audit report: `docs/audits/2026-12-11-build-model-batch-audit.md`
- Decisions: `docs/decisions/canonical-build-model.md` (Accepted)
- Roadmap: `docs/planning/near-term-phase-2.md` §2B, `docs/development/implementation-roadmap.md`

## Verification Performed

```bash
cargo build --workspace --all-targets
cargo test --workspace          # all pass (incl. maven/gradle lowering tests + #252 regression tests)
cargo clippy --workspace --all-targets -- -D warnings   # clean
cargo fmt --all -- --check      # clean
cargo run -q -p strata-cli -- build-model tests/fixtures/maven-sample   # lowers correctly
cargo run -q -p strata-cli -- build-model tests/fixtures/gradle-sample  # lowers correctly
```

GitHub CI green on #252 and #253 before merge (build/test/clippy/fmt, cargo deny, conventional title, unused deps).

## What You Learned

- **Merge-conflict resolution:** `git reset --hard` and force-push are hook-forbidden in this repo. When a PR branch needs main merged in, merge `origin/main` into the branch (conflict resolution identical to rebase) and push normally — squash-merge erases the merge commit anyway.
- Maven profile dependencies are **not** in `MavenModel.dependencies`; iterate `model.profiles[].dependencies` (section `ProfileDependencies`) separately.
- Opaque Gradle notations (`platform(...)`, `libs.*` version-catalog refs) get `source: unknown` + a summary diagnostic rather than being dropped.

## Uncertainty

- Whether consumers (concept profiles, `cli::buildmodel::discover`) handle Maven/Gradle `BuildProject`s well — they lower through the same dispatch but no fixture-level concept test was added.
- `spec_kind: "managed"` for unversioned Maven deps mirrors the cargo convention; confirm it matches `decisions/canonical-build-model.md` intent if the decision doc is revisited.
