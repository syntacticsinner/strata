# Handoff — Night session: build-model fact relativization, tsconfig package extends, concept version gate, plugin context

## Task Summary

**What was the task?**
Autonomous `work` session at `night` effort: continue Phase 2 roadmap items per `docs/development/agent-kickoff-prompt.md`, apply the cadence rules in `agent-cadence.md`, and produce a handoff on stop.

**What did you accomplish?**
- Resolved the three open findings from the prior night-batch audit: AUDIT-BUILD-007 (edge diff record ids now include rewritten `conditions`), AUDIT-BUILD-008 (all canonical build fact payloads relativize scope-absolute paths at store time), AUDIT-BUILD-009 (variant-source record id uses the rewritten expression).
- Landed three small Phase 2 increments: tsconfig package-specifier `extends` resolution via bounded `node_modules` lookup (2C, with Proposed decision record), concept-definition supported-version gate (2F), and `strata plugin run --entity/--profile` completing `PluginContext` population (2G).
- Ran the cadence change-level audit (`docs/audits/2026-12-12-night-session-2-batch-audit.md`): found and fixed two edge-case defects in the new code — AUDIT-BUILD-010 (`relativize_embedded` left-boundary/token rule) and AUDIT-BUILD-011 (tsconfig `..` guard now splits on `\` too).
- Updated `findings-index.md`, `near-term-phase-2.md`, `project-status.md`, `implementation-roadmap.md`, and the decisions index.

**Status:**
- [x] Complete (scoped batch; further Phase 2 items deferred — see What Remains)

## What You Inspected

**Files examined:**
- `cli/src/buildmodel.rs` — fact-store relativization helpers and `store_projects`/`store_diagnostics`
- `cli/src/diff.rs` — `collect_canonical_build_entities`, `rewrite_entity_strings`, record-id synthesis
- `core/src/build/tsconfig.rs` — `resolve_extends`, ancestor-walk precedent in compile_commands discovery
- `core/src/concept_file.rs` — `CONCEPT_DEFINITION_VERSION`, file vs. suite parsers
- `core/src/plugin.rs` — `PluginContext`, `PROTOCOL_VERSION`, trust policy
- `core/src/build/project.rs` — canonical types (`CanonicalTarget`, `BuildEdge`, `BuildCommand`, `VariantSource`)

**Documentation read:**
- `docs/development/agent-session-types.md`, `agent-kickoff-prompt.md`, `agent-cadence.md` — session procedure
- `docs/planning/near-term-phase-2.md`, `docs/development/implementation-roadmap.md` — item selection
- `docs/decisions/canonical-build-model.md` — id-scheme context for relativization
- `docs/audits/2026-12-12-night-batch-audit.md` + `findings-index.md` — prior findings and format
- `docs/development/handoff-template.md` — this handoff

**Areas investigated:**
- Fact persistence path — canonical payloads serialize typed structs; relativization must happen on typed values before `Fact` wrapping
- tsconfig `extends` semantics — tsc resolves package specifiers through `node_modules`; bounded ancestor walk mirrors the compile_commands precedent
- Corpus pilot (2H) — all nine baselines already fresh; re-run judged marginal value

## What You Changed

**Files created:**
- `docs/decisions/tsconfig-package-extends.md` — Proposed decision record for `node_modules` extends resolution
- `docs/audits/2026-12-12-night-session-2-batch-audit.md` — change-level audit of this batch
- `docs/reports/handoff-2026-12-12-night-buildmodel-relativize-tsconfig.md` — this handoff

**Files modified:**
- `cli/src/buildmodel.rs` — `relativize_embedded`/`is_token_boundary`/`relativize_json_strings`/`relativize_fact_value`; project-id relativization in assumptions; `relativize` returns `.` for scope itself; regression tests
- `cli/src/diff.rs` — edge record id suffixes rewritten `conditions`; variant-source id uses rewritten expression; two regression tests
- `cli/src/main.rs` — `plugin run` gains `--entity`/`--profile` flags feeding `PluginContext`
- `core/src/build/tsconfig.rs` — `resolve_package_extends` (bounded ancestor `node_modules` probe, `.git` stop, `..` guard on both separators); module/`ExtendRef` docs; two tests
- `core/src/concept_file.rs` — reject `version > CONCEPT_DEFINITION_VERSION` at parse; doc comment; test
- `docs/audits/findings-index.md` — AUDIT-BUILD-007/008/009 resolved; AUDIT-BUILD-010/011 added resolved; narrative updated
- `docs/decisions/README.md` — index entry for the new decision
- `docs/planning/near-term-phase-2.md`, `docs/project-status.md`, `docs/development/implementation-roadmap.md` — status annotations

**Files deleted:**
- None

**Dependencies added:**
- None

**Configuration changes:**
- None

## What Remains

**Unfinished work:**
- [ ] Phase 2 items not reached this session — plugin sandboxing/v2 (2.5), remaining 2.4 build semantics, 2.6 CLI/tooling, corpus/H-metrics follow-ups. Night scope was a week of work; this session delivered one coherent batch plus audit.
- [ ] `strata-build-model/1` plugin payload (G2) — verified already implemented before selection; no action needed.

**Known issues:**
- Pre-existing `.strata` fact stores written before this batch retain absolute paths in canonical payloads until the next `strata analyze` rerun replaces them — acceptable; note for export/portability claims.
- `relativize_embedded` residual: a `-`-prefixed relative path containing the scope as a mid-path substring (e.g. `-foo/<scope>/x`) would still relativize — judged acceptable; documented in the audit report.
- `rewrite_entity_strings` in `cli/src/diff.rs` remains naive `str::replace` (no boundary checks) — pre-existing precedent, flagged as long-term consolidation candidate.

**Technical debt:**
- Open audit findings: AUDIT-PERF-001 (#57), AUDIT-SEC-001 (#42), plus F1/F3 partials tracked in findings-index.

**Follow-up tasks:**
- [ ] Review/accept the Proposed decision `docs/decisions/tsconfig-package-extends.md` — it gates further tsconfig extends work.
- [ ] Next cadence trigger (3–5 items) requires another scoped audit.

## Where to Look

**For the next person working on this:**
- Start here: `docs/audits/2026-12-12-night-session-2-batch-audit.md` — findings, residual risks, recommendations
- Key files: `cli/src/buildmodel.rs` (`relativize_embedded`, `relativize_fact_value`, `store_projects`), `cli/src/diff.rs` (`collect_canonical_build_entities`), `core/src/build/tsconfig.rs` (`resolve_package_extends`)
- Key functions: `relativize_embedded`, `is_token_boundary`, `relativize_fact_value`, `resolve_package_extends`
- Related decisions: `docs/decisions/tsconfig-package-extends.md` (Proposed), `docs/decisions/canonical-build-model.md`

**For understanding the context:**
- Background: `docs/planning/near-term-phase-2.md`, `docs/development/implementation-roadmap.md`
- Prior work: `docs/audits/2026-12-12-night-batch-audit.md`, prior handoff `docs/reports/handoff-2026-12-12-night-buildmodel-facts-diff.md`
- PR: https://github.com/syntacticsinner/strata/pull/256

## Verification Performed

**Tests run:**
```bash
cargo build
cargo test --workspace        # 427 core + 352 cli + frontend suites, all green
cargo clippy --workspace --all-targets -- -D warnings   # clean
cargo fmt --all -- --check    # clean
```

**Results:**
- All tests passed
- Build succeeded
- Linting passed

**Manual checks:**
- [x] Change-level audit of full branch diff — two defects found and fixed (`8e2fc24`)
- [x] CI checks on PR #256 — see PR for final status

## What You Learned

**Surprises or discoveries:**
- `strata-build-model/1` payload and `PluginContext` population were already implemented — G2/G3 were smaller than the roadmap implied; selection should verify implementation state before scoping.
- Corpus baselines for all nine pilot projects were already fresh — re-running the corpus pilot is marginal until frontends/build semantics change.
- Boundary semantics for string rewriting are subtle: right-boundary-only checking corrupts mid-path containment; start/colon-only checking breaks flag-glued compiler args (`-I<dir>`). The token-boundary rule (delimiter or `-`-prefixed flag prefix on the left; `/`, `\`, delimiter, or end on the right) covers both.

**Things that didn't work:**
- Strict left boundary (start-of-string or `:` only) — broke `-I<abs-path>` argv relativization; replaced with the token/flag-prefix rule.

**Process improvements:**
- The cadence audit earned its keep: both defects were in code written hours earlier in the same session. String-rewrite helpers should ship with lookalike-string tests (mid-path containment, sibling prefixes, flag-glued forms, adjacent matches) — now recorded as a process recommendation in the audit report.

## Uncertainty

**What you couldn't verify:**
- tsconfig package-specifier resolution against real `tsc` behavior for exotic spec forms (package `exports` field, self-references) — fixture-tested only.
- `relativize_embedded` on Windows path spellings — logic is separator-aware but untested on Windows.
- Whether any consumer depends on empty-string `root` (now `.` when project root == analysis scope) — only display/query surfaces inspected.

**Assumptions made:**
- Facts written before this batch are healed by rerun (`replace`-on-rerun semantics already established) rather than needing migration.
- `--entity`/`--profile` are advisory context strings; no validation needed at the CLI boundary.

**Open questions:**
- Should the Proposed tsconfig decision be Accepted before more extends work lands, or does the implementation stand on its own?

## Risks

**Risks introduced:**
- `relativize_fact_value` rewrites every string in a payload — a non-path string coincidentally containing `<scope>` at a token boundary would be rewritten; likelihood very low, impact cosmetic.
- tsconfig `node_modules` reads introduce a new file-read surface outside the project tree — bounded by the ancestor walk and `..` guard; documented in the decision record.

**Existing risks this affects:**
- AUDIT-BUILD-006 (manifest-alias id collisions) remains Resolved; this batch's relativization composes with it (project ids relativize after merge).

## Documentation Updates

**Documentation created:**
- `docs/decisions/tsconfig-package-extends.md`
- `docs/audits/2026-12-12-night-session-2-batch-audit.md`
- `docs/reports/handoff-2026-12-12-night-buildmodel-relativize-tsconfig.md`

**Documentation updated:**
- `docs/audits/findings-index.md` — resolutions + new findings + narrative
- `docs/decisions/README.md` — decision index
- `docs/planning/near-term-phase-2.md`, `docs/project-status.md`, `docs/development/implementation-roadmap.md` — status annotations

**Documentation that needs updating:**
- `docs/decisions/tsconfig-package-extends.md` — flip Proposed → Accepted/Rejected after review

## Commits

**Commit messages:**
```
5aecc38 - fix(cli): relativize build-model fact paths; complete diff record ids
5242394 - feat(core): resolve tsconfig extends package specifiers via node_modules
a56bc92 - feat(core): reject concept definition files newer than supported version
58ffdf2 - feat(cli): populate plugin request context entity and analysis profile
d13d468 - docs: record tsconfig extends resolution, concept version gate, plugin context flags
8e2fc24 - fix: tighten path relativization and tsconfig specifier guards
ec6d7aa - docs(audit): change-level audit of night batch 2 — AUDIT-BUILD-010/011
```

**Branch:**
`feature/night-session-2026-12-12` (PR #256)
