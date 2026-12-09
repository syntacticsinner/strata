# Decision: Adopt the implemented provenance/evidence envelope as the fact contract

**Status:** Proposed
**Date:** 2026-12-09

## Context and forces

`core::fact_store::Provenance` now carries the evidence-envelope fields from
`docs/planning/integration-contracts.md` §2: `source`, `source_kind`
(`SourceKind`), `producer` + `producer_version`, `configuration`, `variant`,
`assumptions`, `certainty` (`Certainty`), `revision`, `derived_from`,
`created_at`, and a per-row `schema_version` (`FACT_SCHEMA_VERSION`). All
fields are additive/optional, old databases read back with defaults, and
export/import preserves them losslessly.

An audit of producers on 2026-12-09 shows uneven adoption:

- `certainty` is set by `strata calls` (`Likely`), `strata entities`
  (`Certain`), `strata concepts` (`Likely`), `strata versions`/`deps`
  (`Certain`), and config-driven facts (`Certain`/`UserInput`); most other
  producers leave the `Unknown` default.
- `source_kind` is populated only for user-input/config facts; repository
  producers leave it `None`.
- `derived_from` is unused outside tests — no composed analysis records
  premise links yet.
- `assumptions` remain free-form strings with no shared key vocabulary.
- `revision` is unpopulated (no revision plumbing exists yet).

`integration-contracts.md` §2 requires a decision before the envelope can be
treated as stable: promote `evidence-first` to Accepted only after the schema
fields are implemented or explicitly deferred. The fields exist; what is
missing is a producer policy and a statement of what remains deferred.

## Decision (proposed)

1. **Adopt the current `Provenance` shape as the evidence contract for all
   new fact producers.** Producers must populate `certainty` and
   `source_kind` where they can justify values; leaving them at defaults is
   acceptable only for genuinely unassessed facts.

2. **Certainty policy for producers:**
   - `Certain` — directly observed declarations, syntax, or manifest data
     with no approximation.
   - `Likely` — syntax-directed approximations (name-based resolution,
     heuristic classification, CFG approximations).
   - `Possible` — speculative results such as `call_candidate` hints.
   - `Conflicting`/`NotAnalyzed`/`Failed` — reserved for analyses that
     detected contradictions, skipped scopes, or errors.
   - `Unknown` — default when certainty has not been assessed.

3. **Defer, explicitly:**
   - *Structured assumption keys* — `assumptions` stays a string list; a
     key vocabulary is deferred until a second consumer needs to query by
     assumption (per `no-universal-ir`, keep language/analysis specifics in
     extensions).
   - *Certainty propagation machinery* — composing analyses should record
     `derived_from` links now, but automatic min-certainty propagation is
     deferred to the analysis-scheduler work (contract §11).
   - *`revision` plumbing* — populated once a revision/snapshot identity
     exists (history work, contract §15).

4. **Promotion criteria for `evidence-first`:** once this record is accepted
   and producers populate `certainty`/`source_kind`/`derived_from`
   consistently, `evidence-first` may be promoted Proposed → Accepted with
   the deferred items recorded in its "Conditions for revisiting."

## Alternatives considered

### Alternative 1: Keep the envelope minimal (source/producer/config/assumptions only)

**Pros:** less code, fewer fields to keep honest.
**Cons:** certainty/derivation are exactly what distinguishes Strata from a
text search index; retrofitting them later means migrating every fact family.

### Alternative 2: Adopt the full contract §2 list immediately (structured assumptions, propagation, revision)

**Pros:** complete contract in one step.
**Cons:** no consumer needs structured assumption keys yet; propagation
requires the scheduler that does not exist; revision has no source of truth.
Premature schema without producers is how migration debt starts.

## Consequences and trade-offs

### Positive consequences

- New producers have a documented certainty vocabulary instead of guessing.
- `derived_from` is available now so composed analyses never have to backfill
  premise links.
- The `evidence-first` promotion path is explicit rather than open-ended.

### Negative consequences

- `Certainty`/`SourceKind` vocabularies become semi-public; changes need
  serde-tolerant parsing (already handled: unknown values degrade to
  `Unknown`/`Other`).
- Producers that never set certainty keep emitting `Unknown`, which is
  honest but uninformative — acceptable until the diagnostics/coverage work
  (contract §12) makes gaps visible.

### Trade-offs

- Certainty is a coarse 7-value category, not a probability — deliberate;
  probabilities without calibration evidence would be false precision.

## Evidence or research links

- [`evidence-first.md`](evidence-first.md) — the Proposed decision this
  operationalizes.
- `core/src/fact_store.rs` — `Provenance`, `Certainty`, `SourceKind`,
  `FACT_SCHEMA_VERSION`, migration registry.
- `docs/planning/integration-contracts.md` §2 — the contract being adopted.
- `docs/planning/research-backlog.md` — the backlog question this answers.

## Assumptions and conditions

### Assumptions

- SQLite column storage for envelope fields is sufficient at current scale.
- Producers can honestly assign certainty categories without new analysis
  machinery.

### Conditions for revisiting

- A consumer needs to query facts by structured assumption keys.
- The scheduler needs certainty propagation for composed analyses.
- A revision/snapshot identity exists and `revision` should be populated.
- Certainty categories prove insufficient (e.g., need numeric confidence).

## Related decisions

- [`evidence-first.md`](evidence-first.md)
- [`no-universal-ir.md`](no-universal-ir.md)
- [`variant-dimension.md`](variant-dimension.md)

## Evidence basis

Based on inspection of `core/src/fact_store.rs` and producer call sites in
`cli/src/` and `core/src/concepts.rs` on 2026-12-09, plus the integration
contracts and research backlog. This record proposes adopting an already
implemented envelope; it does not claim the deferred machinery exists.

## Last updated

2026-12-09
