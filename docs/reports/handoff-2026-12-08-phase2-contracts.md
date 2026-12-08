# Handoff: Phase 2 contract/schema hardening session (2026-12-08)

Autonomous session continuing the Phase 2 roadmap from
[`../planning/near-term-phase-2.md`](../planning/near-term-phase-2.md).

## What was done

### Phase 2A — contract/schema hardening (PR #120, merged)

- **A1 entity identity:** new `core::entity` module — `EntityKey`/`EntityKind`
  serialize to canonical snapshot-local ids (`file:path`,
  `module:path`, `function:path::Container::name`, `class:...`,
  `#disambiguator` for collisions). Call-graph `entity_id`s in all five
  frontend project modules, `cli::concepts` classification ids, and
  `cli::diff` symbol ids migrated to canonical form.
  `FactStore::callers_of`/`callees_of` accept bare entity suffixes as
  queries (suffix match) while stored ids are canonical.
  Decision recorded: [`../decisions/entity-identity.md`](../decisions/entity-identity.md)
  (snapshot-local keys now; durable UIDs later as confidence-scored
  historical matches).
- **A2 provenance/evidence envelope:** `Provenance` gained
  `source_kind`, `revision`, `certainty` (`Certainty` enum),
  `producer_version` (auto-stamped with the strata crate version at
  insert), and `derived_from`. SQLite columns added via migration;
  certainty set at producers (Certain: version detection; Likely:
  call edges, classifications, analysis facts). The `evidence-first`
  decision remains **Proposed** — promotion to Accepted was left open.
- **A3 fact schema versioning:** `FACT_SCHEMA_VERSION` on
  `ExportedFact`; export/import round-trips all envelope fields;
  pre-envelope databases migrate with unspecified fields.
- **A4 (partial):** `SEMANTIC_SCHEMA_VERSION` + `schema_version` field
  on `SemanticFile` (serde-defaulted; legacy payloads read as 0).

### Phase 2E/E1 — migration registry (PR #121, merged)

`FactStore::init_schema` ad-hoc `ALTER TABLE` steps replaced by an
ordered `MIGRATIONS` registry tracked via `PRAGMA user_version`.
Databases predating version tracking (user_version 0) re-run all steps;
each step is idempotent. New columns folded into baseline
`CREATE TABLE`.

### Phase 2F/F6 — configured concept paths (PR #122)

`strata.toml` `[concepts] paths = [...]` declares project-local concept
definition dirs/files (relative to config dir); `strata concepts` and
`strata query` merge them with `--definitions`. Project-only like
`[scan]`; global configs warn. Docs updated in
`docs/architecture/concepts.md`, `project-status.md`,
`repository-map.md`.

## What remains / next candidates

- **A4 remainder:** `SemanticFile` extension payloads, symbol
  container/qualified-name fields, declaration-vs-reference roles,
  unresolved-reference candidates, structured diagnostics — required
  before new language frontends.
- **2B** build-model canonicalization (`BuildProject` model,
  `compile_commands.json` importer).
- **2D** analysis orchestration: D3 expression-use recording, D4
  interprocedural summaries, D6.1 unused variable/parameter detection
  (recommended first new analysis).
- **2E remainder:** E2 entity/symbol facts, E3 diagnostics facts, E4
  FTS5 search, E5 graph projections.
- **2F remainder:** F1 module/class entities, F2 predicate vocabulary
  catalog, F3 per-concept tests, F4 relationships, F5 human
  confirmation, F7 diff participation.
- **2G:** G1 structured JSON CLI output, G2 payload catalog versioning.

## Verification

`cargo build --workspace --all-targets`, `cargo test --workspace`,
`cargo clippy --workspace --all-targets -- -D warnings`,
`cargo fmt --all -- --check` — all green on each PR; CI passed.

## Where to look

- `core/src/entity.rs` — canonical entity identity + tests
- `core/src/fact_store.rs` — `Provenance` envelope, `MIGRATIONS`,
  `FACT_SCHEMA_VERSION`, `SourceKind`/`Certainty`
- `core/src/semantic_model.rs` — `SEMANTIC_SCHEMA_VERSION`
- `core/src/config.rs` — `[concepts] paths` parsing/resolution
- `cli/src/main.rs` — `concepts`/`query` config-path wiring
- `docs/planning/near-term-phase-2.md` — full Phase 2 item list
