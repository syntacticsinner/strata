# Night session batch audit — batch 2 (2026-12-12)

## Audit metadata

**Audit title:** Night session batch 2 — AUDIT-BUILD-007/008/009 resolutions, tsconfig package `extends`, concept-definition version gate, plugin request context

**Audit type:** Change-level audit

**Audit scale:** Change-level audit

**Auditor:** Devin

**Date:** 2026-12-12

**Scope:** Commits `5aecc38` (build-model fact path relativization + diff record-id completion), `5242394` (tsconfig package-specifier `extends` via `node_modules` + decision record), `a56bc92` (concept-definition supported-version gate), `58ffdf2` (`strata plugin run --entity/--profile`), `d13d468` (doc updates), `8e2fc24` (audit-caught boundary/guard fixes). Includes `cli::buildmodel::relativize_embedded`/`relativize_fact_value`, `cli::diff` edge/variant-source record-id synthesis, `core::build::tsconfig::resolve_package_extends`, `core::concept_file` version gate, and `cli::main` plugin flag wiring.

**Timebox:** Single session

## Context and objectives

**Why this audit?**
Agent-cadence trigger: every 3–5 completed roadmap items within a phase requires a scoped audit. This session completed four bounded increments (three audit-finding resolutions plus three small feature slices).

**What are we trying to learn?**
- Do the new relativization and record-id rules preserve the cross-checkout stability invariant without corrupting lookalike strings?
- Does bounded `node_modules` resolution for tsconfig `extends` stay inside its documented boundary?
- Do the version gate and plugin-context additions fail loudly where required?

**What triggered this audit?**
Cadence rule in `docs/development/agent-cadence.md` (3–5 roadmap items per scoped audit).

## Evidence inspected

**Files and directories:**
- [x] `cli/src/buildmodel.rs` — `relativize`, `relativize_embedded`, `is_token_boundary`, `relativize_json_strings`, `relativize_fact_value`, `store_projects`/`store_diagnostics` call sites
- [x] `cli/src/diff.rs` — edge record-id `conditions` suffix, variant-source expression rewrite ordering
- [x] `core/src/build/tsconfig.rs` — `resolve_extends`/`resolve_package_extends`, ancestor walk bound, `.git` stop, `..` guard
- [x] `core/src/concept_file.rs` — `CONCEPT_DEFINITION_VERSION` gate placement vs. suite-file parser
- [x] `cli/src/main.rs` — `--entity`/`--profile` flag plumbing into `PluginContext`
- [x] `docs/decisions/tsconfig-package-extends.md` — proposed decision record vs. implementation

**Documentation:**
- [x] `docs/audits/findings-index.md` — prior findings checked for duplicates
- [x] `docs/decisions/canonical-build-model.md` — id scheme context
- [x] `docs/development/implementation-roadmap.md` §2C/§2F/§2G — status claims verified

**Tests:**
- [x] `cargo test --workspace` — all green (427 core + 352 cli + frontend suites)
- [x] `cargo clippy --workspace --all-targets -- -D warnings` — clean
- [x] `cargo fmt --all -- --check` — clean
- [x] New/updated tests reviewed: `store_projects_relativizes_nested_paths`, `canonical_edge_ids_include_conditions`, `canonical_variant_source_id_rewrites_expression_paths`, `package_specifier_extends_resolves_via_node_modules`, `package_specifier_with_backslash_dotdot_is_rejected`, `unsupported_definition_version_errors`

**Coverage limits:**
- `relativize_embedded` boundary rules verified by unit assertions, not by replaying real `compile_commands.json` corpora; exotic flag spellings beyond the `-`-prefix rule (e.g. `-I` glued with `=`) rely on the `=` delimiter.
- tsconfig package resolution tested only against fixture `node_modules`; scoped-package (`@scope/pkg`) subpath forms beyond the probed candidates are unverified against real tsc behavior.
- Plugin `--entity`/`--profile` are free-form strings; no validation against known entity names (context is advisory).

## Findings

### AUDIT-BUILD-010 — `relativize_embedded` lacked a left-boundary check

- **Finding:** The first cut of `relativize_embedded` (AUDIT-BUILD-008 fix) verified only the character *after* a scope occurrence. An absolute path that contains the scope as a mid-path substring (`/mnt/<scope>/x`, where `<scope>` is itself absolute) would be rewritten to `/mnt./x`, corrupting an unrelated path; an occurrence directly abutting a previous match had the same problem. Conversely, tightening to "start-of-string or after `:`" broke the intended `-I<dir>`/`--sysroot=<dir>` flag-glued cases that `compile_commands` payloads actually contain.
- **Affected area:** `cli/src/buildmodel.rs::relativize_embedded`
- **Evidence and locations inspected:** boundary logic vs. `store_projects_relativizes_nested_paths` assertions (`-I./include` expected); caught by the regression test failing with `-I/tmp/.../include` unrelativized after the strict fix.
- **Impact and likelihood:** Impact Low — corruption requires the scope path to appear as a sub-path of a longer absolute path (bind mounts, duplicated roots); flag-glued paths are common. Likelihood Low-Medium.
- **Confidence:** High — reproduced via unit test during the audit.
- **Type:** Observed defect (in uncommitted-then-committed batch code; fixed before merge)
- **Recommended action:** Resolved in `8e2fc24` — token-boundary rule: left side requires start-of-string, a delimiter (`:`, `=`, whitespace, punctuation), or a `-`-prefixed flag token containing no path characters; right side requires `/`, `\`, a delimiter, or end-of-string.

### AUDIT-BUILD-011 — tsconfig `..` guard missed backslash separators

- **Finding:** `resolve_package_extends` rejected `..` segments via `spec.split('/')` only. On Windows, `\` is a path separator, so a spec like `..\..\evil` would pass the guard and `node_modules` join could escape the package root.
- **Affected area:** `core/src/build/tsconfig.rs::resolve_package_extends`
- **Evidence and locations inspected:** guard expression; `Path::join` semantics on Windows.
- **Impact and likelihood:** Impact Low — requires a hostile or malformed tsconfig on Windows. Likelihood Low.
- **Confidence:** High — separator handling is platform-defined.
- **Type:** Observed gap
- **Recommended action:** Resolved in `8e2fc24` — split on both `/` and `\\`; regression test `package_specifier_with_backslash_dotdot_is_rejected`.

## Summary

**Overall assessment:**
The batch resolves all three open AUDIT-BUILD findings from the prior audit and lands three small Phase 2 increments. The change-level audit caught two edge-case defects in the new code itself — both fixed and regression-tested before merge. No open findings remain from this batch.

**Key themes:**
- Boundary/canonicalization rules are the fragile seam again: every string-rewrite helper needs explicit left *and* right boundary semantics, plus tests for lookalike strings.
- The `node_modules` extends resolution stays within its documented boundary (bounded ancestor walk, `.git` stop, `..` rejection, referenced-file-only reads).

**Positive observations:**
- `relativize_fact_value` round-trips typed payloads through JSON and rewrites every string recursively — ids, roots, sources/outputs, argv, and expressions are covered uniformly.
- Unconditional edge record ids are unchanged (absent `conditions` → empty suffix), preserving cross-version diff stability.
- The tsconfig decision record is drafted `Proposed` with alternatives, matching repo convention for boundary-policy changes.

**Areas of concern:**
- Pre-existing fact stores written before `5aecc38` retain absolute paths until the next `strata analyze` rerun replaces them — acceptable, but worth noting for export/portability claims.
- Residual `relativize_embedded` risk: a `-`-prefixed relative path that contains the scope as a mid-path substring (e.g. `-foo/<scope>/x`) would still relativize; judged acceptable given the required directory structure.

## Recommendations

**Immediate actions (high priority):**
- [ ] None — all findings resolved in-batch.

**Short-term actions (medium priority):**
- [ ] AUDIT-BUILD-006 follow-up is already resolved; remaining open audit items are AUDIT-PERF-001 (#57) and AUDIT-SEC-001 (#42).

**Long-term actions (low priority):**
- [ ] Consider consolidating `relativize_embedded` (cli) and `rewrite_entity_strings` (cli/diff) boundary semantics — diff rewriting remains naive `str::replace` per the entity-id precedent.

**Process improvements:**
- [ ] When adding string-rewrite/canonicalization helpers, require boundary tests for: lookalike prefixes, mid-path containment, flag-glued forms, and adjacent matches.

## Follow-up

**Who is responsible for follow-up?**
Next `work` session; findings tracked in `findings-index.md`.

**When should this audit be repeated?**
At the next 3–5-item cadence trigger.

**How will findings be tracked?**
`docs/audits/findings-index.md` (AUDIT-BUILD-010, AUDIT-BUILD-011 — both Resolved).

## Related documentation

- [`finding-format.md`](finding-format.md) — finding format
- [`audit-scales.md`](audit-scales.md) — scale definitions
- [`findings-index.md`](findings-index.md) — finding status
- [`../decisions/tsconfig-package-extends.md`](../decisions/tsconfig-package-extends.md) — extends resolution policy
- [`2026-12-12-night-batch-audit.md`](2026-12-12-night-batch-audit.md) — prior batch audit (AUDIT-BUILD-006–009)

## Evidence basis

Change-level audit of the 2026-12-12 night session batch 2. Evidence is direct code inspection of the diff, the new unit tests, and a failing-then-passing regression cycle on `store_projects_relativizes_nested_paths`; no runtime reproduction against real repositories.

## Last updated

2026-12-12
