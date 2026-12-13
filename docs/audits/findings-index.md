# Findings Index

This document tracks audit findings and their resolution status. Finding status reflects the current implementation state.

## Overview

This index provides a centralized view of all audit findings, their status, and their resolution. Update this index whenever:
- A new audit is conducted
- A finding is added
- A finding's status changes
- A finding is resolved

## Findings

| ID | Finding | Affected Area | Type | Impact | Likelihood | Status | Follow-up |
|----|---------|---------------|------|--------|------------|--------|-----------|
| F1 | Variant model exists, but conditional compilation is still parsed unconditionally outside Rust CFG-derived data-flow facts; build-configuration variants remain underived | core, frontends | Risk | High | Certain (as analyses deepen) | In progress | Extend variant derivation to remaining producers and build configuration |
| F2 | Canonical semantic-model schema implemented; language-specific resolution remains in project layers by design | frontends, cli, core::concepts | Risk | High | Certain at language #4 | Resolved | Keep new consumers on `SemanticFile`; revisit if frontend-specific shapes leak back |
| F3 | Language/tool version detection exists; capability facts and version-gated semantic checks remain unimplemented | core, frontends | Gap | Medium | Certain | In progress | Record versions as facts (done); capability knowledge base landed (`core::capabilities` + `strata versions --capabilities`) and verdicts persist as `language_capability` facts; remaining: version-gated semantic checks |
| DOC-001 | Outdated "Last updated" dates across most documentation (35+ files show 2026-12-06 despite changes through 2026-12-08) | docs/ | Observed gap | Medium | Certain | Resolved | 2026-12-11: stale dates refreshed to last-content-modified dates; `AGENTS.md` already requires date updates on doc edits |
| DOC-002 | Inconsistent report formats between different agents/sessions (different templates used) | docs/reports/ | Improvement opportunity | Low | High | Resolved | 2026-12-11: `reports/README.md` + `handoff-template.md` codify the standard; reports are immutable historical records so pre-existing reports are left as-is |
| DOC-003 | Inconsistent section capitalization in handoff reports (title case vs sentence case) | docs/reports/handoff-*.md | Improvement opportunity | Low | High | Resolved | 2026-12-11: template specifies title case; applies to new handoffs, historical reports unchanged per README immutability rule |
| DOC-004 | Inconsistent person perspective in handoff reports (first-person vs second-person) | docs/reports/handoff-*.md | Improvement opportunity | Low | High | Resolved | 2026-12-11: template specifies second-person; same immutability caveat as DOC-003 |
| DOC-005 | Inconsistent dash usage in tier notation (en-dash vs hyphen) | docs/ | Improvement opportunity | Low | High | Resolved | 2026-12-11: live docs already use en-dash for tier ranges; the only remaining hyphen occurrence is inside the audit report quoting the finding itself |
| DOC-006 | Inconsistent terminology for Phase 2 status ("expansion underway" vs "started") | docs/ | Improvement opportunity | Low | Medium | Resolved | 2026-12-11: canonical docs use "Phase 2 started"; remaining "expansion underway" occurrences are dated historical snapshots (research/report artifacts) |
| DOC-007 | Documentation alignment with codebase is good (accurate implementation status) | docs/ | Positive observation | N/A | Certain | N/A | Maintain accuracy as development continues |
| DOC-008 | Decision records follow consistent format (professional structure) | docs/decisions/ | Positive observation | N/A | Certain | N/A | Continue using this format |
| AUDIT-SELF-001 | `strata calls` panicked on `use super::*`/`crate::*`/`self::*` glob imports — `resolve_single` indexed empty `segments` | frontends/src/project.rs, frontends/src/callgraph.rs | Observed defect | High | Very high | Resolved | Fixed in working tree; add `use super::*` fixture coverage for `call_graph` |
| AUDIT-SELF-002 | Closure captures invisible to data-flow analyses — captured vars flagged unused/dead-store across all six CFG lowerings | frontends/*/cfg.rs, core::dataflow | Observed gap | Medium | Certain | Resolved | All CFG lowerings (now eight incl. C++/Java lambdas) emit nested function-likes' free vars as capture uses (Python/JS/TS/C added; Rust/Go pre-existing) |
| AUDIT-SELF-003 | Import bindings reported unused — path-head, trait-method, and type-position uses not recorded | frontends/src/rust/cfg.rs | Observed gap | Medium | Certain | Resolved | Path heads, type ascriptions/signatures, and TRAIT_ITEMS heuristic for `recv.m()`/`Path::m()` (incl. macro token trees) now count as uses; self-analysis reports 0 unused vars on previously flagged files |
| AUDIT-SELF-004 | `_`-prefixed names, `self` receivers, and `None`/`Some` pattern bindings flagged as unused | core::dataflow, CFG lowerings | Observed gap | Medium | Certain | Resolved | Done: intentional `_`/`self` names exempted; Rust uppercase pattern identifiers treated as variant/constant patterns |
| AUDIT-SELF-005 | `unreachable-blocks` false positives on `loop { ... return }` constructs — phantom join blocks | CFG lowerings, core parsers | Observed gap | Low | Certain | Resolved | Done: `unreachable_blocks` reports only non-empty unreachable blocks |
| AUDIT-SELF-006 | Clean baseline: build/clippy/test green, zero parse diagnostics self-scan, call graphs build on all crate roots | workspace | Positive observation | N/A | Certain | N/A | Re-run after use-recording fixes |
| AUDIT-SELF-007 | Rust/Python `for` CFG lowerings lacked a latch→exit edge — defs inside `for` bodies could not reach post-loop uses (dead-store FPs across the workspace's own code; ~30 self-scan findings) | frontends/src/{rust,python}/cfg.rs | Observed defect | Medium | Certain | Resolved | 2026-12-12: exhaustion edge added (PR #285); uninitialized `let x;` phantom defs also suppressed; self-scan dead-store findings dropped to 3 documented-limitation cases |
| AUDIT-BUILD-001 | `strip_jsonc`/`strip_trailing_commas` corrupt non-ASCII UTF-8 (per-byte `b as char` pushes) in tsconfig files | core/src/build/tsconfig.rs | Observed defect | Medium | Low | Resolved | 2026-12-11: both passes now copy bytes verbatim into `Vec<u8>` and `String::from_utf8` the result; `preserves_non_ascii_utf8` regression test added |
| AUDIT-BUILD-002 | Extends-merged `include`/`exclude`/`files`/`references`/path-bearing `compilerOptions` keep base-relative strings without rebasing to the originating config's directory | core/src/build/tsconfig.rs | Observed gap | Low (latent) | Certain once consumed | Resolved | Per-field `field_sources` provenance added; consumers resolve inherited paths against the recorded origin (2026-12-11) |
| AUDIT-CONCEPT-001 | `apply_overrides` records override evidence in `supporting` even for downgrading/rejecting verdicts | cli/src/concepts.rs | Observed gap | Low | Certain | Resolved | 2026-12-11: downgrading/rejecting overrides now record the dispute note in `relation_notes`; promotions/confirmations keep `supporting` evidence |
| AUDIT-BUILD-003 | `lower_cmake` joins all target/custom-command paths against the root manifest dir, but sources/outputs are recorded relative to the declaring file — `add_subdirectory()` targets get wrong canonical paths | core/src/build/project.rs, core/src/build/cmake.rs | Observed defect | Medium | Certain for subdir-using projects | Resolved | 2026-12-11: `CMakeTarget::dir`/`CMakeGenerated::dir` record the declaring directory scope (manifest-relative; `include()` inherits the includer's scope); `lower_cmake` rebases via `root.join(dir)`; subdir/include fixture test added |
| AUDIT-BUILD-004 | `lower_compile_commands` artifact target ids derive from output basename/file stem — same-basename entries produce duplicate canonical target ids | core/src/build/project.rs | Observed gap | Low–Medium | Medium | Resolved | 2026-12-11: colliding names get a deterministic `-<entry index>` suffix; same-basename fixture test added |
| AUDIT-BUILD-005 | `BuildProject::merge` dedups edges on `(kind,from,to)` ignoring `conditions`, targets/commands later-wins by id, and never dedups variants/diagnostics | core/src/build/project.rs | Improvement opportunity | Low (latent) | Medium once merge is CLI-exposed | Resolved | 2026-12-11: edge dedup key now includes `conditions`; variants/diagnostics dedup on full equality; regression tests added |
| AUDIT-BUILD-006 | Same-kind manifest aliases (`Makefile`/`makefile`/`GNUmakefile`, `build.gradle(.kts)`, `CMakePresets`/`CMakeUserPresets`) lower to `BuildProject`s with identical `<kind>:<root>` ids — duplicate `build_project` facts and colliding canonical target/diff record ids | core/src/build/project.rs, cli/src/buildmodel.rs, cli/src/diff.rs | Observed gap | Medium | Medium-Low | Resolved | 2026-12-12: `store_projects`/`collect_canonical_build_entities` merge same-id projects via `BuildProject::merge` (merged-manifests assumption on the fact); regression test added |
| AUDIT-BUILD-007 | Synthesized `edge:` diff record id omits `conditions` — same-`(kind,from,to)` edges differing only in conditions collide once any lowering emits them | cli/src/diff.rs | Observed gap | Low (latent) | Medium once conditioned edges land | Resolved | 2026-12-12: `conditions` (rewritten JSON) now suffixes the synthesized `edge:` record id; regression test `canonical_edge_ids_include_conditions` |
| AUDIT-BUILD-008 | Canonical build facts embed absolute paths — only top-level `manifest`/`root`/diagnostic `file` are relativized; `BuildUnit.root`, compile-command `argv`/`workdir`, target `sources`/`outputs` persist verbatim | cli/src/buildmodel.rs, core/src/build/project.rs | Observed gap | Low–Medium | Certain for compile_commands repos | Resolved | 2026-12-12: `store_projects`/`store_diagnostics` rewrite scope-absolute paths inside every canonical payload (ids, roots, sources/outputs, argv, expressions) to `.`-relative form via `relativize_embedded`/`relativize_fact_value`; regression test `store_projects_relativizes_nested_paths` |
| AUDIT-BUILD-009 | `variant-source` diff record id uses the unrewritten `VariantSource.expression` — absolute paths in future expressions would leak into ids | cli/src/diff.rs | Observed gap | Low (latent) | Low-Medium | Resolved | 2026-12-12: expression is rewritten through `replacements` before formatting the record id; regression test `canonical_variant_source_id_rewrites_expression_paths` |
| AUDIT-BUILD-010 | `relativize_embedded` (added for AUDIT-BUILD-008) checked only the right boundary — a scope path embedded mid-path (`/mnt/<scope>/x`) or abutting a prior match would be corrupted; flag-glued paths (`-I<dir>`) must still relativize | cli/src/buildmodel.rs | Observed defect | Low | Low | Resolved | 2026-12-12: token-boundary rule added — left side requires start-of-string, a delimiter (`:`, `=`, whitespace, punctuation), or a `-`-prefixed flag token without path chars; regression assertions in `store_projects_relativizes_nested_paths` |
| AUDIT-BUILD-011 | `resolve_package_extends` `..` guard split only on `/` — Windows-style `..\x` specifiers could escape `node_modules` on Windows | core/src/build/tsconfig.rs | Observed gap | Low | Windows-only | Resolved | 2026-12-12: guard splits on both `/` and `\`; regression test `package_specifier_with_backslash_dotdot_is_rejected` |
| AUDIT-STORE-001 | `entities` pass registry metadata went stale when `reference` facts landed — `PASSES` outputs/limitations still claimed references unmodeled | core/src/passes.rs | Observed gap | Low | Certain | Resolved | 2026-12-12: outputs include `reference`; limitation reworded (occurrences recorded, resolution unmodeled); caught by night-session-3 batch audit |
| AUDIT-STORE-002 | `reachable_build` materialized the full `build_target`/`build_edge` set with no node/edge cap and ignored variant tags — latent memory cost on monorepo-scale stores | cli/src/buildmodel.rs | Observed gap | Low | Low | Resolved | 2026-12-12: traversal moved to `FactStore::reachable_build_page` — SQL recursive CTE over `json_extract` endpoints, `name`-column seed resolution, SQL-side pagination; kind-agnostic/variant-blind contract unchanged |
| AUDIT-DF-001 | `return_summary` seeds only proven-constant params; a same-named local shadowing a parameter could inherit the seed (name-keyed `ConstLat` envs) — theoretical `Const` over-claim | core/src/dataflow.rs | Theoretical gap | Low | Narrow trigger | Wontfix | 2026-12-12: accepted as-is — "variable identity by name" is the documented module-wide assumption (`core/src/dataflow.rs` header, `docs/decisions/analysis-orchestration.md`, `docs/decisions/uninitialized-use-analysis.md`); DefId-keyed lattices are a separate larger change; revisit only for soundness-sensitive consumers |
| AUDIT-DF-002 | `interprocedural-summaries` CLI arm clones every `FunctionGraph` (engine takes `&[FunctionGraph]`, pipeline holds `(graph, variant)` pairs) | cli/src/dataflow.rs | Observed inefficiency | Low | Certain | Resolved | 2026-12-12: `interprocedural_summaries` is generic over `Borrow<FunctionGraph>`; the CLI arm passes `&[&FunctionGraph]` — no clones |
| AUDIT-DF-003 | `pending_calls` emit gates missing `pending_calls` disjuncts in Python/Go/JS lowerings — call-only statements could leak records into a later emit or drop them at graph end | frontends/src/{python,go,js}/cfg.rs | Observed defect (latent) | Low–Medium | Low trigger frequency | Resolved | 2026-12-12: every use-collecting emit gate now checks `pending_calls`; found by D4 batch audit (`2026-12-12-d4-frontend-summaries-audit.md`) |
| AUDIT-DF-004 | `function_summary.entity` (and `--json` output) embedded unrelativized lowering paths — absolute paths under `strata analyze --with-dataflow` — so summary entities could not join with repo-relative `entities`/`call_edge` ids | cli/src/dataflow.rs, cli/src/analyze.rs | Observed defect | Medium | Certain on analyze path | Resolved | 2026-12-12: `DataflowOptions::entity_base` + post-lowering `relativize_entity_id` (analyze passes canonicalized root, direct runs use cwd); regression test `analyze_dataflow_function_ids_are_repo_relative`; found by orchestration-slices batch audit |
| AUDIT-DF-005 | `assign_function_id`'s `'<'`-prefix guard treats deferred contexts as entity-less by naming convention (`<kind@…>`), not a structural flag — a convention violation would silently mis-stamp identity | core/src/dataflow.rs, frontends/src/*/cfg.rs | Risk (latent) | Low | Low | Resolved | 2026-12-12: `FunctionGraph::deferred` flag set structurally at graph construction in all eight lowerings (closures/lambdas/async blocks/func literals/anonymous declarators); `assign_function_id` and `summary_scope` eligibility check the flag, not the name; regression coverage in `assign_function_id_stamps_entity_and_skips_deferred` |
| AUDIT-DF-006 | `constant_propagation_interprocedural` seeds any single-call/single-unsummarized-def statement without checking the call is the whole RHS — wrapped calls (`-f()`, `f() as T`, `f()?`, `f().await`, `&f()`) inherit the callee's raw `Const` return, producing wrong constants | core/src/dataflow.rs, all eight CFG lowerings | Observed defect | Medium | Medium (casts/`?`/unary around calls are common) | Resolved | 2026-12-12: `Definition::rhs_is_call` flag set structurally by each lowering only for bare-call RHS (parens/TS value wrappers unwrap); consumer gates seeding on it; regression `iprop_skips_unflagged_wrapped_call` + live repro re-run |
| GH-001 | release-plz has never succeeded — all 30 runs fail with `GITHUB_TOKEN is undefined`; workflow omits the required `env: GITHUB_TOKEN`; no releases or tags exist | .github/workflows/release-plz.yml | Observed defect | High | Certain | Resolved | 2026-12-12: fix merged in #270; release-plz run succeeded, `v0.1.0` tag + GitHub release cut |
| GH-002 | `cargo deny` and `unused dependencies` CI jobs are not required status checks on `main` — only `build, test, clippy, fmt` + `conventional PR title` are | GitHub branch protection, .github/workflows/ci.yml | Observed gap | Medium | Medium | Resolved | 2026-12-12: both jobs added to required status checks via branch-protection API |
| GH-003 | Dependabot alerts and security updates are disabled — only weekly `cargo audit` cron + non-required cargo-deny cover advisories | Repo security settings, .github/dependabot.yml | Observed gap | Medium | Medium | Resolved | 2026-12-12: vulnerability alerts + automated security fixes enabled via API |
| GH-004 | Merge-commit and rebase-merge enabled despite squash-only conventional-commit convention — non-conventional commits could reach `main` and degrade release-plz output | Repo merge settings, release-plz flow | Risk | Medium | Low–Medium | Resolved | 2026-12-12: merge-commit and rebase-merge disabled; squash-only |
| GH-005 | `delete_branch_on_merge` off — 14 stale remote branches from merged PRs | Repo settings | Improvement opportunity | Low | Certain | Resolved | 2026-12-12: auto-delete enabled; existing stale branches left for manual pruning |
| GH-006 | No `SECURITY.md` or code of conduct — community health 71%; private vulnerability reporting is enabled | Repo root, community profile | Improvement opportunity | Low | N/A | Resolved | 2026-12-12: `SECURITY.md` merged in #270, `CODE_OF_CONDUCT.md` (Contributor Covenant 2.1) merged in #272 |
| GH-007 | GitHub Actions pinned to major-version tags, not commit SHAs | .github/workflows/* | Improvement opportunity | Low | Low | Resolved | 2026-12-12: SHA pinning merged in #270 |
| GH-008 | `machete` job hardcodes `core cli frontends` — a new workspace member would silently skip unused-dep checks | .github/workflows/ci.yml | Improvement opportunity | Low | Low | Resolved | 2026-12-12: merged in #270; verified by `unused dependencies` check passing on #270/#271/#272 |
| GH-009 | Community profile "documentation" link points to `/tree/master/docs` — `master` doesn't exist (default is `main`) | GitHub community profile settings | Observed gap | Low | Certain | Wontfix | Field is auto-detected and not editable for personal repos (community page only offers CoC/security policy/issue templates); cosmetic only |
| AUDIT-DF-007 | `effect-analysis --json` mixes kind spellings — `effects`/`direct` emit `label()` ("io") while `sites[].kinds` serialize enum variants ("Io") | cli/src/dataflow.rs | Observed defect | Low | Certain on `--json` use | Resolved | 2026-12-12: `sites[].kinds` mapped through `label()` in #282 |
| AUDIT-DOC-002 | `analysis-engines.md` inventory stale — missing `effect-analysis` bullet and "fifteen analyses" count (file carries foreign uncommitted edits, deferred) | docs/architecture/analysis-engines.md | Observed defect | Low | Certain | Resolved | 2026-12-12: foreign docs workstream landed; `effect-analysis` bullet added, count bumped to sixteen, `near-term-phase-2.md`/`detection-capabilities.md` refreshed for the effect-analysis first slice |
| AUDIT-CLI-001 | `strata dossier` could not resolve `file:` entity anchors — `resolve` queried only `symbol` facts while `file:` ids live on `semantic_entity` facts | cli/src/dossier.rs | Observed gap | Low | Certain for file-anchor queries | Resolved | 2026-12-13: `resolve` falls back to `semantic_entity` facts for canonical `file:`/`module:` anchors; regression `dossier_resolves_file_anchor`; found by findings-lifecycle batch audit |
| AUDIT-CLI-002 | `strata dossier` discarded `callers_of`/`callees_of` store errors via `unwrap_or_default()` — masked failures render empty call sections while sibling queries propagate `cli_error` | cli/src/dossier.rs | Observed gap | Low | Low | Resolved | 2026-12-13: edge queries now return `cli_error` on failure; found by findings-lifecycle batch audit |
| AUDIT-CLI-003 | `core::workarounds` suppression needles match prose mentions (`checkstyle`, `nolint`, `noqa` as words) and miss no-space directive variants (`gofmt:off`, `pylint : disable`) | core/src/workarounds.rs | Observed gap | Low | Certain | Open | 2026-12-13: accepted lexical-first-slice trade-off; revisit with X36 planted-marker corpus for measured precision/recall or tighten to directive-shaped patterns |
| AUDIT-CLI-004 | `dead_store` `derived_from` links target `use_def_chain` at the def position, but chains only exist for defs reaching ≥1 use — dead-store links resolve to 0 stored facts by construction | cli/src/dataflow.rs, core/src/explain.rs | Observed gap | Low | Certain | Open | 2026-12-13: options — drop the link, use a block-scoped liveness premise, or emit empty chains; decide with remaining X27 producer wiring |

*Sources: [2026-12-06-scaling-architecture-review.md](2026-12-06-scaling-architecture-review.md), [2026-12-08-documentation-audit.md](2026-12-08-documentation-audit.md), [2026-12-09-self-analysis-audit.md](2026-12-09-self-analysis-audit.md), [2026-12-11-session-batch-audit.md](2026-12-11-session-batch-audit.md), [2026-12-11-build-model-batch-audit.md](2026-12-11-build-model-batch-audit.md), [2026-12-12-night-batch-audit.md](2026-12-12-night-batch-audit.md), [2026-12-12-night-session-2-batch-audit.md](2026-12-12-night-session-2-batch-audit.md), [2026-12-12-night-session-3-batch-audit.md](2026-12-12-night-session-3-batch-audit.md), [2026-12-12-night-session-4-batch-audit.md](2026-12-12-night-session-4-batch-audit.md), [2026-12-12-d4-frontend-summaries-audit.md](2026-12-12-d4-frontend-summaries-audit.md), [2026-12-12-orchestration-slices-batch-audit.md](2026-12-12-orchestration-slices-batch-audit.md), [2026-12-12-d4-consumer-v3-batch-audit.md](2026-12-12-d4-consumer-v3-batch-audit.md), [2026-12-12-github-repo-hardening-audit.md](2026-12-12-github-repo-hardening-audit.md), [2026-12-12-null-keyset-effect-batch-audit.md](2026-12-12-null-keyset-effect-batch-audit.md), [2026-12-13-findings-lifecycle-batch-audit.md](2026-12-13-findings-lifecycle-batch-audit.md)*

## Summary statistics

**Total findings:** 53 (the three illustrative rows in "Example entry" below are excluded)
**Open:** 3
**In progress:** 2
**Resolved:** 44
**Wontfix:** 1
**Deferred:** 0
**N/A (positive observations):** 3

**By type:**
- Observed defects: 11
- Risks: 4
- Gaps (incl. theoretical): 2
- Observed gaps: 22
- Improvement opportunities: 10
- Observed inefficiencies: 1
- Design questions: 0
- Missing evidence: 0
- Positive observations: 3

**By impact:**
- Critical: 0
- High: 4
- Medium: 14
- Low: 32 (includes latent and Low–Medium variants)
- N/A: 3

## Adding findings

When adding a finding:

1. Assign a unique ID
2. Add the finding to the table above
3. Create a detailed finding record (can be inline in the audit report or a separate file)
4. Update the summary statistics

## Updating findings

When a finding's status changes:

1. Update the status in the table
2. Update the summary statistics
3. If resolved, note the resolution date and how it was resolved

## Finding lifecycle

1. **Open:** Finding is created, not yet addressed
2. **In progress:** Work is being done to address the finding
3. **Resolved:** Finding is fixed or mitigated
4. **Wontfix:** Finding is accepted as-is (document rationale)
5. **Deferred:** Finding is deferred to future work (document when to revisit)

## Prioritization

Findings should be prioritized by:
1. **Impact:** Critical > High > Medium > Low
2. **Likelihood:** Very high > High > Medium > Low > Very low
3. **Type:** Observed defects > Risks > Design questions > Missing evidence > Improvement opportunities

## Audit history

| Audit | Type | Scale | Date | Findings | Auditor |
|-------|------|-------|------|----------|---------|
| 2026-12-06-scaling-architecture-review.md | Architecture review | Lightweight | 2026-12-06 | 3 | Devin |
| 2026-12-08-documentation-audit.md | Documentation consistency and alignment audit | Subsystem audit | 2026-12-08 | 8 | Devin |
| 2026-12-09-self-analysis-audit.md | Self-analysis (dogfooding) audit | Repository baseline audit | 2026-12-09 | 6 | Devin |
| 2026-12-11-session-batch-audit.md | Change-level audit of session batch (PRs #245, #246) | Change-level audit | 2026-12-11 | 3 | Devin |
| 2026-12-11-build-model-batch-audit.md | Change-level audit of session batch (PRs #248–#251) | Change-level audit | 2026-12-11 | 3 | Devin |
| 2026-12-12-night-batch-audit.md | Change-level audit of night session batch (merge dedup, fact-family persistence, diff build-model domain) | Change-level audit | 2026-12-12 | 4 | Devin |
| 2026-12-12-night-session-2-batch-audit.md | Change-level audit of night session batch 2 (relativization, tsconfig package extends, version gate, plugin context) | Change-level audit | 2026-12-12 | 2 | Devin |
| 2026-12-12-night-session-3-batch-audit.md | Change-level audit of night session batch 3 (reference facts, corpus metrics, reach --build) | Change-level audit | 2026-12-12 | 2 | Devin |
| 2026-12-12-night-session-4-batch-audit.md | Change-level audit of night session batch 4 (interprocedural summaries, baseline deltas, reachable_build bound) | Change-level audit | 2026-12-12 | 2 | Devin |
| 2026-12-12-d4-frontend-summaries-audit.md | Change-level audit of D4 frontend summary-evidence batch | Change-level audit | 2026-12-12 | 1 | Devin |
| 2026-12-12-orchestration-slices-batch-audit.md | Change-level audit of orchestration slices (D2 function_id, D5 profiles, D1 pass graph, H4 baseline schema) | Change-level audit | 2026-12-12 | 2 | Devin |
| 2026-12-12-github-repo-hardening-audit.md | GitHub repo hardening audit (CI workflows, release automation, repo security settings) | Subsystem audit | 2026-12-12 | 9 | Devin |
| 2026-12-12-d4-consumer-v3-batch-audit.md | Change-level audit of D4 consumer + predicate v2/v3 + deferred-identity fix (backfilled — was missing from this table) | Change-level audit | 2026-12-12 | 1 | Devin |
| 2026-12-12-null-keyset-effect-batch-audit.md | Change-level audit of null-analysis/keyset-cursors/effect-analysis batch (backfilled — was missing from this table) | Change-level audit | 2026-12-12 | 2 | Devin |
| 2026-12-13-findings-lifecycle-batch-audit.md | Change-level audit of findings-lifecycle batch (comment facts/workarounds X18, findings --base forwarding X34, premise links X27, dossier X43) | Change-level audit | 2026-12-13 | 4 | Devin |

## Example entry

Once audits are conducted, entries will look like:

| ID | Finding | Affected Area | Type | Impact | Likelihood | Status | Follow-up |
|----|---------|---------------|------|--------|------------|--------|-----------|
| AUDIT-SEC-001 | Parser doesn't handle deeply nested structures safely | `frontends/python/src/parser.rs` | Observed defect | High | Medium | In progress | Issue #42 |
| AUDIT-PERF-001 | Cache invalidation may be too coarse-grained | Storage subsystem | Risk | Medium | High | Open | Issue #57 |
| AUDIT-ARCH-001 | Unclear whether fact schema should be versioned | Fact schema design | Design question | High | Certain | Open | TBD |

## Related documentation

- [`README.md`](README.md) — Audit program overview
- [`finding-format.md`](finding-format.md) — Finding format

## Evidence basis

Three findings were recorded by the 2026-12-06 scaling/architecture review. F2 is resolved by the canonical semantic-model implementation; F1 and F3 remain in progress because variant derivation and version-gated semantic checks are only partially implemented (the `core::capabilities` knowledge base landed 2026-12-11). Eight findings were recorded by the 2026-12-08 documentation audit covering stylistic inconsistencies and alignment verification; all six actionable items (DOC-001–DOC-006) were resolved on 2026-12-11 — stale "Last updated" dates refreshed, and the handoff-template/report-README conventions confirmed as the standard for new reports (historical reports remain immutable per `reports/README.md`). Six findings were recorded by the 2026-12-09 self-analysis audit: one observed defect (`strata calls` panic on `use super::*` glob imports, fixed with regression test) and four analyzer-limitation gaps; all are resolved — Rust closure/async captures and import-use recording (path heads, type positions, trait-method heuristic) landed earlier, the remaining non-Rust closure lowerings (Python/JS/TS/C nested function-likes, C++ lambdas) emit capture uses as of 2026-12-11. Three findings were recorded by the 2026-12-11 session-batch change-level audit of PRs #245/#246 (tsconfig build model, `[concepts] disable`, override dispute surfacing, pass-registry consumers): one observed defect (non-ASCII UTF-8 corruption in the tsconfig JSONC stripper, AUDIT-BUILD-001) and two latent gaps (extends path rebasing, AUDIT-BUILD-002; override evidence category, AUDIT-CONCEPT-001). AUDIT-BUILD-001 and AUDIT-CONCEPT-001 were resolved on 2026-12-11 (byte-verbatim JSONC stripping + non-ASCII regression test; downgrade overrides routed to `relation_notes`); AUDIT-BUILD-002 was resolved on 2026-12-11 via per-field `field_sources` provenance on `TsConfig`. Three findings were recorded by the 2026-12-11 build-model-batch change-level audit of PRs #248–#251 (canonical `BuildProject` lowerings, concept stage evidence, `strata-build-model/1` payload, build diagnostics facts): one observed defect (CMake subdirectory path rebasing, AUDIT-BUILD-003), one latent identity gap (compile_commands artifact target-id collisions, AUDIT-BUILD-004), and one latent merge-semantics concern (AUDIT-BUILD-005) — AUDIT-BUILD-003 was resolved on 2026-12-11 (`CMakeTarget::dir`/`CMakeGenerated::dir` scope tracking + `lower_cmake` rebasing) and AUDIT-BUILD-004 on 2026-12-11 (deterministic `-<index>` suffix on colliding compile-command target names); AUDIT-BUILD-005 was resolved on 2026-12-12 (edge dedup key includes `conditions`; variants/diagnostics dedup on full equality). Four findings were recorded by the 2026-12-12 night-batch change-level audit of the merge fix, `BuildProject` fact-family persistence, and the `strata diff` build-model domain: manifest-alias project-id collisions (AUDIT-BUILD-006 — resolved same-day via same-id `BuildProject::merge` in `store_projects`/diff collection), latent edge/variant-source diff-id canonicalization gaps (AUDIT-BUILD-007, AUDIT-BUILD-009 — resolved same-day), and unrelativized absolute paths in nested canonical fact payloads (AUDIT-BUILD-008 — resolved same-day). Two findings were recorded by the 2026-12-12 second-night-batch change-level audit of the AUDIT-BUILD-007/008/009 fixes plus the tsconfig package-extends, concept-version, and plugin-context increments: a left-boundary gap in the new `relativize_embedded` (AUDIT-BUILD-010) and a Windows separator gap in the new `..` guard (AUDIT-BUILD-011) — both resolved same-day. Two findings were recorded by the 2026-12-12 third-night-batch change-level audit of the `reference` fact family, corpus cache/concept metrics, and `strata reach --build`: stale `entities` pass-registry metadata (AUDIT-STORE-001 — resolved same-day) and an unbounded full-edge materialization in `reachable_build` (AUDIT-STORE-002 — resolved same-day via SQL recursive-CTE traversal in `FactStore::reachable_build_page`). Two findings were recorded by the 2026-12-12 fourth-night-batch change-level audit of interprocedural constant summaries, corpus baseline deltas, and the AUDIT-STORE-002 fix: a theoretical name-shadowing over-claim in summary return cells (AUDIT-DF-001 — wontfix/accepted 2026-12-12 under the documented name-keyed variable-identity assumption) and per-invocation `FunctionGraph` cloning in the summaries CLI arm (AUDIT-DF-002 — open). This index's audit-history table and sources list were also brought up to date for the second-night-batch audit, which had recorded findings but not yet indexed them. One finding was recorded by the 2026-12-12 D4-frontend-summaries change-level audit: missed `pending_calls` emit gates in the Python/Go/JS CFG lowerings that could drop or misattach `CallRecord`s (AUDIT-DF-003 — resolved same-day by adding the disjunct to every use-collecting emit gate); the same audit verified the D4 coverage increment and closed AUDIT-DF-002. Two findings were recorded by the 2026-12-12 orchestration-slices change-level audit of the D2 `function_id`, D5 analysis profiles, D1 pass graph, and H4 corpus-baseline-slice increments: unrelativized `function_summary` entity ids on the `strata analyze` dataflow path (AUDIT-DF-004 — resolved same-day via `DataflowOptions::entity_base` relativization against the canonicalized root) and a naming-convention coupling in `assign_function_id`'s deferred-context guard (AUDIT-DF-005 — resolved same-day via the structural `FunctionGraph::deferred` marker set at graph construction in all eight lowerings). One finding was recorded by the 2026-12-12 d4-consumer-v3 change-level audit of PR #265 (interprocedural const-prop consumer, `variant_contains` v2) and the deferred-marker/vocabulary-v3/identity-docs increments: wrapped call right-hand sides (`-f()`, `f() as T`, `f()?`) inherit the callee's raw `Const` return under the interprocedural consumer because seeding never checks the call is the whole RHS (AUDIT-DF-006 — resolved same-day via the structural `Definition::rhs_is_call` flag set by each lowering and gated in the consumer). AUDIT-DOC-002 (stale `analysis-engines.md` inventory) was resolved on 2026-12-12 after the concurrent docs workstream landed; the summary statistics above were also corrected to exclude the three illustrative "Example entry" rows, which had been counted as real findings. One finding was recorded by a 2026-12-12 kickoff-session self-analysis pass (`strata dataflow` dead-store/unused-variables/unreachable-blocks sweeps plus `strata calls` over the workspace crate roots): the Rust/Python `for`-loop CFG lowerings lacked a latch→exit edge, hiding in-loop defs from post-loop uses (AUDIT-SELF-007 — resolved same-day in PR #285, which also suppressed uninitialized-`let` phantom defs). Four findings were recorded by the 2026-12-13 findings-lifecycle change-level audit of PRs #303/#304 (comment facts + `strata workarounds`, `findings --base` option forwarding, `dead_store`/`tainted_use`/`null_use` premise links, `strata dossier`): `file:`-anchor resolution gap and swallowed edge-query errors in `dossier` (AUDIT-CLI-001/002 — both resolved same-day), workaround-marker lexical over/under-matching (AUDIT-CLI-003 — open pending X36 measurement), and `dead_store` premise links that resolve to zero by construction (AUDIT-CLI-004 — open). The audit-history table was also backfilled with the `d4-consumer-v3` and `null-keyset-effect` rows that prior audits had omitted.

## Last updated

2026-12-13
