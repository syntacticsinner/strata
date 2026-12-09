# Decision: Product direction — wedge sequence, write boundary, temporal-identity posture, and surfaces

**Status:** Accepted
**Date:** 2026-12-09

## Context and forces

Several high-impact planning unknowns could not be resolved by evidence
alone — they are product-direction choices. On 2026-12-09 the project
owner answered them directly. This record captures those answers so
planning documents stop carrying them as open questions. It records
*direction*, not detailed design; each area still has its own gates.

## Decision

### 1. Product wedge sequence

Strata pursues all four candidate wedges, in this priority order:

1. **Understanding/explanation** — the evidence substrate itself:
   provenance, certainty, variants, coverage/known-unknowns, concepts,
   semantic diff. This is the foundation everything else consumes.
2. **Agent-facing decision support** — structured context bundles,
   versioned tools/resources (MCP optional), repo maps, bounded graph
   queries, change-impact evidence for coding agents.
3. **Organizational/longitudinal memory** — entity matching, revision
   chains, concept evolution, drift reports.
4. **Change planning/verification** — evidence-typed change plans,
   codemod/refactoring interop, post-change verification.

Implication: contracts that serve understanding (evidence envelope,
diagnostics/coverage, entity identity, structured results) are hardened
first; agent-facing surfaces are the first *consumer* wedge after that;
memory and change directions wait for their prerequisites but are not
descoped.

### 2. Write boundary

- **Now:** read-only evidence. Strata analyzes, explains, and reports; it
  does not modify source.
- **Later:** write-capable change is in scope, entered only through
  evidence-typed change plans executed by users or other tools, and only
  after trust tiers, sandboxing, and human-approval boundaries exist
  (mid-term M7 gates). Direct modification, if ever, requires its own
  decision record.

### 3. Temporal-identity posture

- **Foundation now:** keep fact envelopes and identity schemes additive so
  durable entity identity can be added without migration debt — stable
  fact/entity ids, snapshot/revision identity fields, `derived_from`
  derivation links, and the bitemporal metadata split identified in
  `research/temporal-knowledge-graphs-and-longitudinal-software-intelligence.md`
  (source revision vs valid time vs recorded time vs inference time).
- **Later feature:** the entity matcher, `entity_match`/`entity_uid` fact
  family, and longitudinal queries are implemented after the entity-key
  schema and match contract stabilize (contract §15).

### 4. Product surfaces

All surfaces remain in scope; sequencing by usefulness:

- **CLI + structured query contracts first** — most directly useful today.
- **LSP/editor integration** — most long-term useful; built on the query
  contracts once they stabilize (Gate A in mid-term plan).
- **Graph explorer/UI** — after query projections prove out (Gate B).
- **Library** — later; the Rust crates (`strata-core`, `strata-frontends`,
  `strata-cli` lib) are already structured for embedding, so no premature
  packaging work.
- **Service/daemon** — only when a concrete consumer needs one
  (M1/Q4).

## Alternatives considered

Considered and not chosen as *primary* wedges (they remain in the
sequence): agent-facing-first, change-planning-first, memory-first. The
chosen order reflects that every later wedge consumes the understanding
substrate; building agent/change surfaces before evidence contracts
mature would produce unexplainable results.

## Consequences and trade-offs

### Positive consequences

- Planning documents can stop listing wedge/surface/write-boundary as
  open questions; sequencing decisions have a stable reference.
- "Foundation now" for temporal identity prevents the migration debt that
  `integration-contracts.md` §15 warns about.
- Read-only-now keeps the trust/security surface small while Phase 2/3
  contracts stabilize.

### Negative consequences

- "All of them, in order" is a broad ambition; each wedge still needs its
  own gates and the scope-creep risk in `risks-and-unknowns.md` remains —
  mitigated by the explicit ordering and per-wedge decision records.
- Foundation-now temporal work adds small schema obligations to every new
  fact producer (keep ids stable, populate revision where known).

### Trade-offs

- Deliberately not choosing a single wedge means no single-metric success
  definition; each phase gate (corpus baselines, query contracts,
  sandboxing) serves as the checkpoint instead.

## Evidence or research links

- `docs/planning/project-dreaming-synthesis.md` — the wedge question it
  poses.
- `docs/planning/master-plan.md` "Open questions"; `docs/risks-and-unknowns.md`
  (product wedge, read-only vs change-capable, temporal identity posture,
  analysis boundary).
- `docs/research/agent-facing-semantic-interfaces.md`,
  `automated-refactoring-and-change-planning.md`,
  `temporal-knowledge-graphs-and-longitudinal-software-intelligence.md`,
  `historical-entity-identity.md`.

## Assumptions and conditions

### Assumptions

- The priority order reflects current judgment and may be re-ordered by
  corpus evidence or user needs — this record captures today's answer,
  not a permanent constraint.
- "Foundation now" means additive-schema discipline, not building the
  matcher early.

### Conditions for revisiting

- A concrete consumer (agent tool, editor, service) forces a surface
  earlier than the sequence suggests.
- Write-capable demand arrives before M7 trust tiers → keep read-only;
  accelerate sandboxing research instead.
- Corpus evidence shows memory/change wedges blocked on understanding
  gaps → fix the substrate, don't skip ahead.

## Related decisions

- [`evidence-first.md`](evidence-first.md)
- [`entity-identity.md`](entity-identity.md)
- [`plugin-runtime.md`](plugin-runtime.md)
- [`structured-query-results.md`](structured-query-results.md)

## Evidence basis

Direct answers from the project owner on 2026-12-09, recorded verbatim in
intent: wedge priority "understanding, agent-facing, memory, change";
"read-only for now, later write-capable"; temporal identity "foundation
now, later feature"; surfaces "CLI most directly useful, editor/LSP most
long-term useful, library later."

## Last updated

2026-12-09
