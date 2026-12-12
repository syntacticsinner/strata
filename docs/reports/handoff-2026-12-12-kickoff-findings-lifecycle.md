# Handoff — Kickoff work session (large): findings/diagnostics lifecycle + explanation surfaces

**Date:** 2026-12-12
**Session type/effort:** work / large (autonomous kickoff loop)
**Resume point:** Round 3 complete and merged. Next kickoff selects the
Round 4 batch — do not re-survey; the queue below is current.

## What shipped this session

### Round 1 (merged, PR #297 → `9089b9d`) — X5 remainder + X3 remainder + X7 first slice

- `core::ingest`: `parse_ruff_json` (`ruff check --output-format=json`)
  and `parse_eslint_json` (`eslint -f json`, camelCase serde renames for
  `ruleId`/`endLine`/`endColumn`), plus `IngestSpec`/`ingest_spec`
  per-tool table (producer + `Likely` certainty for linters, `Certain`
  rustc; `ParseResult` alias). `strata ingest` accepts
  rustc/ruff/eslint.
- `strata findings --compare <db>`: two-live-store finding-multiset
  diff (`new`/`resolved`/`unchanged`, nonzero exit on new).
- `core::oracles` + `strata oracles <db> [--store] [--json]`:
  store-internal consistency checks (`entity_file_anchor`,
  `call_edge_file_anchor`, `build_edge_endpoint`) → `strata-oracles`
  diagnostics. Decision `docs/decisions/model-consistency-oracles.md`.

### Round 2 (merged, PR #298 → `c48d22a`) — X6 first slice + X7 remainder

- `FactStore::query_by_type_with_variants` pairs facts with stored
  canonical variant strings.
- `core::findings::variant_diff`/`VariantDiff`/`ConditionalFinding`;
  `strata findings --variant-diff` reports shared vs
  configuration-conditional findings (informational, mutually exclusive
  with record/baseline/compare/sarif). Decision
  `docs/decisions/variant-differential-findings.md`.
- `strata oracles --root <dir>` enables `file_exists` oracle over
  `file`/`semantic_entity`/`diagnostic`-referenced paths.

### Round 3 (merged, PR #299 → `79c4317`) — X27/X35/X29 first slices

- `Fact::provenance()` accessor (all variants).
- `strata explain <db> [--type/--function/--subject]` — finding
  provenance/derivation envelopes (`cli::explain::run`).
- `strata explain-debt <db>` — per-family provenance-field coverage
  (`core::explain::provenance_debt`/`FamilyDebt`/`DEBT_FIELDS`).
- `strata clusters <db>` — taint root-cause clusters by
  `(function, def_id)` (`core::findings::taint_source_clusters`).
- Decision `docs/decisions/finding-explanation-surfaces.md`.

## Verification

`cargo build --workspace --all-targets`, `cargo test --workspace`,
`cargo clippy --workspace --all-targets -- -D warnings`,
`cargo fmt --all -- --check` green locally each round and in CI
(PRs #297–#299). New tests: ingest parsers (ruff/eslint), findings
compare/variant-diff, oracle fs check, explain/explain-debt/clusters.

## Completed vs remaining

Capability catalog progress this session: X3, X4, X5, X6, X7, X27,
X29, X35 all Implemented (first slices where noted). Remaining queue:

- **X2** project-level dead-code/orphan detection — still needs the
  entry-point model decision record before implementation.
- **X7 remainder**: spec-satisfiability checks (`dependency_version`
  spec sanity per ecosystem).
- **X6 remainder**: per-variant scheduler runs (enumerate satisfiable
  variants, re-run analyses); count-sensitive differentials.
- **X27 remainder**: `derived_from` resolution — no producer populates
  links yet; populate in composed analyses (oracles → checked facts is
  the natural first producer).
- **X29 remainder**: union-find clustering across shared sources;
  non-taint families.
- **X30** coverage maps as facts (`CoverageGap` per scope) — diagnostics
  model decision dependency.
- **X34** PR/CI integration — `--compare` covers store-vs-store; `--base
  <git-ref>` automation remains.
- **X39** inter-analyzer disagreement corpus (Speculative) — X5
  ingestion landed; agreement report comparing Strata findings vs
  ingested `diagnostic` facts.
- **AUDIT-DF-001** (open, theoretical): `return_summary` name-keyed
  shadowing over-claim — revisit for soundness-sensitive consumers.
- Older: F2 remainder (ambiguous), D2 remainder (large), D6
  remainder (maybe-null, Rust `Option`, enum-state X12).
- Keystone complex items X8–X26 mostly Speculative/Proposed with
  hard deps (X9 error-flow CFG edges, X10 loop induction, X11
  maybe-null lattice are the Proposed Depth items).

## Where to look

- `core/src/findings.rs` — FindingKey/variant_diff/taint_source_clusters
- `core/src/oracles.rs`, `cli/src/oracles.rs` — consistency oracles
- `core/src/explain.rs`, `cli/src/explain.rs`, `cli/src/clusters.rs`
- `core/src/ingest.rs`, `cli/src/ingest.rs` — external ingestion
- `cli/src/findings.rs` — list/record/baseline/compare/sarif/variant-diff
- `docs/planning/capability-extensions.md` — item statuses
- Decisions: `model-consistency-oracles.md`,
  `variant-differential-findings.md`, `finding-explanation-surfaces.md`

## Cadence notes

- Decision records produced: `model-consistency-oracles.md`,
  `variant-differential-findings.md`, `finding-explanation-surfaces.md`
  (all Accepted, indexed).
- Audit trigger: capability-catalog items are not roadmap Phase-2 items;
  same judgment as prior session — 3–5-item audit trigger not met by
  catalog slices alone. Revisit at session boundary if owed.
- No blockers; no user input required.
