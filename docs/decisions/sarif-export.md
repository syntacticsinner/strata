# Decision: SARIF 2.1.0 Export for Findings (Capability X4 First Slice)

**Status:** Accepted
**Date:** 2026-12-12

## Context and forces

Capability catalog X4 (`docs/planning/capability-extensions.md`) calls
for SARIF export — the interchange format code-scanning UIs (GitHub
code scanning, VS Code SARIF viewers) consume. It is the natural
follow-on to X3 finding baselines: `FindingKey` already defines stable
finding identity, and SARIF's `partialFingerprints` field is designed
for exactly that kind of result correlation.

Constraints:

- SARIF consumers need locations; `FindingKey` deliberately excludes
  positions, so the emitter must work from `Fact`s, not keys.
- Position coverage is uneven: variable findings carry row/col, but
  `unreachable_block`/`dead_branch` carry only CFG indices.
- Diagnostics v2 `rule_id` (`docs/decisions/diagnostics-model.md`) is
  still **Proposed** — `Diagnostic` has no `rule_id` field yet, so a
  stable rule vocabulary must be derived from what exists.
- `message` is display-only per the diagnostics contract; `ruleId` +
  fingerprints are the machine-readable contract.

## Decision

`core::sarif::sarif_log` builds a SARIF 2.1.0 log document from
`(fact_type, Fact)` pairs; `strata findings <facts.db> --sarif`
emits it to stdout (bypassing the `strata-result/1` envelope, like
`export`/`import`):

- **Scope:** the seven X3 finding families plus `diagnostic` facts —
  parse errors and other diagnostics are part of the results surface
  SARIF consumers expect. `--type`/`--function` filters apply to
  findings; diagnostics are always included in SARIF mode.
- **`ruleId`:** the fact-type discriminator for findings
  (`dead_store`, `uninitialized_use`, ...) and
  `diagnostic.<kind>` for diagnostics — the same `producer.rule`
  direction diagnostics v2 proposes, derived from stable existing
  fields so it works before v2 lands. When v2 `rule_id` populates,
  diagnostics should prefer it.
- **`partialFingerprints["strata/finding"]`** carries the X3
  `FindingKey` rendering (`type|function|subject|qualifier`), giving
  SARIF consumers baseline-stable identity.
- **`level`:** definite `uninitialized_use` and `Severity::Error`
  diagnostics → `error`; other findings and `Severity::Warning` →
  `warning`; `Info` → `note`; `Unknown` → `none`.
- **Locations:** `artifactLocation.uri` from provenance source /
  `diagnostic.file`; `region` emitted only when the fact carries a
  position (0-based rows/cols converted to SARIF's 1-based
  `startLine`/`startColumn`). Positionless facts emit results without
  `region` — valid SARIF.
- **`tool.driver`:** name `strata`, version = CLI crate version,
  `informationUri` = the repository URL; `rules[]` lists each emitted
  `ruleId` with a generated short description.

## Alternatives considered

- **SARIF inside `strata-result/1`**: rejected — SARIF is itself a
  versioned interchange document; nesting it in the envelope adds a
  layer consumers must unwrap for zero benefit (same reasoning as
  `export` bypassing the envelope).
- **A separate `strata sarif` command**: rejected for the first slice —
  `findings` is already the "actionable results" command; `--sarif` is
  an output mode. A dedicated command can appear if SARIF needs
  options the findings flags can't express.
- **Waiting for diagnostics v2 `rule_id`**: rejected — the derived
  vocabulary is stable today and v2 can supersede it per-producer
  later without breaking the finding ruleIds.

## Consequences

- `strata findings db --sarif > results.sarif` feeds code-scanning
  pipelines directly; fingerprints align with `strata-findings-baseline/1`
  keys for cross-tool correlation.
- X5 (external-finding ingestion) and diagnostics v2 `rule_id` should
  converge on the same `producer.rule` vocabulary documented here.

## Limitations

- SARIF `kind`/`taxa`/`helpUri` metadata is minimal (generated short
  descriptions only); richer rule metadata awaits diagnostics v2.
- `fixes`/`codeFlows`/`graphs` are not emitted — Strata reports, it
  does not suggest repairs yet.
- Diagnostics are included unconditionally in SARIF mode (documented);
  there is no findings-only SARIF flag.
- `partialFingerprints` use the lossy `FindingKey` (no positions), so
  two same-key findings in one function share a fingerprint — SARIF
  consumers treat them as one result family, matching baseline
  semantics.
