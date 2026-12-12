# Handoff — Kickoff Work Session: Null Analysis + Keyset Cursors

## Task Summary

**What was the task?**
Autonomous `/kickoff` session — type `work`, effort `large`, no focus. Per
`docs/development/agent-session-types.md` → `agent-kickoff-prompt.md`: select
roadmap batches round-by-round until a stop condition.

**What did you accomplish?**
- Housekeeping: merged open PRs #267 (JS `new_expression` CallRecord), #268
  (F2 data-flow evidence predicates, vocabulary v4), #269 (night handoff),
  and #275 (agent-docs context continuity); synced `main`.
- **Round 1 — 2D/D6 item 4 first slice (landed, PR #278):** `null_analysis`,
  the fifteenth data-flow analysis. `ConstValue::Null` records
  `None`/`null`/`undefined`/`nil`/`null_literal`/`null`/`nullptr` literals in
  `Definition.value` across all eight CFG lowerings; a forward must-analysis
  reports uses of variables null on every reaching path as `null_use` facts
  with taint-style `call_context`. `Null` is falsy for `branch_pruning`,
  `!null` folds under constant propagation, `Top` under interval analysis.
- **Round 2 — 2G/G1 remainder (landed, PR #279):** keyset cursor pagination
  for `strata search`, `strata reach`, and `strata reach --build` —
  `sk:<rank>:<id>` / `rk:<depth>:<entity>` opaque `page.cursor` tokens stable
  under inserts; `--cursor` still accepts legacy integer offsets.

**Status:**
- [x] Complete (two rounds landed and merged; stopped at a clean round
  boundary with durable state — see Resume State)

## What You Inspected

**Files examined:**
- `core/src/dataflow.rs` — `ConstValue`, `DefValue`, `ANALYSES`, eval paths
  (`eval_binop`, `guard_is_false`, interval transfer, `const_transfer`),
  `taint_analysis` as the template for `null_analysis`
- `core/src/fact_store.rs` — `Fact` enum + JSON (de)serialization arms,
  `search_page`/`reachable_page`/`reachable_build_page` offset pagination
- `core/src/passes.rs` — `PASSES` registry (`dataflow_pass` helper)
- `core/src/profiles.rs` — profile→analysis mapping (non-editor profiles
  derive from `ANALYSES` automatically)
- `cli/src/dataflow.rs` — per-analysis dispatch arms (taint/interval pattern)
- `cli/src/concepts.rs` — `DATAFLOW_FINDING_FAMILIES`
- `cli/src/main.rs` — `reach`/`search` arg parsing and `strata-result/1` arms
- `frontends/src/{python,js,go,java,c}/cfg.rs` — `rhs_value` literal arms
  (ts/cpp share js/c lowering — no separate edits needed)
- Tree-sitter `node-types.json` in `~/.cargo/registry` — confirmed null
  literal node kinds per grammar
- `docs/reports/handoff-2026-12-12-night-f2-dataflow-evidence-js-new-call.md`
  — candidate queue and cadence status

**Documentation read:**
- `docs/development/agent-session-types.md`, `agent-kickoff-prompt.md`,
  `agent-cadence.md` — session procedure
- `docs/planning/near-term-phase-2.md` — D6 item list, 2E/2G missing lists
- `docs/development/implementation-roadmap.md` — 2.2 analysis bullets
- `docs/architecture/{analysis-engines,concepts,representations,storage-and-query}.md`

**Areas investigated:**
- `feature/cfg-call-uses` branch (commit `8dee4c3`, `CallUse` in CFG
  statements) — **superseded**: main's `Statement.calls: Vec<CallRecord>`
  already provides callee + args + receiver + pos across all eight lowerings,
  strictly richer than `CallUse { callee, pos, args }`. Recommend deleting
  the branch (`git branch -D feature/cfg-call-uses`) — still the user's call.
- Concurrent workstream detected mid-session: uncommitted foreign changes to
  `docs/architecture/{analysis-engines,overview}.md`,
  `docs/planning/near-term-phase-2.md`, plus untracked
  `docs/architecture/detection-capabilities.md`,
  `docs/reports/defect-detection-survey-2026-12-12.md`, and
  `docs/reports/capability-extension-brainstorm-2026-12-12.md` (the last
  appeared during the session — another agent/process is actively writing
  docs in this repo). Left uncommitted and untouched.

## What You Changed

**Files created:**
- (this handoff) `docs/reports/handoff-2026-12-12-kickoff-null-analysis-keyset-cursors.md`

**Files modified (Round 1, PR #278 — `feat(dataflow): definitely-null analysis over CFG (2D/D6 item 4)`):**
- `core/src/dataflow.rs` — `ConstValue::Null`, Display/`!`/`guard_is_false`/
  interval arms, `NullUse`, `null_transfer_def`/`null_apply_defs`,
  `null_analysis`, `"null-analysis"` in `ANALYSES`, 8 unit tests
- `core/src/fact_store.rs` — `Fact::NullUse` + `"null_use"` serialize/parse
  arms + roundtrip test
- `core/src/passes.rs` — `dataflow.null-analysis` pass entry
- `core/src/concepts.rs` — `null_use` in `DataflowEvidence` doc list
- `cli/src/dataflow.rs` — `"null-analysis"` dispatch arm + import
- `cli/src/concepts.rs` — `null_use` in `DATAFLOW_FINDING_FAMILIES`
- `frontends/src/{python,js,go,java,c}/cfg.rs` — null literal `rhs_value` arms
  + one test each
- Docs: `analysis-engines.md`, `concepts.md`, `representations.md`,
  `implementation-roadmap.md`, `near-term-phase-2.md`, `project-status.md`

**Files modified (Round 2, PR #279 — `feat(store): keyset cursor pagination for search/reach (2G/G1)`):**
- `core/src/fact_store.rs` — `SearchCursor`/`ReachCursor` types,
  `search_keyset_page`/`search_keyset_rows`, `reachable_keyset_page`,
  `reachable_build_keyset_page`, 3 tests
- `cli/src/main.rs` — `sk:`/`rk:` cursor token parse/emit for `search` and
  `reach` (incl. `--build`); legacy integer `--cursor` still routes to the
  offset `*_page` variants; usage text `[--cursor CURSOR]`
- Docs: `near-term-phase-2.md` (missing-list item marked landed),
  `mid-term-phase-3-4.md`, `repository-map.md` (command ref + analysis list +
  changelog), `project-status.md`, `implementation-roadmap.md`

**Dependencies added:** none.

**Configuration changes:** none.

## Resume State

**Current position:**
- Active task/increment: none — Round 2 merged; session at a clean boundary
- Exact next action: select the next roadmap batch per the candidate queue
  below (priority order from the prior handoff, updated)
- Todo/done state:
  - [x] Housekeeping (PRs #267–269, #275 merged; main synced)
  - [x] Round 1: null_analysis (2D/D6 item 4) — PR #278 merged
  - [x] Round 2: keyset cursors search/reach (2G/G1 remainder) — PR #279 merged
  - [ ] Round 3+: next batch — candidates below
  - [x] Handoff written (this file)

**Durable state already written:**
- [x] Roadmap/status docs updated through Round 2 (roadmap changelog entries,
  project-status bullets, near-term landed notes, repository-map)
- [x] Session notes/handoff updated (this file)
- [x] Deferrals/blockers recorded (below)

**Compression safety:**
- [x] Current task is checkpointed at a verifiable boundary (both PRs merged,
  working tree contains only foreign uncommitted docs)
- [x] No in-progress task is expected to span context compression
- [x] Next agent should reread the prior handoff's candidate queue +
  `docs/planning/near-term-phase-2.md` missing lists before continuing

## What Remains

**Unfinished work — next batch candidates (roughly priority order):**
- **F2 remainder:** definition-level scope/config conditioning (ambiguous —
  `variant_contains` may already cover it; clarify before implementing);
  concept discovery.
- **D2 remainder:** result source ranges; unsupported-construct diagnostics
  (8 CFG lowerings — large); scoped variable identity ("the big one",
  unblocks AUDIT-DF-001).
- **D6 remainder:** item 5 resource/effect summaries (I/O, allocation, locks,
  state changes); item 6 bounded symbolic execution. Null analysis maybe-null
  tracking and Rust `Option`/`None` are documented out-of-scope follow-ups.
- **2E remainder:** normalized entity table; finer invalidation scopes beyond
  file/producer; materialized graph projections; corpus-scale search
  benchmarks.
- **2G remainder:** persistent/streaming protocol; watch/incremental mode;
  per-command payload normalization inside `strata-result/1`; remaining
  payload catalog entries (`strata-build-model/1`, deferred
  `strata-change-plan/1`).
- **F3 remainder:** version-gated semantic checks.
- **2H corpus:** real corpus runs need network/clone access — permission-gated,
  defer unless authorized.
- **`feature/cfg-call-uses` branch:** superseded by `CallRecord` on main —
  recommend `git branch -D feature/cfg-call-uses` (user decision pending).

**Known issues:**
- Concurrent doc workstream in the working tree (see What You Inspected) —
  do not sweep those files into unrelated commits; they appear to be another
  agent's/user's WIP on a defect-detection survey.

**Technical debt:**
- `docs/repository-map.md` `dataflow` usage line was stale (missing
  `interprocedural-summaries`); fixed opportunistically in Round 2 — other
  command-reference lines may have similar drift.
- `reachable_*_page` offset variants retained for back-compat; could be
  deprecated once consumers migrate to `rk:`/`sk:` cursors.

**Follow-up tasks:**
- [ ] Cadence: change-level audit — ~2 roadmap items landed since the
  2026-12-12 F2-evidence batch audit (`docs/audits/2026-12-12-f2-evidence-js-new-batch-audit.md`);
  trigger is every 3–5 items, so the next landed item likely trips it.

## Where to Look

**For the next person working on this:**
- Start here: `docs/reports/handoff-2026-12-12-night-f2-dataflow-evidence-js-new-call.md`
  (candidate queue) + this file's Resume State
- Key files: `core/src/dataflow.rs` (`null_analysis`, `ANALYSES`),
  `core/src/fact_store.rs` (`Fact::NullUse`, `*_keyset_page`),
  `cli/src/dataflow.rs` (dispatch arms), `cli/src/main.rs` (cursor parsing)
- Key functions: `null_analysis`, `null_transfer_def`, `search_keyset_rows`,
  `reachable_keyset_page`, `reachable_build_keyset_page`
- Related decisions: `docs/decisions/taint-analysis.md`,
  `docs/decisions/structured-query-results.md`,
  `docs/decisions/analysis-orchestration.md`

**For understanding the context:**
- Background: `docs/development/agent-session-types.md`,
  `agent-kickoff-prompt.md`, `agent-cadence.md`
- Architecture: `docs/architecture/analysis-engines.md`,
  `docs/architecture/storage-and-query.md`
- Prior work: PRs #278, #279; handoffs `handoff-2026-12-12-night-f2-dataflow-evidence-js-new-call.md`,
  `handoff-2026-12-12-d2-f2-vocabulary-df006.md`

## Verification Performed

**Tests run:**
```bash
cargo build --workspace --all-targets   # PASS (both rounds)
cargo test --workspace                  # PASS — incl. 8 null_analysis unit tests,
                                        # null_use roundtrip, 5 frontend literal tests,
                                        # 3 keyset pagination tests
cargo clippy --workspace --all-targets -- -D warnings   # PASS
cargo fmt --all -- --check              # PASS
```

**Manual checks:**
- [x] `strata dataflow file.py --analysis null-analysis` — reports
  `use 'y' at … is definitely null` + `call context: consume`; join correctly
  suppresses maybe-null uses
- [x] `strata passes` lists `dataflow.null-analysis` (`outputs=null_use`)
- [x] `strata reach --limit 2 --json` emits `rk:` cursor; follow-up page
  returns disjoint rows; `--cursor 2` legacy offset still works
- [x] `strata search --limit 2 --json` emits `sk:` cursor; page 2 disjoint

## What You Learned

**Surprises or discoveries:**
- `git add -A` swept a concurrent workstream's uncommitted doc changes into
  the Round-2 commit — caught it via `git diff HEAD~1` review and split the
  commit (soft reset, `git show HEAD:<path>` restore, re-apply own edits,
  restore foreign changes from `/tmp` backups). The foreign work is back in
  the working tree uncommitted.
- SQLite rejects `WHERE` after `GROUP BY` — keyset predicates on grouped CTE
  results need a wrapping subquery (`SELECT … FROM (GROUP BY …) WHERE …`).
- FTS5 `rank` cannot appear in `WHERE` — must be exposed via subquery alias.
- `feature/cfg-call-uses` is fully superseded by `CallRecord`; safe to delete.

**Things that didn't work:**
- First `null_analysis` result-pass used a closure capturing `seen` — borrow
  error E0521; mirrored `taint_analysis`'s inline dedup instead.
- `?` operator unavailable in `main() -> ExitCode`; kept the `Result` +
  `match` pattern.

**Process improvements:**
- Always `git status` + inspect `git diff` file list before `git add -A` in
  repos with concurrent agents.

## Uncertainty

**What you couldn't verify:**
- Whether the concurrent doc workstream is finished — its files remain
  uncommitted; another session may still be writing.
- `null-analysis`/`keyset` behavior under `strata analyze --with-dataflow`
  profile gating beyond compile-time registration (profiles derive from
  `ANALYSES`, so `cli`/`ci`/`corpus`/`deep` include it; `editor` does not —
  intentional but worth a second look).

**Assumptions made:**
- JS `undefined` and C `NULL` macro semantics: `undefined` recorded as
  `ConstValue::Null` (falsy, correct); `NULL` stays an identifier (macro,
  unmodeled) — documented in code comments and PR body.
- Cursor token formats (`sk:`/`rk:`) are internal CLI contract, not
  `strata-result/1` schema — schema version unchanged.

**Open questions:**
- Should `editor` profile include `null-analysis`? Currently excluded with
  the other non-fast analyses.
- Does the user want `feature/cfg-call-uses` deleted?

## Risks

**Risks introduced:**
- Keyset `search` relies on FTS5 `rank` determinism across queries — true for
  a fixed index state; a reindex could shift ranks mid-pagination (same
  caveat class as offset cursors, narrower window). Low likelihood, low impact.
- `ConstValue::Null` is falsy for `guard_is_false` — correct for all recorded
  languages but assumes no language treats its null literal as truthy.

**Existing risks this affects:**
- AUDIT-DF-001 (scoped variable identity) — unchanged, still open; null
  analysis inherits name-only variable identity limitations.

## Documentation Updates

**Documentation created:**
- This handoff.

**Documentation updated:**
- `docs/development/implementation-roadmap.md` — 2.2 null-analysis bullet,
  analysis counts 14→15, `null_use` fact list, two changelog entries
- `docs/planning/near-term-phase-2.md` — D6 item 4 marked done; 2G missing
  item marked landed
- `docs/project-status.md` — dataflow bullet extended; structured-output
  bullet updated for keyset cursors; changelog entries
- `docs/repository-map.md` — command reference (`--cursor CURSOR`, analysis
  list), changelog entry
- `docs/planning/mid-term-phase-3-4.md` — cursor status line
- `docs/architecture/analysis-engines.md`, `concepts.md`,
  `representations.md` — analysis inventory/counts/family lists

**Documentation that needs updating:**
- `docs/decisions/` — no decision record written for null-analysis or
  keyset cursors; prior analyses each got one (`taint-analysis.md`,
  `interval-analysis.md`). Consider recording the definitely-null
  must-analysis choice and the keyset-cursor token contract.

## Commits

**Commit messages:**
```
2524f08 - feat(dataflow): definitely-null analysis over CFG (2D/D6 item 4) (#278)
08681fe - feat(store): keyset cursor pagination for search/reach (2G/G1) (#279)
```
(Handoff commit follows on `docs/kickoff-handoff-null-keyset` → PR)

**Branch:**
`main` (both feature branches merged and deleted)
