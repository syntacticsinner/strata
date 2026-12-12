# Handoff — Night Work Session: F2 Data-Flow Evidence Predicates + JS `new` CallRecord

**Session type:** autonomous `work` kickoff, **effort `night`**, no focus.
**Date:** 2026-12-12. **Status:** complete — stop on context budget after two committed rounds.

## Task Summary

Continue Phase 2 roadmap work per `docs/development/agent-kickoff-prompt.md`: select roadmap
increments, implement, verify, commit, PR at round boundaries, repeat until a stop condition.

**What you accomplished:**

- **Round 1 — roadmap 2F/F2: data-flow evidence predicates (predicate vocabulary v4).**
  Concept definitions can now match entities by data-flow finding families via a new
  `dataflow_evidence` TOML op and `Predicate::DataflowEvidence`. Evidence is loaded from the
  fact store (`--db`) into `EntityProfile.dataflow` per-family counts, variant-aware through
  `query_by_type_for_configuration`. Verified end-to-end (`strata dataflow` →
  `concepts --definitions` classifies a function `match` via `strata analyze --with-dataflow`).
  Committed `fdce6b3`, PR **#268** (`feature/f2-dataflow-evidence`).
- **Round 2 — JS/TS `new_expression` CallRecord (known gap from prior handoff).**
  `new F(...)` now records a `CallRecord` (constructor callee, no receiver, `method=false`)
  so constructor call sites feed taint `call_context` sinks and call-site evidence.
  `rhs_is_call` deliberately stays `false` so interprocedural summaries never seed a `new`
  result from a plain function's return constant. Committed `85aacee`, PR **#267**
  (`fix/js-new-expression-call-record`).

**Status:** Complete for this session's budget. Both PRs open; CI pending at handoff time.

## What You Inspected

- `core/src/concepts.rs`, `core/src/concept_file.rs` — `EntityProfile`, `Predicate` enum,
  `PREDICATE_VOCABULARY_VERSION` (now 4), TOML op parsing
- `cli/src/concepts.rs` — `DataflowEvidence` loader, `build_profiles`,
  `classify_repository`, `query_repository` signatures (all gained `&DataflowEvidence`)
- `cli/src/main.rs`, `cli/src/analyze.rs`, `cli/src/corpus.rs`, `cli/src/diff.rs` — call-site
  wiring; `--db` supplies evidence, absent DB → empty evidence
- `frontends/src/js/cfg.rs` — `collect_calls`/`call_record`, added `new_record`;
  `is_bare_call` doc updated (new stays non-bare by design)
- `docs/architecture/concepts.md`, `docs/planning/near-term-phase-2.md`,
  `docs/project-status.md` — predicate catalog v4 row, landed note, status update

## Verification Performed

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` — clean
- `cargo test --workspace` — all green, including new tests
  `concepts::tests::dataflow_evidence_flows_from_fact_store_to_profiles` and
  `js::cfg::tests::new_expression_records_call_record`
- Manual end-to-end: scratch project, `strata dataflow --db`, then
  `strata concepts --definitions` + `strata analyze --with-dataflow` produced `match`

## What Remains — Next Batch to Select

Roadmap candidates (roughly priority order):

- **F2 remainder:** definition-level scope/config conditioning; concept discovery.
  Note "scope conditioning" is ambiguous — `variant_contains` already covers per-entity
  variant gating; clarify intended semantics before implementing (see
  `docs/planning/near-term-phase-2.md` F2 missing list).
- **D2 remainder:** result source ranges; unsupported-construct diagnostics (8 CFG
  lowerings — large); scoped variable identity (the "big one", unblocks AUDIT-DF-001).
- **D6.4:** null/optional-value reasoning (needs frontend `DefValue` null marking).
- **2E remainder:** normalized entity table; finer invalidation scopes; materialized
  graph projections.
- **2G remainder:** persistent/streaming protocol; watch/incremental mode;
  per-command payload normalization inside `strata-result/1`.
- **F3 remainder:** version-gated semantic checks.
- **2H corpus:** real corpus runs need network/clone access — permission-gated, defer
  unless authorized.

**Cadence status:** change-level audit not yet triggered (≈2 items since
`docs/audits/2026-12-12-orchestration-slices-batch-audit.md`; trigger is every 3–5 items).
Run `/audit` or the audit skill once the next batch lands ~3 items.

## Where to Look

- Roadmap detail: `docs/planning/near-term-phase-2.md` (landed notes + missing lists)
- Prior handoff (context for F2/D2 state):
  `docs/reports/handoff-2026-12-12-d2-f2-vocabulary-df006.md`
- Open findings: `docs/audits/findings-index.md` (AUDIT-DF-001 blocked on scoped identity)
- Session procedure: `docs/development/agent-session-types.md`,
  `agent-kickoff-prompt.md`, `agent-cadence.md`

## Uncertainty

- Whether `new_expression` CallRecords change interprocedural summary resolution counts
  on real JS/TS corpora (constructors rarely resolve to `function` graphs; tests green).
- F2 "scope/config conditioning" semantics unconfirmed — flagged above.
- PRs #267/#268 CI status unknown at handoff time; check `gh pr checks` on resume.
