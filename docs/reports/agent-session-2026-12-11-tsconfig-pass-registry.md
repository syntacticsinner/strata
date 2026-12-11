# Agent Session Handoff — 2026-12-11 (work / large)

## Task Summary

**What was the task?**
Autonomous `work` session at `large` effort: land prior-session work, then implement multiple roadmap items in batched PRs per `docs/development/agent-kickoff-prompt.md` and `agent-cadence.md`.

**What did you accomplish?**
- Landed prior-session branch `feature/agent-dev-support` (6 commits: agent-dev env, verification-audit fixes F1–F7, planning reconciliation) as PR #244, merged `f9e6ead`.
- PR #245 (`0a8aad9`, merged): tsconfig/jsconfig build model (`core::build::tsconfig`, `strata tsconfig`, `versions` target/lib detection — 2C TS-ecosystem slice); `[concepts] disable` builtin override + override dispute surfacing (2F/F5 remainder).
- PR #246 (`89b05af`, merged): data-flow pass-name consumer consolidation onto `core::dataflow::ANALYSES`/`core::passes::PASSES` — `--analysis` validation, usage text, `analyze --with-dataflow`, `dataflow --json` `pass` metadata; unknown analysis names now error instead of silently running reaching-definitions (2D/D1 consumer slice).
- Cadence: change-level audit `docs/audits/2026-12-11-session-batch-audit.md` (3 findings, all Open) + findings-index update.

**Status:**
- [x] Complete

## What You Inspected

**Files examined:**
- `core/src/build/tsconfig.rs` — full parser/merge/strip passes (audit)
- `core/src/versions.rs` — `detect_tsconfig`, `normalize_ecma_target`, `ecma_lib_year`, `SKIP_DIRS`
- `core/src/config.rs` — `[concepts]` parse/merge/warnings
- `cli/src/concepts.rs` — `load_definitions_filtered`, `apply_overrides`
- `cli/src/dataflow.rs`, `cli/src/analyze.rs`, `cli/src/main.rs` — pass-name consumers
- `core/src/passes.rs` — pre-existing D1 registry (discovered mid-task; avoided duplicating it)
- `docs/planning/near-term-phase-2.md`, `docs/development/implementation-roadmap.md` — item selection and status annotations

**Documentation read:**
- `docs/development/agent-session-types.md`, `agent-kickoff-prompt.md`, `agent-cadence.md` — session procedure
- `docs/audits/audit-scales.md`, `audit-template.md`, `finding-format.md` — audit program
- `docs/reports/README.md`, `docs/development/handoff-template.md` — report conventions

**Areas investigated:**
- `core::build` parser family — conventions for "recorded-not-resolved" boundaries (package specifiers, node_modules)
- `core::passes`/`core::dataflow::ANALYSES` — existing registries vs. the triplicated CLI name lists
- `strata.toml` `[concepts]` section — project-only scope rules and global-config warnings

## What You Changed

**Files created:**
- `core/src/build/tsconfig.rs` — JSONC-tolerant tsconfig/jsconfig parser, extends merge, typed `CompilerOptions`
- `tests/fixtures/tsconfig-sample/` — base/app/lib fixture tree
- `docs/audits/2026-12-11-session-batch-audit.md` — session-batch audit
- `docs/reports/agent-session-2026-12-11-tsconfig-pass-registry.md` — this file

**Files modified:**
- `core/src/versions.rs` — tsconfig target/lib → `javascript` version detection
- `core/src/config.rs` — `[concepts] disable` parsing + `concept_disable` field
- `cli/src/concepts.rs` — `load_definitions_filtered`, dispute-surfacing `apply_overrides`
- `cli/src/main.rs` — `tsconfig` arm, registry-derived `--analysis` validation/usage, `concepts.disable` in `strata config`
- `cli/src/dataflow.rs` — unknown-analysis rejection + `pass` contract in `--json`
- `cli/src/analyze.rs`, `cli/src/diff.rs` — filtered concept loading / registry use
- `cli/tests/integration.rs` — tsconfig fixture tests
- `docs/{project-status,repository-map,implementation-roadmap,near-term-phase-2,findings-index}` — status/changelog updates

**Dependencies added:** none

## What Remains

**Unfinished work:**
- [ ] AUDIT-BUILD-001 (Open): `strip_jsonc`/`strip_trailing_commas` corrupt non-ASCII UTF-8 — fix byte-wise pushes, add regression test
- [ ] AUDIT-BUILD-002 (Open): extends-merged path fields (`include`/`files`/`compilerOptions` paths) lack per-field provenance/rebasing — resolve before 2B canonical build model consumes the tsconfig model
- [ ] AUDIT-CONCEPT-001 (Open): downgrading overrides still record evidence under `supporting`
- [ ] 2B canonical `BuildProject` model (decision `canonical-build-model` still Proposed) — earliest incomplete phase item; large architectural chunk, needs decision-record update first
- [ ] 2F remaining: scope/config conditioning, concept discovery, concept-definition version migration, fuller relationship semantics
- [ ] 2D remaining: D2 CFG identity, D4+ interprocedural work beyond constant summaries, D5 profiles, D6 analyses
- [ ] 2E remaining: normalized entity table, materialized graph projections, finer invalidation, corpus-scale search benchmarks

**Known issues:**
- Audit findings above (all Open, low/medium impact, none blocking).

**Technical debt:**
- `cli::dataflow` dispatch remains a hand-maintained if-else chain keyed on analysis names — the registry validates names but does not yet drive dispatch; a table-driven refactor is possible once result shapes unify.

**Follow-up tasks:**
- [ ] Fix AUDIT-BUILD-001 — small, self-contained (priority: high per audit recommendation)
- [ ] Scope/config conditioning or concept discovery for 2F — next bounded concept item
- [ ] 2B canonical build model — phase-level item; start with decision record + one-parser lowering slice

## Where to Look

**For the next person working on this:**
- Start here: `docs/audits/2026-12-11-session-batch-audit.md` — the three Open findings
- Key files: `core/src/build/tsconfig.rs`, `core/src/config.rs` (`concept_disable`), `cli/src/concepts.rs` (`load_definitions_filtered`, `apply_overrides`), `core/src/passes.rs`, `core/src/dataflow.rs` (`ANALYSES`)
- Key functions: `parse_tsconfig`, `load_merged`, `resolve_extends`, `strip_jsonc`, `load_definitions_filtered`, `apply_overrides`, `cli::dataflow::run`, `cli::analyze::run_dataflow`
- Related decisions: `docs/decisions/canonical-build-model.md` (Proposed), `docs/decisions/concept-definition-files.md`, `docs/decisions/compile-command-variants.md`

**For understanding the context:**
- Background: `docs/planning/near-term-phase-2.md` (2B/2C/2D/2F sections with landed annotations)
- Architecture: `docs/architecture/analysis-engines.md`, `docs/architecture/concepts.md`
- Prior work: PRs #244 (agent-dev support + verification-audit fixes), #245, #246; `docs/reports/state-of-strata-2026-12-11.md`

## Verification Performed

**Tests run:**
```bash
cargo build
cargo test --workspace        # green (all binaries, incl. new tsconfig/concepts tests)
cargo clippy --workspace --all-targets -- -D warnings   # clean
cargo fmt --all -- --check    # clean
```

**Results:**
- All tests passed; build succeeded; clippy/fmt clean on both PRs; CI green before each merge.

**Manual checks:**
- [x] `strata dataflow <file> --analysis bogus` → usage error (previously silent default)
- [x] `strata dataflow <file> --analysis liveness --json` → `results.pass` carries the `core::passes` contract record
- [x] `strata tsconfig`/`versions` exercised against `tests/fixtures/tsconfig-sample`

## What You Learned

**Surprises or discoveries:**
- `core::passes::PASSES` + `core::dataflow::ANALYSES` already existed (landed in the prior session's PR #244) — an initial implementation duplicated the registry before the existing one was found; reverted and rewired consumers instead. Check `core/src/passes.rs` before adding pass metadata.
- The tsconfig extends model flattens path-bearing fields without provenance — fine for today's print-only consumers, latent trap for 2B.

**Things that didn't work:**
- First registry attempt put a second `AnalysisPass` table in `core::dataflow` — wrong layer; `core::passes` is the canonical contract home.

**Process improvements:**
- None new — cadence artifacts (audit, docs, this report) were produced in-step per `agent-cadence.md`.

## Uncertainty

**What you couldn't verify:**
- Real-world monorepo tsconfig behavior beyond the fixture (extends arrays mixing package + relative specs, `references` semantics) — model records structure, doesn't evaluate.
- Whether `javascript` (not `typescript`) is the right `language_version` name for tsconfig targets — TS capability features gate on compiler version (already detected via package.json), so `javascript` for the ECMAScript target seemed correct, but the capability-KB mapping was not deeply re-verified.

**Assumptions made:**
- Merging PRs after green CI is authorized for this session type (per kickoff autonomy rules and prior-session precedent).

**Open questions:**
- Should `strata versions` also emit a `typescript` declaration from tsconfig `compilerOptions.types`/TS-version hints? Currently only the ECMAScript target is recorded.

## Risks

**Risks introduced:**
- AUDIT-BUILD-001 UTF-8 corruption — low likelihood, medium impact; fix before tsconfig consumers rely on non-ASCII paths.
- `dataflow --json` gained a `pass` object — additive payload change; `strata-result/1` consumers treating `results` as open JSON are unaffected.

**Existing risks this affects:**
- None materially; `[concepts] disable` narrows the builtin catalog only when configured.

## Documentation Updates

**Documentation created:**
- `docs/audits/2026-12-11-session-batch-audit.md`
- `docs/reports/agent-session-2026-12-11-tsconfig-pass-registry.md` (this file)

**Documentation updated:**
- `docs/audits/findings-index.md` — 3 new findings + history row
- `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md`, `docs/planning/near-term-phase-2.md` — landed-state annotations (in PRs #245/#246)

**Documentation that needs updating:**
- None known; `docs/architecture/` entries for build model/concepts remain accurate at current scope.

## Commits

**Commit messages (merged):**
```
f9e6ead - feat(agent): dev-support environment, verification-audit fixes, planning reconciliation (#244)
0a8aad9 - feat(build): tsconfig build model and concepts disable (2C/2F) (#245)
89b05af - refactor(cli): derive dataflow pass names from core registries (2D/D1) (#246)
```

**Branch:** `main` (all work merged via PR; session branches deleted)
