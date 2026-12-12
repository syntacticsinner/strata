# Decision: Finding Explanation Surfaces — `strata explain`, `strata explain-debt`, `strata clusters` (Capabilities X27/X35/X29)

**Status:** Accepted
**Date:** 2026-12-12

## Context and forces

The capability catalog's "Finding lifecycle and explanation" cluster
(`docs/planning/capability-extensions.md`) lists three Proposed/
Speculative items whose dependencies have all landed:

- **X27** `strata explain <finding>` — a derivation-tree endpoint over
  the provenance/evidence envelope (`derived_from`, certainty,
  assumptions, variant).
- **X35** finding "explanation debt" metric — count provenance fields
  per fact family to expose families that cannot be explained.
- **X29** finding clustering by root cause — group `tainted_use`
  findings by source `DefId` (taint source identity landed with the
  taint analysis).

Constraints:

- `derived_from` is populated by *no* producer today
  (`docs/decisions/provenance-evidence-envelope.md` records it as
  available-but-unused); explain must render what exists and surface
  the gap honestly rather than fabricate chains.
- Taint `def_id`s are CFG-local — unique per function only — so
  cluster identity must include the function.
- All three are read-only reports over stored facts; none gate CI.

## Decision

Three commands over the existing fact store:

- **`strata explain <db> [--type T]... [--function F] [--subject S]
  [--json]`** (`cli::explain::run`): for each matching finding fact
  (same `FindingKey` filters as `strata findings` plus `--subject`),
  prints the full provenance envelope — variant, producer(+version),
  source, certainty, configuration, source_kind, revision, assumptions,
  and `derived_from` links (or `none recorded`). Enabled by a new
  `Fact::provenance()` accessor.
- **`strata explain-debt <db> [--json]`** (`cli::explain::run_debt` over
  `core::explain::provenance_debt`): per-fact-family counts of populated
  provenance fields (`source_kind`, `revision`, `producer_version`,
  `derived_from`, `configuration`, `assumptions`, non-`Unknown`
  certainty) via `FactStore::export_facts` — covers every stored
  family, including types this build cannot deserialize.
- **`strata clusters <db> [--json]`** (`cli::clusters::run` over
  `core::findings::taint_source_clusters`): clusters `tainted_use`
  findings by `(function, def_id)` source identity; each cluster lists
  its source variable/position and member sink `FindingKey`s. A
  finding with several sources appears in each cluster.

## Alternatives considered

- **Resolving `derived_from` ids to facts:** deferred — fact rows have
  no stable public id and no producer emits links yet; explain prints
  raw link strings so the format can harden once populated.
- **Union-find clustering across shared sources:** rejected for the
  first slice — per-source clusters answer "which sinks trace to this
  input" directly; multi-source findings appear in multiple clusters,
  which is the actionable view.
- **Debt metric restricted to finding families:** rejected — the debt
  signal is precisely that *non-finding* families (build, entities)
  carry the thinnest provenance; `export_facts` covers all.
- **`strata findings --explain` flag:** rejected — explain/clusters/
  debt are distinct surfaces with distinct filters; separate commands
  keep `findings` focused on identity/diff/baseline.

## Consequences

- The explanation gap is now measurable: `explain-debt` shows which
  families lack `derived_from`/certainty/assumptions coverage, giving
  X31 calibration and future producers a baseline.
- Tainted-use findings become root-cause navigable: one unmodeled
  source (call result, parameter) maps to all sinks it may reach.
- `strata explain` is the stable endpoint future derivation producers
  populate — when `derived_from` lands, only the resolver is missing.

## Limitations

- `derived_from` is empty store-wide today; explain renders provenance
  but no derivation tree until producers populate links.
- Cluster identity is `(function, def_id)` — def ids are CFG-local;
  same-named functions in different files are distinguished by the
  function string only as recorded.
- `explain-debt` counts field *presence*, not correctness; a family
  can score 100% while links point nowhere.
