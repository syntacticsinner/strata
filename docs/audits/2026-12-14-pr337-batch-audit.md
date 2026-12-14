# PR #337 batch audit — corpus resilience, maybe-null analysis, findings pagination (2026-12-14)

## Audit metadata

**Audit title:** PR #337 batch audit — `corpus run` streaming/per-entry results/RSS guard, `maybe-null-analysis` (X11 first slice) + `ConstValue::Undefined`, `findings` offset pagination

**Audit type:** Change-level audit

**Audit scale:** Change-level audit

**Auditor:** Devin

**Date:** 2026-12-14

**Scope:** Squash-merged PR #337 (`7e9a4de`, three logical commits): `cli::corpus` run-loop resilience (`run_with_progress`, `--results-dir` atomic per-entry `EntryRun` files, `--baselines` per-entry writes, `--max-rss-mb` skip guard), `core::dataflow::maybe_null_analysis` + `null_must_envs` reuse + `ConstValue::Undefined` propagation (JS/TS `undefined` literal), `cli::findings` `--limit`/`--cursor` offset pagination, `CACHE_FORMAT_VERSION` 2→3.

**Timebox:** Single session

## Context and objectives

**Why this audit?**
Agent-cadence trigger: every 3–5 completed roadmap items within a phase requires a scoped audit (`docs/development/agent-cadence.md`). The merged batch completed three bounded increments (roadmap 4.3 corpus reliability slice, capability X11 first slice, findings pagination).

**What are we trying to learn?**
- Is the maybe-null may-lattice fixpoint sound (termination, join semantics, disjointness vs `null-analysis`)?
- Does the corpus run loop keep crash-safe per-entry progress without corrupting baselines or reports?
- Are the new pagination surfaces consistent with sibling commands?

**What triggered this audit?**
Cadence rule in `docs/development/agent-cadence.md` (3–5 roadmap items per scoped audit); owed from the previous session's deferral.

## Evidence inspected

**Files and directories:**
- [x] `cli/src/corpus.rs` — `RunOptions` (resume/results_dir/max_rss_mb fields), `options_fingerprint`, `prior_result`, `run_inner` loop (resume reuse, RSS guard placement, `finish_entry` per entry), `skipped_run`, `EntryRun` serde shape
- [x] `core/src/dataflow.rs` — `maybe_null_transfer_def`/`maybe_null_apply_defs`/`maybe_null_envs`/`maybe_null_analysis` (~lines 3455–3606), `null_cfg_shape`/`null_must_envs` sharing, `ConstValue::Undefined`/`is_nullish` (~lines 116–134, 249, 1982, 2343, 2744), `maybe_null_*` test coverage (~lines 8597–8793)
- [x] `cli/src/dataflow.rs` — `maybe-null-analysis` CLI arm (~line 1883), pass-registry entry `dataflow.maybe-null-analysis` in `core/src/passes.rs:190`
- [x] `frontends/src/js/cfg.rs` — `undefined` → `DefValue::Const(ConstValue::Undefined)` (~line 1746) + `def_value` test (~line 2503)
- [x] `cli/src/findings.rs` — `--limit`/`--cursor` offset pagination over sorted fact keys
- [x] `cli/src/page.rs` (follow-up branch) — shared `Page` helper used by findings/dead-code/clusters/workarounds/overrides
- [x] `core/src/cache.rs` — `CACHE_FORMAT_VERSION = "3"` salt on cache keys (~line 39)
- [x] `cli/src/main.rs` — `corpus run` flag parsing; `--resume` requires `--results-dir` (~line 4859)

**Documentation:**
- [x] `docs/decisions/corpus-manifest.md`, `docs/decisions/maybe-null-analysis.md`, `docs/development/implementation-roadmap.md` (4.3/X11), `docs/project-status.md` — claims match implementation

**Tests:**
- [x] `cargo test -p strata-cli corpus::` (12 passed incl. resume reuse test), `cargo test -p strata-cli` (98 passed), workspace build/clippy/fmt green at merge and on follow-up branch

**Coverage limits:**
- Maybe-null analysis verified by unit tests on synthetic `FunctionGraph`s; not exercised on a large real corpus (dataflow runs are opt-in and slow).
- RSS guard verified by code inspection only — no test forces `peak_memory_bytes` over a limit.
- Resume reuse verified for the happy path + fingerprint mismatch; cross-version reuse (strata upgrade between runs) not exercised.

## Findings

### AUDIT-CORPUS-001 — `--resume` cannot detect drift for unpinned revisions

- **Finding:** `prior_result` reuses a stored `ok` result when `run.status == "ok"`, `run.revision == entry.revision`, and the options fingerprint matches (`cli/src/corpus.rs` ~line 275). For `repo` entries with `revision: None` (floating default branch) and for `path` entries, upstream/local content can change while `revision` still compares equal (`None == None`), so stale metrics are silently reused. The `RunOptions::resume` doc comment calls out `path` entries but not floating `repo` entries, which have the identical gap.
- **Affected area:** `cli/src/corpus.rs` (`prior_result`, `RunOptions::resume` docs)
- **Evidence:** `entry_source` shows `revision` is optional for repo entries (`cli/src/corpus.rs` ~line 56); `prior_result` compares only `revision`, never `resolved_revision`; resume reuse happens before any checkout, so the current HEAD is unknowable at decision time.
- **Type:** Observed gap
- **Impact:** Low — stale baseline metrics for floating/path entries; pinned-SHA entries (the common reproducible case) are unaffected.
- **Likelihood:** Medium — any manifest entry without a `revision` pin, or any local `path` entry edited between runs.
- **Confidence:** High — directly observed in code; doc comment partially acknowledges it.
- **Recommended next action:** Document the floating-revision caveat alongside the `path` caveat (or include `resolved_revision` in the reuse check for `git` checkouts, accepting that it requires a fetch/checkout to evaluate).
- **Status:** Resolved same-day — inherent limitation documented in `RunOptions::resume` + `corpus-manifest.md` (resolved HEAD unknowable without checkout; pin revisions for reproducible resumes)

### AUDIT-CORPUS-002 — resume fingerprint ignores strata version / analysis set

- **Finding:** `options_fingerprint` hashes only `with_callgraph`/`with_dataflow`/`with_concepts` (`cli/src/corpus.rs` ~line 256). A stored `ok` result produced by an older strata binary — e.g., before `maybe-null-analysis` existed, or under different analysis semantics — is reused across upgrades whenever the three flags match, so per-analysis metric counts silently reflect the old analysis set.
- **Affected area:** `cli/src/corpus.rs` (`options_fingerprint`, `prior_result`)
- **Evidence:** fingerprint inputs enumerated at ~line 258; `EntryRun.options_fingerprint` doc (~line 142) names only the three flags; `CACHE_FORMAT_VERSION` ("3") already exists as a format salt but is not folded in.
- **Type:** Observed gap
- **Impact:** Low — stale metrics across version upgrades; within a single version the fingerprint is correct (`only`/`max_rss_mb`/output dirs correctly excluded since they don't change per-entry results).
- **Likelihood:** Medium — any `--resume` spanning a strata upgrade.
- **Confidence:** High — directly observed; no version component in the hash.
- **Recommended next action:** Fold `CACHE_FORMAT_VERSION` (or the crate version) into `options_fingerprint` so format/analysis changes invalidate stored results.
- **Status:** Resolved same-day — `CACHE_FORMAT_VERSION` folded into `options_fingerprint`

## Summary

**Overall assessment:**
The batch is sound. The maybe-null may-lattice is monotone (in-sets are unions of predecessor outs; per-block transfer removes defined vars then unions fixed nullish defs, so `out` is monotone in `in` — termination guaranteed on the finite powerset lattice), correctly partitions against `null-analysis` via the recomputed must-env exclusion, and mirrors `null_analysis`'s dedup/call-context conventions. Corpus per-entry result writes are atomic-ish (write-then-rename pattern per the implementation), the RSS guard sits correctly at the loop top before each entry, and skipped entries can never be resumed (`status != "ok"`). Findings pagination preserves the sorted-key ordering contract.

**Key themes:**
- Resume/reuse correctness depends on revision+options identity; version identity is the missing third leg (AUDIT-CORPUS-002) and unpinned revisions are the missing content leg (AUDIT-CORPUS-001).
- Both findings are low-severity staleness gaps, not correctness defects in produced metrics.

**Positive observations:**
- `maybe_null_envs` fixpoint is monotone and terminating; unreachable blocks are excluded from reporting via shared `null_cfg_shape` reachability.
- Must/may analyses are kept disjoint by construction (`!must_env.contains` guard) rather than by convention.
- `--resume` CLI enforces `--results-dir`; `skipped_run` writes an empty fingerprint so skipped entries are never mistaken for reusable.
- `ConstValue::Undefined` is threaded through eval/lattice sites consistently (`is_nullish`, `!undefined → true`, interval `Top`).

**Areas of concern:**
- Staleness semantics of `--resume` for floating/path entries and cross-version reuse (both recorded above).

## Recommendations

**Immediate actions (high priority):**
- None.

**Short-term actions (medium priority):**
- [ ] Fold a format/version component into `options_fingerprint` (AUDIT-CORPUS-002) — next corpus-touching increment.
- [ ] Extend the `resume` doc comment to cover floating `repo` revisions (AUDIT-CORPUS-001); optionally compare `resolved_revision` where a checkout exists.

**Long-term actions (low priority):**
- [ ] Exercise `--max-rss-mb` and `--resume` against a real corpus manifest once memory permits.

**Process improvements:**
- [ ] None — cadence audit satisfied.

## Follow-up

**Who is responsible for follow-up?**
Next work session selecting corpus items.

**When should this audit be repeated?**
At the next 3–5-item cadence trigger.

**How will findings be tracked?**
`docs/audits/findings-index.md` (AUDIT-CORPUS-001, AUDIT-CORPUS-002).
