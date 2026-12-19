# Planning reconciliation — 2026-12-19 (post-#408)

`plan` session (medium effort, no focus). Scope: fact-check planning,
status, architecture, and decision docs against code reality after the
2026-12-19 work-session wave (PRs #392–#398, #401–#403, #408, #412).

## Verified against code

- `core::dataflow::ANALYSES` — 26 entries (`core/src/dataflow.rs`)
- `SEMANTIC_SCHEMA_VERSION` = 7, `CACHE_FORMAT_VERSION` = "13"
  (`core/src/semantic_model.rs`, `core/src/cache.rs`)
- `Fact` enum — 46 variants incl. `SymbolAttribute`, `SymbolVisibility`,
  `Reference`, `Comment` (`core/src/fact_store.rs`)
- CLI dispatch — ~50 top-level commands (77 `Some("...")` arms minus
  file-extension aliases and sub-dispatch arms)
- All eight frontends populate `"<lang>.parse_error"` extensions
- `references-and-external-symbols.md` decision vs landed
  `Fact::Reference { kind, text, file_path, row, col }`

## Changed (PR #413, docs-only)

- `docs/repository-map.md` — added ~17 missing CLI subcommand entries
  (`api`, `dead-code`, `workarounds`, `test-impact`, `dossier`,
  `impact`, `bundle`, `disagree`, `eval`, `ingest`, `oracles`,
  `explain`/`explain-debt`, `clusters`, `findings`, `build-model`,
  `tsconfig`, `corpus mutate`) + `src/api.rs` module entry; updated
  `entities`/`deadcode`/`testimpact` entries for new fact families and
  the direct-marker distinction; three Last-updated entries
- `docs/project-status.md` — feature-list fixes (C/C++ suppression
  forms, direct test markers vs `cfg(...)` gates,
  `symbol_attribute`/`symbol_visibility`/`comment` fact families) +
  log entries for #402, #403, #408
- `docs/planning/capability-extensions.md` — X18 row: `cfg_attr`
  recognition + `{...}` array form landed; X19 status: `--variant-diff`
- `docs/planning/integration-contracts.md` — `~20` → 26 analyses
- `docs/planning/near-term-phase-2.md`,
  `docs/development/implementation-roadmap.md` — `~35` → `~50` commands
- `docs/architecture/payload-catalog.md` — the "unversioned `--json`"
  section predated the 2G `strata-result/1` envelope: retitled to
  `data` payload shapes, catalog table gained `strata-result/1`,
  `strata-error/1`, `strata-diagnostics/1`,
  `strata-findings-baseline/1`, `strata-bundle/1`; `SEMANTIC_SCHEMA_VERSION`
  2 → 7; "five frontends" → eight
- `docs/architecture/analysis-engines.md` — "twenty-two analyses" →
  twenty-six (added induction-bounds, induction-exit, trip-count,
  error-path)
- `docs/decisions/references-and-external-symbols.md` — added Landed
  slices section: occurrence-level `reference` facts landed
  2026-12-12; `container`/`resolution`/`target`/`candidates`/`external`
  remain proposed; noted the `container` field is the specified
  mechanism for the deferred X16 test-impact join

## Defect candidate found (hand to `work` session)

**`dataflow_evidence` undercounts finding families.**
`cli::concepts::load_dataflow_evidence` fetches
`DATAFLOW_FINDING_FAMILIES` (6 entries incl. `null_use`) via the index
projection, then skips `null_use` in the `matches!` filter — verified
the skip predates the projection refactor (`git show 691e1a7^`), so
`null_use` has *never* contributed counts despite
`docs/decisions/null-analysis.md` stating it was added to the family
list for `dataflow_evidence`, and `docs/architecture/concepts.md`
documenting `null_use` (v4) as counted. `none_use`, `err_use`, and
`uninitialized_use` — all actionable finding families per
`core::findings` — are absent from `DATAFLOW_FINDING_FAMILIES`
entirely. Fix is small (extend the family list + `matches!` arms; all
four families carry a `function` field) but is a code change, so it is
recorded here rather than patched in a plan session.

## Decision candidates reviewed

- **X16 `reference`-fact joins** — resolved without a new record: the
  existing Proposed `references-and-external-symbols.md` already
  specifies `container` (enclosing `function:` entity id); `Symbol::range`
  exists on all eight frontends so innermost-range attribution at
  extraction is feasible. Remaining work is implementation, not design.
- **`api --variant-diff` `"{}"` bucket** — dismissed: `"{}"` denotes
  variant-agnostic/untagged rows, consistent with `--variant "{}"`
  filter semantics and documented in `cli/src/api.rs`; agnostic facts
  genuinely apply to all variants, so grouping them as shared is
  correct. No decision needed.

## Recommended next work

1. `work` session: fix `dataflow_evidence` family coverage
   (`null_use`/`none_use`/`err_use`/`uninitialized_use`) + regression
   test; optionally audit whether `DATAFLOW_FINDING_FAMILIES` should
   include the informational-vs-finding boundary explicitly.
2. `work` session: X16 `reference`-fact `container` attribution slice
   (design already specified in the references decision).
3. `research` session: open backlog questions (X21 solver choice, X17
   churn metric validation) per `docs/planning/research-backlog.md`.

## Remaining drift (unchecked / out of scope)

- `docs/architecture/concepts.md` `dataflow_evidence` row still lists
  `null_use` as counted — left as-is pending the code fix above (the
  doc matches intent; the code does not).
- `docs/architecture/payload-catalog.md` `data` shapes list is
  representative, not exhaustive — newer commands (`api`, `dossier`,
  `impact`, `test-impact`, `workarounds`, `clusters`, `disagree`,
  `findings`, `oracles`, `dead-code`, `eval`) not enumerated.
