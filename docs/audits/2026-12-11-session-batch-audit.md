# Session Batch Audit — 2026-12-11

## Audit metadata

**Audit title:** Change-level audit of the 2026-12-11 work-session batch (PRs #245, #246)

**Audit type:** Change-level audit (correctness/conventions review of merged increments)

**Audit scale:** Change-level audit

**Auditor:** Devin (agent)

**Date:** 2026-12-11

**Scope:** The two PRs merged during the autonomous `work`/`large` session — `0a8aad9` (tsconfig/jsconfig build model + `[concepts] disable` + override dispute surfacing) and `89b05af` (data-flow pass-name consumer consolidation). Includes the new/changed code in `core::build::tsconfig`, `core::config`, `core::versions`, `cli::concepts`, `cli::main`, `cli::analyze`, `cli::dataflow`, tests, fixtures, and the accompanying doc updates.

**Timebox:** Single session pass; not a subsystem audit.

### Context and objectives

**Why this audit?**
Cadence trigger: 3–5 completed roadmap increments within a phase require a scoped audit (`docs/development/agent-cadence.md`).

**What are we trying to learn?**
Whether the landed increments have correctness defects, convention violations, or doc/code drift.

**What triggered this audit?**
Session cadence — four bounded increments landed (tsconfig build model; `[concepts] disable`; override dispute surfacing; pass-registry consumer consolidation).

### Evidence inspected

**Files and directories:**
- [x] `core/src/build/tsconfig.rs` (full file: `parse_tsconfig`, `load_merged`, `resolve_extends`, `strip_jsonc`, `strip_trailing_commas`, `Merged::absorb`, tests)
- [x] `core/src/versions.rs` (`detect_tsconfig`, `normalize_ecma_target`, `ecma_lib_year`, `SKIP_DIRS`, `walk`)
- [x] `core/src/config.rs` (`[concepts]` parsing, `concept_disable`, `global_scope_warnings`, tests)
- [x] `cli/src/concepts.rs` (`load_definitions_filtered`, `apply_overrides`, new tests)
- [x] `cli/src/main.rs` (`tsconfig` arm, `--analysis` validation, usage generation, `strata passes` arm)
- [x] `cli/src/dataflow.rs` (`run` validation + `pass` metadata in `--json`)
- [x] `cli/src/analyze.rs` (`dataflow_analyses`)
- [x] `core/src/passes.rs` (existing D1 registry the consumers now read)
- [x] `tests/fixtures/tsconfig-sample/` fixture tree
- [x] Doc updates in the same PRs (roadmap, project-status, repository-map, near-term-phase-2)

**Code:**
- [x] JSONC stripping passes (string/escape awareness)
- [x] extends resolution/merge/cycle guard
- [x] version-detection normalization helpers
- [x] config parse/merge/warning paths for `[concepts] disable`
- [x] override application and evidence-note recording
- [x] CLI dispatch and `--json` envelope wiring

**Tests:**
- [x] `cargo test --workspace` green at merge time for both PRs; new unit/integration tests reviewed for coverage of the changed behavior

**Coverage limits:**
- Did not benchmark `versions` walk cost on large trees with many tsconfigs (extends chains re-parse per file).
- Did not exercise `strata tsconfig`/`versions` against real-world monorepo tsconfigs beyond the fixture.
- Did not re-review prior-session commits landed in PR #244 (separate handoff/audit history).

### Findings

**Finding 1:**

- **ID:** AUDIT-BUILD-001
- **Finding:** `strip_jsonc`/`strip_trailing_commas` corrupt non-ASCII UTF-8 — they iterate bytes and `push(b as char)`, so each byte ≥ 0x80 becomes a separate Latin-1 char instead of preserving the multi-byte sequence.
- **Affected area:** `core/src/build/tsconfig.rs` (`strip_jsonc` ~line 419/451, `strip_trailing_commas` ~line 470/498)
- **Evidence and locations inspected:** Both passes push `b as char` per byte inside and outside string literals; a `"…é…"` string (UTF-8 `C3 A9`) round-trips as `Ã©`. `extends` specifiers, `include`/`files` paths, and any non-ASCII string content in a tsconfig are silently mojibake'd before `serde_json` sees them — extends resolution then looks for a corrupted filename.
- **Impact and likelihood:** Impact Medium — silent wrong paths/resolution failures on non-ASCII configs. Likelihood Low — tsconfig files are overwhelmingly ASCII, but non-ASCII paths/comments are legal.
- **Confidence:** High — directly observed in code.
- **Type:** Observed defect.
- **Recommended next action:** Iterate `char_indices` or copy byte slices verbatim (only inspect ASCII delimiters) so multi-byte sequences pass through unchanged; add a non-ASCII regression test.
- **Status:** Resolved (2026-12-11) — both passes now accumulate bytes into `Vec<u8>` and `String::from_utf8` the output; `preserves_non_ascii_utf8` regression test added.

**Finding 2:**

- **ID:** AUDIT-BUILD-002
- **Finding:** `extends`-merged `include`/`exclude`/`files`/`references` and path-bearing `compilerOptions` (`outDir`, `rootDir`, `baseUrl`, `paths` targets, `typeRoots`) keep the base file's relative strings without rebasing to the base file's directory. tsc resolves relative paths in an inherited config against the config file they originated in; the flattened `TsConfig` presents them as effective values with no provenance, so a consumer resolving them against the leaf config's directory gets wrong paths — exactly the multi-directory extends case the fixture models.
- **Affected area:** `core/src/build/tsconfig.rs` (`Merged::absorb`, `parse_tsconfig` mapping of `include`/`exclude`/`files`/`references`/`compiler_options`)
- **Evidence and locations inspected:** `Merged` stores raw `Vec<String>`/`Value` per field and `absorb` replaces wholesale; no per-field source path is retained, so rebasing is impossible downstream. Current consumers (`strata tsconfig` text/JSON printing, `versions` target/lib detection) do not resolve these paths, so impact is latent.
- **Impact and likelihood:** Impact Low today (no consumer resolves the paths yet); Likelihood Certain once a consumer (e.g., module-resolution or include-glob expansion) uses them on chained configs.
- **Confidence:** High on the code shape; Medium on tsc semantics details (documented TS behavior: relative paths resolve against the originating config file).
- **Type:** Observed gap.
- **Recommended next action:** Record per-field provenance (originating config path) or rebase path-bearing fields to absolute/leaf-relative paths at merge time; document the choice in the module docs.
- **Status:** Resolved (2026-12-11) — `TsConfig` now carries `field_sources` (per-field originating config path); module docs document the provenance contract and integration tests assert leaf-vs-base origins across the fixture's cross-directory `extends` chain. Consumers must resolve inherited relative paths against the recorded origin directory.

**Finding 3:**

- **ID:** AUDIT-CONCEPT-001
- **Finding:** `apply_overrides` appends the override `EvidenceItem` to `c.supporting` unconditionally — including when the asserted verdict downgrades or rejects the classification. A `rejected` classification then carries "supporting" evidence that is actually a human dispute note; the new `inferred:` wording makes the mismatch more visible but the category is still wrong.
- **Affected area:** `cli/src/concepts.rs` (`apply_overrides`, ~line 1350)
- **Evidence and locations inspected:** `c.supporting.push(EvidenceItem { description, matched: true })` runs for every applied override regardless of asserted verdict; `Classification` has `counterevidence`/`relation_notes` channels that would fit a downgrade better.
- **Impact and likelihood:** Impact Low — display/evidence semantics only; inferred facts are never mutated. Likelihood Certain — every downgrading override hits it.
- **Confidence:** High — directly observed.
- **Type:** Observed gap.
- **Recommended next action:** Route dispute notes to `relation_notes` or `counterevidence` when the asserted verdict is weaker than inferred; keep `supporting` for promotions/confirmations.
- **Status:** Resolved (2026-12-11) — downgrading/rejecting overrides now append the dispute note to `relation_notes`; promotions and confirmations keep `supporting` evidence.

**Positive observations:**
- JSONC stripper is string- and escape-aware for ASCII input; extends cycle guard, diamond re-merge, and package-specifier provenance are tested.
- `[concepts] disable` ordering (before duplicate-name check) is tested both directions; `strata config` surfaces the new key; global-config scope warnings cover it.
- Pass-registry consolidation removed three literal name lists; `dataflow::run` no longer silently defaults on typos.

### Summary

**Overall assessment:**
The batch is in good shape — tests, docs, and engine gating were updated in-step. One real defect (UTF-8 corruption in the JSONC stripper) and two latent gaps (extends path rebasing, override evidence category) were found; none block the merge that already happened.

**Key themes:**
- New parsers keep "recorded-not-resolved" boundaries honest, but flattened merge models lose per-field provenance needed for correct path semantics later.
- Byte-wise text processing is a recurring hazard for JSONC/DSL strippers.

**Positive observations:**
See above — coverage and doc discipline were consistent with repo conventions.

### Recommendations

**Immediate actions (high priority):**
- [ ] Fix UTF-8 handling in `strip_jsonc`/`strip_trailing_commas` + regression test (AUDIT-BUILD-001)

**Short-term actions (medium priority):**
- [x] Decide and implement extends path provenance/rebasing before any consumer resolves `include`/`files`/`compilerOptions` paths (AUDIT-BUILD-002) — resolved via per-field `field_sources` provenance
- [ ] Route downgrading override notes out of `supporting` (AUDIT-CONCEPT-001)

**Long-term actions (low priority):**
- [ ] None.

**Process improvements:**
- [ ] None — cadence artifacts (this audit, docs updates) were produced in-step.

### Follow-up

**Who is responsible for follow-up?**
Next `work` session touching `core::build::tsconfig` or `cli::concepts`.

**When should this audit be repeated?**
At the next phase boundary or after the 2B canonical build-model work begins (it will consume the tsconfig model and should resolve AUDIT-BUILD-002 first).

**How will findings be tracked?**
`docs/audits/findings-index.md`.
