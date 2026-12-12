# Decision: Model Consistency Oracles — `strata oracles` (Capability X7)

**Status:** Accepted
**Date:** 2026-12-12

## Context and forces

Capability catalog X7 (`docs/planning/capability-extensions.md`) calls
for *model consistency oracles*: cheap, high-precision checks that the
stored fact model is internally consistent — "facts that contradict:
symbol declared but file missing, import resolves nowhere, build target
references absent source, `dependency_version` spec unsatisfiable".
The catalog flags no hard dependency: pure fact-store queries.

Constraints:

- Oracles must be store-internal for the first slice — no filesystem
  access, no reparsing — so they run on any fact store including
  exported/imported ones.
- Findings are about the *model*, not the analyzed program; they must
  be distinguishable from analysis findings by producer.
- The diagnostics vocabulary is additive-only
  (`docs/decisions/diagnostics-model.md`); oracle output reuses
  `DiagnosticKind::AnalysisFinding` — oracles are an analysis over the
  store — rather than adding a kind.
- Certainty policy follows `provenance-evidence-envelope.md`: oracle
  results are derived interpretations of stored facts, not direct
  observations → `Likely`.

## Decision

`core::oracles::run_oracles` runs three checks over a `FactStore` and
returns `Diagnostic`s; `strata oracles <facts.db> [--store] [--json]`
lists them (dry-run default) or persists them as `diagnostic` facts:

- **`entity_file_anchor`:** `symbol`/`import`/`reference` facts whose
  `file_path` has no `file:` `semantic_entity` anchor → facts for a
  file the entities pass never covered (partial run or stale store).
  One diagnostic per file listing the fact families involved.
- **`call_edge_file_anchor`:** `call_edge` caller/callee entity ids
  (parsed via `EntityKey::parse`) whose file component has no
  `semantic_entity` anchor → call-graph endpoints pointing at files
  entities never saw. One diagnostic per file with an endpoint count.
- **`build_edge_endpoint`:** `build_edge` endpoints carrying canonical
  `build-target:`/`build-command:`/`build-unit:` ids that match no
  `canonical_target`/`build_command`/`build_unit` fact id → dangling
  build-graph references. Path-like endpoints (generated artifacts,
  sources) are not id-checked. Diagnostics attribute to the project's
  manifest via `build_project` facts (falling back to the project id).

All oracle diagnostics: `kind = AnalysisFinding`, `severity =
Warning`, `producer = strata-oracles`, file-level position `(0,0)`.
`--store` persists them with `Certainty::Likely`, assumption
`"derived from stored-fact consistency checks"`, and
`delete_for_source("strata-oracles", <canonical db path>)`
replace-on-rerun — rerunning replaces prior oracle output without
touching other producers' facts. Stored oracle diagnostics flow through
`strata diagnostics`, `strata findings --sarif`, and baselines
exemptly (diagnostics are not finding families).

## Alternatives considered

- **New `DiagnosticKind::ModelInconsistency` variant:** rejected for
  the first slice — `AnalysisFinding` already covers "a finding
  produced by an analysis engine", the producer tag distinguishes
  oracles, and adding a kind is a vocabulary commitment better made
  when a second consumer needs the distinction.
- **Filesystem-existence checks** (target sources/outputs, diagnostic
  file paths, import resolution): the first slice is store-internal;
  the `file_exists` check landed same-day behind `strata oracles
  --root <dir>` — `file`/`semantic_entity`/`diagnostic`-referenced
  paths that do not exist under the root emit warnings. Build-target
  source/output path checks and import-resolution checks remain
  deferred.
- **Entity-id leaf matching** (call-edge endpoint ↔ `symbol` id):
  rejected — disambiguated `symbol` ids (`#<row>` suffixes on duplicate
  names) and call-edge ids legitimately differ; file-level anchoring
  captures the actionable inconsistency without false positives.
- **`dependency_version` spec-unsatisfiability check:** deferred —
  needs spec-kind semantics per ecosystem; recorded as a follow-up.
- **Running oracles inside `strata analyze`:** deferred — a separate
  command keeps oracle output opt-in and avoids surprising analyze
  consumers; an `analyze` pass can compose it later via the pass
  registry.

## Consequences

- Stale/partial stores become self-diagnosing: run `entities` without
  `calls`, or ingest facts from different runs, and `strata oracles`
  surfaces exactly which files/endpoints lack anchors.
- Oracle output participates in the diagnostics pipeline (SARIF,
  `strata diagnostics`) for free.
- X39 (inter-analyzer disagreement) and future coverage maps get a
  precedent for store-derived diagnostics with `Likely` certainty.
- New checks are additive functions over the same fact queries; the
  oracle vocabulary can grow (import-resolution, spec sanity,
  filesystem existence under `--root`) without schema changes.

## Limitations

- File-level anchoring only; per-entity resolution gaps are not
  detected (see alternatives).
- Anchoring assumes `strata entities` (or `analyze`) ran over the same
  scope: a store with `call_edge`/`symbol` facts but no
  `semantic_entity` anchors (e.g. call-graph-only runs) reports those
  facts as unanchored — expected, since anchors are the coverage
  signal; run `strata entities --db` to resolve.
- `build_edge` endpoint checking covers only the three canonical id
  prefixes; package/artifact/path endpoints are unchecked.
- `file_exists` (opt-in via `--root`) covers `file`/
  `semantic_entity`/`diagnostic`-referenced paths only; build-target
  sources/outputs and import targets are unchecked, and stores moved
  without `--root` produce no filesystem signal.
- Oracles do not deduplicate against each other — the same underlying
  gap can surface as both an `entity_file_anchor` and a
  `call_edge_file_anchor` diagnostic (different fact families, both
  true).
