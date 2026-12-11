# Decision: Snapshot-Local Entity Keys Now, Durable UIDs Later

**Status:** Accepted
**Date:** 2026-12-06

## Context and forces

Facts, call edges, concept classifications, and CLI output all refer to
repository entities (files, functions, modules, classes). Identities must
be unambiguous enough for the languages then current (Rust, Python, Go, C,
JavaScript — the set has since grown to eight frontends including C++,
TypeScript, and Java) while leaving room for overloads, generated code,
renamed symbols, and cross-revision history.

Two options were on the table (see
[`../planning/integration-contracts.md`](../planning/integration-contracts.md)
§1 and [`../research/historical-entity-identity.md`](../research/historical-entity-identity.md)):

- **Durable entity identity:** a stable UID assigned once and carried
  across revisions.
- **Snapshot-local entity key:** a deterministic identity recomputed from
  the current tree on every analysis run.

## Decision

Use **snapshot-local canonical entity keys** (`core::entity::EntityKey`)
as the identity stored in facts, call edges, concept classifications, and
CLI output.

- Canonical string form: `file:path`, `module:path`,
  `function:path::Container::name`, with `#<disambiguator>` for
  collisions.
- Display names stay separate from identity.
- `language` is carried structurally but not part of the canonical
  string.

Durable cross-revision identity is **deferred**. When it is needed, entity
UIDs must be treated as confidence-scored historical matches with
evidence — never as guaranteed identity — because renames, moves, and
generated code make perfect matching impossible.

## Consequences

- Fact stores remain valid only for the revision they were computed
  against; re-analysis replaces rather than merges identities.
- Consumers must not persist entity keys as permanent identifiers.
- A future durable-UID layer can wrap `EntityKey` without changing fact
  producers, as long as it records match evidence in provenance.
