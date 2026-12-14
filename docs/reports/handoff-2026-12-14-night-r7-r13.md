# Handoff — Night Work Session: X10/X9 Consumers, X12 Variant Extraction, Roadmap 4.4 Hardening + Security Suite (2026-12-14)

## Task Summary

**What was the task?**
Autonomous `night`-effort `work` session per `docs/development/agent-session-types.md` → `agent-kickoff-prompt.md`: run implementation rounds until a stop condition, PR at round boundaries, handoff on stop. This thread continued from `handoff-2026-12-14-next-round-r6.md`.

**What did you accomplish?**
Seven rounds, all merged to `main` (HEAD `83e1c37`):

- **Round 7 (PR #344, `416119e`):**
  - `feat(dataflow): induction-bounds analysis + build-parser depth bounds` — X10 consumer: `induction_bounds` analysis (19th CFG analysis) reporting refined per-use intervals as `interval_bound` facts under `analysis="induction-bounds"`; `LoopRegion` header/body/latch/exit block ids stamped by Rust `gen_for`; `CACHE_FORMAT_VERSION` 3→4; decision `docs/decisions/induction-bounds-analysis.md`. Roadmap 4.4: `MAX_EXPR_DEPTH` (64) for Meson expression recursion, `MAX_XML_DEPTH` (256) for Maven `parse_xml`.
- **Round 8 (PR #345, `0fd7fa8`):**
  - `feat(dataflow): error-path analysis + Cargo glob hardening` — X9 consumer: `error_path_analysis` (20th analysis) classifying `FunctionGraph::error_edges` by exit-reachability and error-only blocks; `Fact::ErrorPath` + `dataflow.error-path` pass + CLI arm; decision `docs/decisions/error-path-analysis.md`. Roadmap 4.4: iterative `comp_match`, memoized `path_components_match`, `MAX_MEMBER_EXPANSIONS`/`MAX_GLOB_PATTERN_LEN` for Cargo workspace globs.
- **Round 9 (PR #346, `9496a31`):**
  - `fix(build): glob budget sharing + X12 C++/Java variant symbols` — cadence batch audit `docs/audits/2026-12-14-pr344-345-batch-audit.md` (found AUDIT-BUILD-012, resolved same-day: shared expansion budget + `MAX_GLOB_PATTERNS`); C++ `enumerator` and Java `enum_constant` → `SymbolKind::Variant` (`detail="unit"`, enum scope container).
- **Round 10 (PR #347, `3057b29`):**
  - `feat(semantic): Python Enum member variant symbols (X12)` — `Enum`/`IntEnum`/`StrEnum`/`Flag`/`IntFlag` (dotted bases matched on final segment) emit `Variant` for simple `NAME = value` members; underscore-prefixed names and non-identifier targets skipped.
- **Round 11 (PR #348, `5390f6d`):**
  - `test(build): dedicated hostile-input security suite` — `core/tests/security_inputs.rs`: ten timeout-guarded cases against public path-based parser APIs (Meson/Maven depth, Makefile/CMake includes, tsconfig extends, Cargo globs, serde_json recursion limits on compile_commands/package.json/CMakePresets, Gradle iterative scanner). Roadmap 4.4 "Add security tests" item done.
- **Round 12 (PR #349, `02136c4`):**
  - `docs(audit): PRs #346–#348 batch audit` — `docs/audits/2026-12-14-pr346-348-batch-audit.md`; findings AUDIT-BUILD-013 (open at audit time) and AUDIT-FE-001 (open); backfilled missing audit-history rows for PRs #338–#341 and #344–#345.
- **Round 13 (PR #350, `83e1c37`):**
  - `fix(build): meter Cargo exclude-pattern evaluations (AUDIT-BUILD-013)` — `MAX_EXCLUDE_EVALUATIONS` (250k) shared budget threaded through `resolve_workspace_members` → `expand_member_pattern` → `descend_members` → `is_excluded_rel`; fail-open on exhaustion; regression `exclude_evaluations_are_metered`.

**Status:**
- [x] All rounds merged; stopped at a clean round boundary (context budget)

## What You Inspected

**Files examined:**
- `core/src/dataflow.rs` — `LoopRegion`, `induction_bounds`, `ErrorPath`, `error_path_analysis`, `ANALYSES` registry, tests
- `core/src/fact_store.rs` — `Fact::ErrorPath` plumbing (~4 touch points: enum, `provenance()`, serialize ~line 1958, deserialize ~line 4333)
- `core/src/{passes,explain,cache,findings}.rs` — pass registry, `fact_ref` arm, `CACHE_FORMAT_VERSION`, `FINDING_FACT_TYPES` (verified `error_path`/`interval_bound` correctly excluded as evidence)
- `cli/src/dataflow.rs` — `induction-bounds`/`error-path` CLI arms
- `frontends/src/rust/cfg.rs` — `gen_for` region stamping
- `frontends/src/{cpp,java,python}.rs` — variant extraction arms, scope/container handling, tree-sitter-python `node-types.json` (verified `class_definition.superclasses`/`body`, `assignment.left`/`right` fields)
- `core/src/build/{cargo,meson,maven,mod,cmake,tsconfig,compile_commands,package_json,cmake_presets,gradle}.rs` — recursion bounds, glob matcher, hostile-input surface census
- `core/src/plugin.rs` — assessed sandbox state (process isolation + timeout + caps; explicitly not a security sandbox)
- `docs/audits/{findings-index.md,2026-12-14-pr344-345-batch-audit.md}` + audit template conventions

**Areas investigated:**
- `error_edges`/`inductions` parallel-annotation architecture on `FunctionGraph` (serde-defaulted; consumers opt-in)
- X12 variant vocabulary: `detail` = payload shape (`unit`/`tuple`/`struct`); Python members use `"unit"` (backing value ≠ payload, consistent with Rust discriminant handling)
- Cargo glob worst-case work: per-node `is_excluded_rel` scans were the residual after per-pattern budgets (→ AUDIT-BUILD-013 → fixed)

## What You Changed

**Files created:**
- `docs/audits/2026-12-14-pr344-345-batch-audit.md`, `docs/audits/2026-12-14-pr346-348-batch-audit.md`
- `docs/decisions/{induction-bounds-analysis,error-path-analysis}.md`
- `core/tests/security_inputs.rs`

**Files modified (highlights):**
- `core/src/dataflow.rs`, `core/src/fact_store.rs`, `core/src/{passes,explain,cache}.rs`, `cli/src/dataflow.rs` — two new analyses + fact plumbing
- `core/src/build/{cargo,meson,maven}.rs` — glob hardening + depth bounds + exclude-evaluation budget
- `frontends/src/{cpp,java,python}.rs`, `core/src/semantic_model.rs` — `SymbolKind::Variant` producers for three more languages
- `docs/{planning/capability-extensions,project-status,development/implementation-roadmap,audits/findings-index}.md` — status/decision/audit records

**Dependencies added:** none

## Resume State

**Current position:**
- Active task/increment: none — clean boundary after PR #350 merge; `main` = `83e1c37`
- Exact next action: select the next round-8+ batch per night-effort sizing and start a fresh branch from `main`
- Todo/done state: rounds 7–13 complete (7 PRs); cadence audit consumed through PRs #346–#348; AUDIT-BUILD-013 resolved

**Durable state already written:**
- [x] `docs/project-status.md` — entries through the AUDIT-BUILD-013 fix
- [x] `docs/planning/capability-extensions.md` — X9/X10/X12 rows current
- [x] `docs/audits/findings-index.md` — current through AUDIT-BUILD-013 resolution (61 findings, 5 open, 50 resolved)
- [x] This handoff

**Compression safety:**
- [x] No in-progress task; next agent starts a new round from `main`
- [x] Next agent should reread `docs/project-status.md` tail + `docs/planning/capability-extensions.md` remaining-work columns before selecting

## What Remains

**Unfinished work (next-batch candidates, roughly by size):**
- [ ] **X12 state lattice** — variant facts → state tracking, `Option`-only Rust slice (the big one; prerequisites now all landed: variant symbols for Rust/C++/Java/Python, `entity_kind_for` → `Other("variant")`)
- [ ] **X10 remainder** — `while`-style induction recognition, step sizes (`.step_by` — note: step doesn't affect interval bounds, only trip count), trip-count/post-loop exit values
- [ ] **X9 remainder** — precise catch-handler producers where lowerings allow (decision `error-flow-edges.md` deferred approximate tagging); `error_only_blocks` semantics revisit
- [ ] **Roadmap 4.4 remainder** — plugin sandbox improvements (env scrubbing/capability tightening — likely needs a decision record); `strata.toml`/plugin-manifest/SARIF hostile-input coverage extension for `security_inputs.rs`
- [ ] **AUDIT-FE-001 (open)** — Python enum-member recall: chained `A = B = 1` (emits only `A`), tuple-unpack `A, B = 1, 2` (emits none); `Enum`-named user-base false positives. Revisit when X12 consumer recall requirements are known
- [ ] **G-series** — `strata-result/1` per-command payload normalization breadth; X33 watch/incremental daemon mode
- [ ] **Roadmap 4.2** — real-project corpus expansion (needs external repos; likely blocked offline)
- [ ] **Roadmap 4.1/B6** — re-scoped digest-skip remainder (unsupported-language cache-key skip noted as remaining)

**Known issues:**
- AUDIT-FE-001 (above) — only open finding from recent audits besides older AUDIT-CLI-003 (workaround-marker lexical limits, pending X36 measurement)

**Follow-up tasks:**
- [ ] Next cadence audit owed after ~3–5 more items (last: PRs #346–#348)
- [ ] `error_path` fact verified absent from `FINDING_FACT_TYPES` (evidence family) — no action needed, noted for completeness

## Where to Look

**For the next person working on this:**
- Start here: `docs/project-status.md` (tail entries) + `docs/planning/capability-extensions.md` (X9/X10/X12 rows' "remaining" columns)
- Key files: `core/src/dataflow.rs` (analysis registry `ANALYSES`, `error_edges`/`inductions` annotations), `core/src/fact_store.rs` (`Fact` enum ~4 plumbing points per variant), `core/src/semantic_model.rs` (`SymbolKind::Variant`), `frontends/src/python.rs` (`collect_enum_variants` — AUDIT-FE-001 site), `core/src/build/cargo.rs` (glob budgets)
- Key functions/modules: `induction_bounds`, `error_path_analysis`, `collect_py_symbols`/`collect_enum_variants`, `resolve_workspace_members`/`descend_members`/`is_excluded_rel`
- Related decisions: `docs/decisions/{induction-bounds-analysis,error-path-analysis,error-flow-edges,loop-induction-bounds,maybe-null-analysis}.md`
- Related audits: `docs/audits/2026-12-14-pr346-348-batch-audit.md` (open AUDIT-FE-001), `docs/audits/findings-index.md`

**For understanding the context:**
- Background: `docs/development/agent-kickoff-prompt.md` (round loop), `docs/development/agent-cadence.md` (audit triggers)
- Prior handoffs: `docs/reports/handoff-2026-12-14-next-round-r6.md` and earlier `next-round*` files

## Verification Performed

**Tests run:**
```bash
cargo test --workspace          # green at every merge (596 core / 422 cli / 422+ frontends etc.)
cargo clippy --workspace --all-targets -- -D warnings   # clean
cargo fmt --all / --check       # clean
cargo test -p strata-core --test security_inputs   # 10/10 in ~0.03s
cargo test -p strata-frontends python:: / build::cargo::tests::exclude_evaluations_are_metered  # targeted
```

**Results:**
- All tests passed; clippy/fmt clean; CI green on all 7 PRs before each merge

**Manual checks:**
- [x] `strata dataflow <rust-with-?> --analysis error-path` CLI smoke (round 8)
- [x] `SEMANTIC_SCHEMA_VERSION` verified correctly unchanged (4) for variant-producer additions — no shape change
- [x] tree-sitter-python `node-types.json` consulted to verify `class_definition`/`assignment` field assumptions

## What You Learned

**Surprises or discoveries:**
- `Fact` enum plumbing is ~4 touch points per variant (enum def, `provenance()`, serialize, deserialize) plus `explain.rs::fact_ref` — compiler catches non-exhaustive matches
- `is_excluded_rel` runs per descended node, so per-pattern *and* per-node caps still multiply — total-work budgeting needs a dedicated counter (AUDIT-BUILD-013 lesson: count caps ≠ work bounds)
- Python `Enum` extraction is purely syntactic: `enum.Enum` dotted bases work via final-segment match, but user-defined `Enum` bases false-positive (AUDIT-FE-001)
- `docs/audits/findings-index.md` audit-history table had silently missed two prior audit rows — backfilled; worth checking the table (not just the sources list) when indexing audits

**Things that didn't work:**
- Charging exclude evaluations to the member-expansion budget — rejected: legit workspaces with modest exclude lists could starve member resolution; separate `MAX_EXCLUDE_EVALUATIONS` chosen instead

**Process improvements:**
- The `run()`-thread + `recv_timeout` pattern in `security_inputs.rs` is a reusable shape for hang-regression tests elsewhere

## Uncertainty

**What you couldn't verify:**
- AUDIT-FE-001's CPython semantics claims (chained/unpacked enum members) are from language knowledge, not executed against CPython — validate before deciding recall fixes matter
- `MAX_EXCLUDE_EVALUATIONS` = 250k sizing is a judgment call (covers ~50k nodes × 5 excludes); no profiling data on real hostile-vs-legit ratios
- X12 state-lattice scope is unestimated — first consumer slice needs its own planning

**Assumptions made:**
- Python enum members' `detail="unit"` is correct (backing value isn't a payload) — consistent with Rust `Disc = 4` precedent, but X12 consumers should confirm
- serde_json/toml recursion limits are an acceptable inherited bound for JSON/TOML manifest parsing (verified empirically for serde_json via `security_inputs.rs`; toml path not directly tested)

**Open questions:**
- Does the X12 state lattice need Python/TS variant recall completeness (AUDIT-FE-001) or is Rust `Option`-only sufficient for the first slice?
- Plugin sandbox improvements (4.4 remainder): env scrubbing vs capability allowlist — needs a decision record before implementation

## Risks

**Risks introduced:**
- `MAX_EXCLUDE_EVALUATIONS` fail-open could include extra member dirs on pathological manifests — mitigated by the `Cargo.toml`-is-file probe; bounded blast radius
- Variant extraction false positives (AUDIT-FE-001) could add spurious `variant` entities for coincidental `Enum` bases — low likelihood, documented

**Existing risks this affects:**
- None new; 4.4 hostile-input surface is now covered by an explicit regression suite (`core/tests/security_inputs.rs`) — extend it when new untrusted-input parsers land

## Documentation Updates

- `docs/project-status.md` — entries through PR #350
- `docs/planning/capability-extensions.md` — X9/X10/X12 status + remaining columns current
- `docs/development/implementation-roadmap.md` — §4.4 status through security-test suite
- `docs/audits/findings-index.md` — through AUDIT-BUILD-013 resolution
- `docs/decisions/{induction-bounds-analysis,error-path-analysis}.md` — new decision records
- `docs/audits/2026-12-14-pr344-345-batch-audit.md`, `2026-12-14-pr346-348-batch-audit.md` — new audits
