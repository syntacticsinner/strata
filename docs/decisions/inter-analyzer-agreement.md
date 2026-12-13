# Decision: Positional inter-analyzer agreement (`strata disagree`)

**Status:** Accepted
**Date:** 2026-12-13

## Context and forces

Capability X39 (`docs/planning/capability-extensions.md`) asks for an
inter-analyzer disagreement report — "Strata vs. external analyzer
agreement" — now that X5 ingestion (`rustc`/`ruff`/`eslint` →
`diagnostic` facts) landed. The question the report must answer:
when Strata and an external tool both flag the same source area, do
they agree, and where does each see things the other misses?

Constraints:

- Only `diagnostic` facts participate: typed finding families
  (`dead_store`, `tainted_use`, ...) carry different granularity and
  identity schemes; folding them in is a larger semantic-matching
  problem deferred to a later slice.
- External producers are exactly the ingest tool tags
  (`ingest::RUSTC_PRODUCER`/`RUFF_PRODUCER`/`ESLINT_PRODUCER`); every
  other producer counts as Strata's side.
- Matching must be explainable: a pair either shares `(file, row)`
  or it doesn't — no fuzzy scoring in the first slice.

## Decision

- **`core::disagree::agreement`** reduces stored diagnostics to
  `DiagRef` (producer/file/row/col/kind/severity/message), splits
  them into Strata vs. external sides by producer tag, and counts
  many-to-many positional matches on `(file, row)`. Unmatched
  diagnostics are returned in full for display.
- **`strata disagree <facts.db> [--json]`** prints per-side totals,
  matched counts, and capped lists of strata-only / external-only
  diagnostics; JSON emits the `strata-result/1` envelope.
- **Agreement is positional, not semantic.** A rustc error and a
  Strata parse diagnostic on the same line count as agreeing even if
  they describe different defects; kind/severity/message are
  reported alongside so consumers can judge. Semantic matching
  (rule-id mapping, message similarity) is deferred.

## Consequences

- Disagreement signal is immediately visible: external-only rows
  are candidate false negatives for Strata's coverage; strata-only
  rows are candidate false positives or unique detections.
- Pairing with X36: planted-bug fixtures could grow ingested-tool
  outputs to measure agreement recall directly.
- `unreachable_blocks`-style typed findings remain outside the
  report until a semantic-mapping slice lands.
