# Decision: External-Finding Ingestion — rustc JSON First Slice (Capability X5)

**Status:** Accepted
**Date:** 2026-12-12

## Context and forces

Capability catalog X5 (`docs/planning/capability-extensions.md`) calls
for ingesting external-tool diagnostics (rustc JSON / ruff / eslint) as
`diagnostic` facts so they flow through `strata diagnostics`,
`strata findings`, and SARIF export. The catalog flags two risks:
the diagnostics model and the certainty-mapping policy.

Constraints:

- External output must normalize into the existing `Diagnostic`
  struct — no new fact family for the first slice.
- Certainty semantics (`docs/decisions/provenance-evidence-envelope.md`):
  `Certain` = directly observed; `Likely` = documented approximation.
  A compiler diagnostic is a direct observation *of that tool's
  output*, but Strata did not produce it — the trust-boundary question
  plugin facts resolved by resetting to `Possible`.
- Replace-on-rerun is the store convention (`delete_for_source` per
  producer+source); ingestion needs an equivalent scope.
- rustc JSON is JSONL with rich spans; `children` carry
  labels/notes/suggestions that have no `Diagnostic` field today.

## Decision

`core::ingest::parse_rustc_json` normalizes `rustc
--error-format=json` output (one JSON object per line) into
`Diagnostic`s; `strata ingest rustc <file> [--db <facts.db>] [--json]`
stores them as `diagnostic` facts:

- **Mapping:** top-level messages only (`children` ignored);
  location = primary span else first span; spanless messages skipped
  and counted; `level` error/warning/other → Error/Warning/Info;
  kind = `AnalysisFinding`; producer = `rustc`.
- **Positions:** rustc 1-based → `Diagnostic` 0-based. rustc columns
  are 1-based *characters* while `Diagnostic.col` is 0-based *bytes* —
  identical for ASCII, documented drift on multibyte lines.
- **Certainty:** `Certain` — rustc diagnostics are direct observations
  by the authoritative compiler for the analyzed revision. The
  certainty-mapping policy is therefore **per-tool authority**, not a
  blanket trust-boundary reset: compiler-grade tools → `Certain`,
  heuristic linters → `Likely` (when added). Assumption
  `"imported from rustc --error-format=json output"` records provenance.
- **Replacement scope:** `delete_for_source("rustc", <canonical input
  path>)` before insert — rerunning the same capture replaces its
  facts; captures from different files coexist. `provenance.source` is
  the canonicalized input JSON path (self-documenting, stable across
  cwd moves of the analyzed repo).
- **Without `--db`** the command prints the parsed diagnostics as
  text — a dry-run/preview mode matching `dataflow`'s optional `--db`.

## Alternatives considered

- **New `external_diagnostic` fact family**: rejected — duplicates the
  diagnostics schema for zero query benefit; `diagnostic` facts already
  carry everything SARIF/`strata diagnostics` need.
- **`Possible` certainty for all external tools** (plugin-style trust
  boundary): rejected for rustc — compiler output is authoritative,
  and `Certain` is defined as "directly observed". Linters will map to
  `Likely` when their ingestion lands.
- **Emitting `children` as separate diagnostics**: deferred —
  `Diagnostic` has no parent/label relation; notes would flood results.
  Revisit with diagnostics v2 `related`/`evidence` fields.
- **`strata import`-style bulk format**: rejected — tool-native formats
  are the point of X5; per-tool parsers normalize at the boundary.

## Consequences

- `cargo build --message-format=json` / `rustc
  --error-format=json` output ingests in one command and immediately
  appears in `strata diagnostics`, `strata findings` (diagnostics are
  not finding families, so they don't gate baselines — SARIF includes
  them), and `--sarif` export.
- X39 (inter-analyzer disagreement) can diff `producer`-tagged
  diagnostics across Strata and external tools.
- Adding ruff/eslint later = one parser module + a `certainty_for`
  table entry; the command surface doesn't change.

## Limitations

- rustc `children` (labels, notes, suggestions, spans of related
  code) are dropped.
- Column units differ (chars vs bytes) on non-ASCII lines.
- No dedup against Strata's own diagnostics — the same issue may be
  reported by both `dataflow.*` and `rustc`; X39 territory.
- Only rustc JSONL is supported; `-Z` unstable formats, JSON arrays,
  and human-readable rustc output are rejected.
- `diagnostic.file` paths are kept as rustc emitted them (often
  relative to the rustc invocation cwd) — not relativized to the fact
  store root.
