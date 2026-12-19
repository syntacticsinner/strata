# Handoff — Work Session (Auto Effort): X18 Suppressions, X19 `api --variant-diff`, Test-Marker Refinement, Batch Audit

**Date:** 2026-12-19
**Session type:** `work` / `auto` effort (agent-judged batch per round)
**Status:** Complete — clean stop at merged `main` (`aa1967d`)

## Task Summary

**What was the task?**
Autonomous `work` kickoff, `auto` effort, no focus — select and land
batches from the capability-extensions/roadmap queue until a stop
condition, applying the cadence rules (audit at 3–5 landed items,
handoff at session end).

**What did you accomplish?**
Four PRs landed, all CI-green:

- **#401** (`190440f`) — X18 attribute-level suppressions:
  `core::semantic_model::suppresses_finding` maps `symbol_attribute`
  texts to finding `rule_id`s (Rust `allow`/`expect` lints, Java
  `@SuppressWarnings` values, C/C++ bare attributes);
  `deadcode.unreachable-function` findings are dropped on suppressed
  entities; C/C++ `Symbol::attributes` extraction via shared
  `frontends::c::c_attributes` (`attribute_declaration`/
  `attribute_specifier` + declarator wrappers, parameter lists
  excluded); decision `docs/decisions/attribute-level-suppressions.md`
- **#402** (`5fbb8cc`) — X19 remainder: `strata api --variant-diff`
  groups `symbol_visibility` facts by canonical variant into shared
  vs conditional entities (presence- and value-level), reusing
  `findings::variant_diff` bucket semantics; mutually exclusive with
  `--variant`/`--visibility`/`--limit`/`--cursor`
- **#403** (`2459503`) — test-marker refinement resolving batch-audit
  observations 2–3: `cfg_attr(G, ...)` applied attributes recognized;
  new `is_direct_test_marker_attribute` separates direct markers
  (`#[test]`/`@Test`/applied forms) from `cfg(...)` gates —
  `deadcode`/`testimpact` attribute-root scans now require direct
  markers so `#[cfg(test)]`-gated helpers/fixtures stay subject to
  reachability instead of rooting as tests
- **#408** (`aa1967d`) — cadence audit of #401–#403
  (`docs/audits/2026-12-19-prs401-403-x18-x19-batch-audit.md`) +
  same-day fix for **AUDIT-CORE-001**: `suppresses_finding`'s Java
  `@SuppressWarnings` branch now unwraps the `{...}` array-initializer
  form (the valid multi-value syntax previously never matched; the
  old test exercised `("a", "b")`, which is not valid Java). Five
  audit observations recorded; findings-index audit-history table
  backfilled with five missing 2026-12-18/19 rows.

**Status:** Complete.

## What You Inspected

**Files examined:**
- `core/src/semantic_model.rs` — both test-marker matchers,
  `suppresses_finding` + vocabulary tables, `split_top_level_commas`
- `core/src/deadcode.rs` — `attribute_roots`, `suppressed` set,
  `entry_point` classification
- `core/src/testimpact.rs` — coverage-root scans, candidate hints
- `cli/src/api.rs` — `collect_diff` variant grouping, mutual-exclusion
  validation, JSON/text rendering
- `cli/src/entities.rs` — fact emission: one `fact_variant` per
  symbol (`base.merge(extra_variant(sym.range))`)
- `core/src/fact_store.rs` — `query_by_type_with_variants` signature
- `core/src/findings.rs` — `variant_diff` convention comparison
- `frontends/src/c.rs`, `cpp.rs`, `java.rs`, `rust.rs` — attribute
  extraction, `@`-strip, `test_gates` propagation
- `docs/decisions/attribute-level-suppressions.md` — limitation
  claims verified against code

**Areas investigated:**
- Whether variant-conditional suppression could over-suppress —
  verified unreachable today (no `cfg_attr` suppression modeling;
  `allow` exists only unconditionally on symbols existing in those
  variants)
- Whether `api --variant-diff`'s `"{}"`-as-bucket matches
  `findings::variant_diff` — confirmed same convention

## What You Changed

**Files created:**
- `docs/audits/2026-12-19-prs401-403-x18-x19-batch-audit.md` — batch audit
- `docs/decisions/attribute-level-suppressions.md` — decision record (#401)

**Files modified (across the four PRs):**
- `core/src/semantic_model.rs` — `suppresses_finding`,
  `is_direct_test_marker_attribute`, `cfg_attr_applied_attributes`,
  `test_marker_leaf`, Java array-form unwrap (AUDIT-CORE-001)
- `core/src/deadcode.rs` — suppression filter, direct-marker roots
- `core/src/testimpact.rs` — direct-marker roots
- `cli/src/api.rs`, `cli/src/main.rs` — `--variant-diff`
- `frontends/src/c.rs`, `frontends/src/cpp.rs` — `c_attributes`
- `docs/planning/capability-extensions.md` — X2/X16/X18/X19 rows
- `docs/audits/findings-index.md` — AUDIT-CORE-001 + history backfill
- `docs/audits/2026-12-19-prs392-394-x16-x19-batch-audit.md` — addendum
- `docs/development/implementation-roadmap.md`,
  `docs/project-status.md`, `docs/decisions/README.md`

## Resume State

**Current position:**
- Active task/increment: none — session stopped at merged `main`
- Exact next action: next `/kickoff` — recommended `plan` or
  `research` (see What Remains)
- Todo/done state: Round 1 (X18) done; Round 2/3 (`api --variant-diff`)
  done; Round 4 (audit-observation fixes) done; cadence audit done;
  handoff written

**Durable state already written:**
- [x] Roadmap/status docs updated through all four PRs
- [x] Session notes/handoff updated (this file)
- [x] Deferrals/blockers recorded (audit observations, capability rows)

**Compression safety:**
- [x] Current task is checkpointed at a verifiable boundary
- [x] No in-progress task is expected to span context compression
- [x] Next agent should reread `docs/planning/capability-extensions.md`
  remainder columns before selecting a batch

## What Remains

**Unfinished work:**
- [ ] X16 `reference`-fact joins — `Fact::Reference` records
  call/import occurrences (kind/text/file/row/col) but has **no
  caller entity id and symbols carry no ranges**, so joining
  references to entities needs producer/schema work plus a design
  decision on name-resolution scope (file-local vs crate vs
  qualified). Recommend a `plan`/`research` session first.
- [ ] X12 remainder — user-enum variant-state tracking, TS-union
  extraction, payload bindings, interprocedural return summaries
  (all deep; payload bindings especially)
- [ ] X9 remainder — Go error-idiom recognition "needs a non-CFG
  mechanism" (gated)
- [ ] X21 bounded symbolic execution — gated on solver research
  (research backlog)
- [ ] X28/X30 remainders; roadmap 4.4 sandboxing (gated)
- [ ] Audit observations (non-blocking): `cfg (` whitespace gap in
  cfg matchers; `api --variant-diff` treats `"{}"` as an opaque
  variant bucket (consistent with `findings::variant_diff`, but
  agnostic-only entities report `absent_under` concretely-tagged
  variants); `cfg_attr` gates ignored in test markers (documented);
  module/impl-level `#[allow]` non-propagation (documented
  follow-up)

**Known issues:** none open (findings-index Open = 0).

**Follow-up tasks:**
- [ ] `strata api --include-unmarked` view for importable-by-default
  languages (X19 observation 4 — documented trade-off)
- [ ] Scope-level `#[allow]` inheritance mirroring `test_gates`
  (decision-record follow-up)
- [ ] `cfg_attr` guard evaluation for suppression attributes
  (decision-record follow-up)

## Where to Look

**For the next person working on this:**
- Start here: `docs/planning/capability-extensions.md` — X2/X12/X16/
  X18/X19/X21 remainder columns are the live queue
- Key files: `core/src/semantic_model.rs` (matchers),
  `core/src/deadcode.rs`, `core/src/testimpact.rs`,
  `cli/src/api.rs`, `cli/src/entities.rs` (fact emission/variants)
- Key functions: `suppresses_finding`,
  `is_direct_test_marker_attribute`, `is_test_marker_attribute`,
  `cfg_attr_applied_attributes`, `test_coverage`, `dead_functions`,
  `collect_diff`
- Related decisions: `docs/decisions/attribute-level-suppressions.md`,
  `symbol-visibility.md`, `dead-code-entry-points.md`
- Related audit: `docs/audits/2026-12-19-prs401-403-x18-x19-batch-audit.md`

**For understanding the context:**
- Background: `docs/development/agent-session-types.md`,
  `docs/development/agent-cadence.md`
- Architecture: `docs/planning/integration-contracts.md` (fact
  families, variant model)
- Prior work: handoffs `handoff-2026-12-19-work-night-x16-x19-api.md`,
  `handoff-2026-12-19-plan-planning-reconciliation.md`

## Verification Performed

**Tests run:**
```bash
cargo build --workspace
cargo test --workspace        # all green (657 core tests)
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo test -p strata-cli -- api::
```

**Results:**
- All tests passed; build, clippy, fmt clean on every PR
- CI green on #401, #402, #403, #408 before merge

**Manual checks:**
- [x] Matcher edge cases exercised via unit tests (`cfg_attr` forms,
  Java array form, gate-vs-direct distinction)
- [x] Variant-tag flow traced: `symbol_attribute`/`symbol_visibility`
  facts carry the symbol's own `fact_variant`
- [x] `findings::variant_diff` convention compared against
  `collect_diff` bucket semantics

## What You Learned

**Surprises or discoveries:**
- Java annotation multi-value syntax is `{...}` array initializer —
  the comma form tested originally was not valid Java; real-world
  code would have silently missed suppressions (AUDIT-CORE-001)
- `#[cfg(test)]` alone never makes a Rust item a test (needs
  `#[test]`) — so treating cfg-gates as non-roots is *more* correct,
  not just quieter
- A concurrent worker landed `docs/research/scale-budgets-and-large-project-handling.md`
  and a `concept-evidence-layers` decision draft mid-session;
  uncommitted WIP was stashed/restored around branch switches —
  check `git status`/`git stash list` before assuming the tree is
  clean

**Things that didn't work:**
- First attempt to move `api --variant-diff` onto a fresh branch
  failed because `gh pr merge --delete-branch` exits nonzero while
  checked out on the merged branch, aborting the `&&` chain before
  `git stash` ran — merge PRs from `main`, not the feature branch

**Process improvements:**
- None beyond existing cadence coverage; the 3–5-item audit trigger
  caught a real (if minor) defect, validating the cadence

## Uncertainty

**What you couldn't verify:**
- `api --variant-diff` behavior on a real large multi-variant corpus
  store — unit-tested only
- Whether `"{}"`-as-opaque-bucket in variant diffs should treat
  agnostic facts as covering all variants — consistent with
  `findings::variant_diff` today; flagged as observation 2

**Assumptions made:**
- `cfg_attr` applied attributes treated as active in every stored
  variant (gate evaluation deferred) — documented in matcher docs
- Direct-marker requirement for attribute roots accepted the narrow
  regression that an uncalled `#[cfg(test)] fn non_test_name()` is
  now reported dead — judged correct since it is not runnable as a
  test without `#[test]`

**Open questions:**
- X16 reference-fact join semantics (resolution scope, whether
  references need an enclosing-entity field) — needs a decision
  record before implementation

## Risks

**Risks introduced:**
- None significant — all changes are additive matchers/filters with
  conservative (under-reporting) failure directions except the
  AUDIT-CORE-001 fix which corrects an under-suppression

**Existing risks this affects:**
- F1 (variant model partial derivation) — variant-diff output is only
  as complete as stored variant tags; unchanged risk profile

## Documentation Updates

**Documentation created:**
- `docs/audits/2026-12-19-prs401-403-x18-x19-batch-audit.md`
- `docs/decisions/attribute-level-suppressions.md` (in #401)
- This handoff

**Documentation updated:**
- `docs/planning/capability-extensions.md` — X2/X16/X18/X19 rows
- `docs/audits/findings-index.md` — AUDIT-CORE-001, sources, stats,
  five backfilled history rows
- `docs/audits/2026-12-19-prs392-394-x16-x19-batch-audit.md` — addendum
- `docs/development/implementation-roadmap.md` — log entries
- `docs/project-status.md`, `docs/decisions/README.md` (#401)

**Documentation that needs updating:** none known.

## Commits

**Commit messages (squash-merged):**
```
190440f - feat(deadcode): honor attribute-level suppressions (X18) (#401)
5fbb8cc - feat(cli): api --variant-diff for per-variant API surface comparison (X19) (#402)
2459503 - fix(core): distinguish direct test markers from cfg gates (X16/X2) (#403)
aa1967d - fix(core): match @SuppressWarnings array-initializer form (AUDIT-CORE-001) (#408)
```

**Branch:** `main` at `aa1967d`; all feature branches deleted on merge.
