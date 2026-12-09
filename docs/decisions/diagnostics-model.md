# Decision: Unified diagnostics and known-unknowns model

**Status:** Proposed
**Date:** 2026-12-09

## Context and forces

`core::diagnostics::Diagnostic` exists (kind/severity/message/location/
snippet/producer) and `diagnostic` facts persist parse errors and
frontend-reported unsupported constructs. Contract §12 and backlog item
"How should diagnostics and known-unknowns be modeled?" require the wider
surface: stable rule IDs, evidence items with derivation links, certainty,
variant applicability, related entities, and a shared presentation model
for CLI/LSP/UI. The dreaming synthesis adds a coverage/unknowns dimension
(analysis backlog: "How should coverage, unknowns, freshness/decay,
calibration, and producer disagreement be represented?").

Today, "what could not be analyzed" is scattered: `DiagnosticKind::Unknown`
and `Severity::Unknown` exist but are barely produced; CFG/frontend
limitations live as static `*_ASSUMPTIONS`/`limitations` strings on pass
metadata and fact provenance rather than per-scope diagnostics; coverage
has no queryable form.

## Decision (proposed)

### 1. Diagnostic payload v2 (additive)

Extend `Diagnostic` without breaking v1 rows (serde defaults, payload
schema bump on `diagnostic` facts):

```text
Diagnostic
  kind:          DiagnosticKind (existing, extend below)
  severity:      Severity (existing)
  rule_id:       Option<String>   # stable "producer.rule" id, e.g.
                                    # "dataflow.dead-store", "c.preproc.include-next"
  message:       String            # display only, never a contract
  file/row/col/end_*: location     # existing
  snippet:       Option<String>    # display only
  producer:      String            # existing
  certainty:     Option<Certainty> # assessment of the diagnostic itself
  entity:        Option<String>    # EntityKey id of affected entity
  variant:       Option<Variant>   # config scope where it applies
  evidence:      Vec<EvidenceRef>  # NEW — see below
  related:       Vec<String>       # related entity/fact ids
  scope:         Option<DiagScope> # file | function | repository | variant
```

```text
EvidenceRef
  kind:    "fact" | "entity" | "source_range" | "assumption" | "pass"
  id:      String            # fact id, EntityKey, "pass:dataflow.liveness", ...
  detail:  Option<String>    # short structured note
```

```text
DiagScope = "file" | "function" | "repository" | "variant"
```

`DiagnosticKind` additions (additive, consumers tolerate unknown kinds):
`CoverageGap` (analysis deliberately skipped a scope), `BackendUnavailable`
(future compiler-backed producers), `Stale` (result older than inputs).

### 2. Known-unknowns as first-class output

- Every analysis pass may emit `CoverageGap`/`Unknown` diagnostics for
  scopes it skipped — pass `limitations` strings stay as *documentation*;
  per-scope gaps become *facts*.
- A `coverage` query (future `strata coverage` or `strata-result/1`
  `coverage` field) aggregates: files/functions analyzed vs. skipped vs.
  failed, by producer, variant, and kind. This is the machine-readable
  substrate the dreaming-synthesis coverage/calibration direction needs —
  designed here so it does not require re-instrumentation later.
- `Certainty::NotAnalyzed`/`Failed` on facts and `Severity::Unknown` +
  `CoverageGap` diagnostics are two views of the same state; the mapping
  rule is: facts carry certainty, diagnostics carry the *explanation*.

### 3. Presentation contract

- CLI: diagnostics render as text today; under `strata-result/1` they are
  structured items with `rule_id`/`evidence` — text remains a renderer.
- LSP (future): `Diagnostic` maps to LSP diagnostics with `code = rule_id`
  and `source = producer`; `strata/explain` resolves `evidence` chains.
- UI/plugins: consume `diagnostic` facts and `strata-diagnostics/1`
  payloads directly.
- Rule: no consumer parses `message`; `rule_id` + `evidence` are the
  contract, `message` is for humans.

### 4. Migration

- `diagnostic` fact payloads gain optional fields (serde defaults); old
  rows read back with `rule_id`/`evidence`/etc. empty.
- `SemanticFile::diagnostics` gets the same additive fields; bump
  `SEMANTIC_SCHEMA_VERSION` 2 → 3 when the shape lands.
- Producers populate `rule_id` for analysis findings immediately
  (`dataflow.<analysis>` naming already exists via pass names).

## Alternatives considered

### Alternative 1: Keep diagnostics minimal; put coverage in a separate fact family

**Pros:** simpler payload.
**Cons:** splits "what we found" from "what we couldn't analyze" — the
exact confusion evidence-first forbids; coverage queries would need to
join two families anyway.

### Alternative 2: Promote diagnostics to a fully separate store/table now

**Pros:** queryable columns for kind/severity/rule.
**Cons:** premature normalization — contract §3 says normalized columns
only when query patterns justify; `diagnostic` facts already round-trip
and the `function`/`name` indexes cover near-term lookups. Revisit at
corpus scale.

### Alternative 3: Wait for LSP to define the diagnostic contract

**Pros:** learn from a real consumer.
**Cons:** diagnostic facts already persist; LSP will map *from* this
model, and retrofitting rule IDs/evidence after producers proliferate is
migration debt.

## Consequences and trade-offs

### Positive consequences

- "What could not be analyzed" becomes a queryable, per-scope, per-variant
  answer — the coverage/unknowns substrate for Phase 3+ and the dreaming
  directions.
- Analysis findings gain stable rule IDs and evidence links, making them
  explainable and suppressible-by-rule later.
- One model serves CLI text, JSON, LSP, UI, and plugins.

### Negative consequences

- Payload growth on `diagnostic` facts and `SemanticFile` (version bump).
- Producers must be taught to emit `CoverageGap` — an inventory pass over
  all six frontends + ten analyses is required work, not just schema.
- `EvidenceRef` needs the fact-id scheme stabilized first (ties to
  `references-and-external-symbols.md` and entity-identity work).

### Trade-offs

- `rule_id` strings are a new semi-public vocabulary; additions are
  additive, renames are breaking — same discipline as `DiagnosticKind`.

## Evidence or research links

- `docs/planning/integration-contracts.md` §2, §12; roadmap 2E/E3;
  `planning/project-dreaming-synthesis.md` coverage cluster (D2/E1/E4/E6/
  P2/P6/S2 dependents).
- `docs/research/lsp-and-editor-integration.md` — LSP diagnostic mapping.
- `docs/decisions/provenance-evidence-envelope.md` — certainty vocabulary.
- `core/src/diagnostics.rs`, `core/src/fact_store.rs` (`diagnostic` facts).

## Assumptions and conditions

### Assumptions

- Fact/entity ids are stable enough to serve as `EvidenceRef.id` targets
  (EntityKey is; `derived_from` already stores similar strings).
- Coverage gaps can be enumerated per producer without a scheduler —
  each pass already knows its unsupported constructs.

### Conditions for revisiting

- Corpus scale makes `diagnostic` fact volume or query patterns justify
  normalized columns → revisit Alternative 2.
- LSP needs severity/code mappings the current fields can't express →
  additive fields, not a redesign.
- A producer needs streaming diagnostics → protocol/payload version bump.

## Related decisions

- [`provenance-evidence-envelope.md`](provenance-evidence-envelope.md)
- [`structured-query-results.md`](structured-query-results.md)
- [`plugin-payload-catalog.md`](plugin-payload-catalog.md)
- [`analysis-orchestration.md`](analysis-orchestration.md)

## Evidence basis

Based on `core/src/diagnostics.rs`, diagnostic-fact persistence paths in
`cli/src/{dataflow,entities}.rs`, and planning documents as of 2026-12-09.
The v2 fields are proposed; current `Diagnostic` has only the v1 fields.

## Last updated

2026-12-09
