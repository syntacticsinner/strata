# Decision: Plugin payload catalog, trust taxonomy enforcement, and plugin-fact provenance

**Status:** Proposed
**Date:** 2026-12-09

## Context and forces

Plugin protocol v1 exists (`core::plugin`): one-shot JSON requests over
stdio, `plugin.toml` manifests with per-command `JsonSchema`s, timeout +
capability enforcement, and bounded output. G3/G4 have partially landed in
code: `PluginTrust` (`trusted-local`/`sandbox-required`/`remote-untrusted`)
is declared in manifests and non-`trusted-local` plugins are refused at run
time; `PluginContext` already carries `project_root`, `entity`, `variant`,
`analysis_profile`, `supported_payloads`, and `trust_level`;
`SUPPORTED_PAYLOADS` advertises `strata-entities/1`, `strata-facts/1`, and
`strata-semantic-file/1`.

What is missing is the *catalog contract*: which payloads exist, their
schemas, versioning rules, and the provenance rules for facts plugins
produce. `integration-contracts.md` §9 and roadmap 2G/G2/G4 require this
before more plugins or UI/agent consumers depend on payload shapes.

## Decision (proposed)

### 1. Payload catalog

Canonical payload names follow `strata-<domain>/<version>`; the version is
a positive integer bumped on incompatible shape changes. Additive,
serde-tolerant changes stay within a version.

| Payload | Status | Contents |
|---|---|---|
| `strata-entities/1` | implemented | entity profiles + classifications (`strata concepts --export`) |
| `strata-facts/1` | advertised | fact-store rows (export format) |
| `strata-semantic-file/1` | advertised | one `SemanticFile` (schema_version 2) |
| `strata-result/1` | implemented | `strata-result/1` envelope (`core::result::ResultEnvelope`) — the catalog's `strata-query-result/1` row realized under the envelope's own schema name; wraps every CLI `--json` payload and is advertised in `SUPPORTED_PAYLOADS` |
| `strata-diagnostics/1` | implemented (CLI) | `Diagnostic` list + coverage summary — emitted by `strata diagnostics` inside `strata-result/1`; documented in `architecture/payload-catalog.md` |
| `strata-build-model/1` | schema defined | canonical `BuildProject` fragment (per `canonical-build-model.md`) — blocked on `core::build::project`; see `architecture/payload-catalog.md` |
| `strata-change-plan/1` | deferred | evidence-typed change plans (LT direction; needs trust tier first) |

Rules:

- Payload schemas are documented independently of the transport protocol;
  protocol v1/v2 changes do not imply payload changes and vice versa.
- Every payload carries or implies its schema version; consumers must
  reject unknown major versions loudly.
- `SUPPORTED_PAYLOADS` in the host remains the negotiation source; adding a
  payload is additive.

### 2. Trust taxonomy enforcement (current + target)

- `trusted-local`: runs as a child process with the user's environment —
  process isolation and timeouts only, **not** a security boundary. Default
  for first-party/user-installed plugins.
- `sandbox-required`: refused until a capability-limited runtime exists
  (WASM/WASmtime is the research-backed candidate; see
  `research/plugin-and-build-sandboxing.md` and M7/S3).
- `remote-untrusted`: always refused; requires container/service isolation
  plus network/filesystem policy.
- Manifests must not blur these levels; UI/docs must not describe v1
  subprocess plugins as "sandboxed."

### 3. Plugin-fact provenance contract

Facts derived from plugin output must record:

- `source_kind: SourceKind::Plugin`
- `producer`: `plugin:<name>` and `producer_version`: `<manifest version>`
- `certainty`: plugin-derived facts default to `Possible` unless the
  plugin's output schema declares stronger guarantees; certainty is a
  trust-boundary reset, not propagated from inputs (contract §2 rule:
  "certainty must propagate or be explicitly reset at trust boundaries" —
  for plugins it is *reset*).
- `derived_from`: entity/fact ids the plugin consumed, when known.
- Trust level at production time (via `assumptions` entry
  `trust:<level>` until a dedicated column exists — adding a `trust`
  column is deferred to the storage decision).

Plugins must not write canonical facts directly; all plugin output enters
through declared payloads the host validates and re-tags.

**Implemented 2026-12-11:** `strata plugin run <dir> <command> --db
<facts.db>` stores a plugin's `strata-facts/1` array output via
`cli::facts::import_plugin_facts`, which applies exactly this retagging
(producer `plugin:<name>`, manifest `producer_version`,
`source_kind: plugin`, certainty reset to `possible`, `trust:<level>`
assumption appended).

### 4. Request context (already implemented, restated as contract)

`PluginContext` fields are the stable context surface: `project_root`,
`entity`, `variant`, `analysis_profile`, `supported_payloads`,
`trust_level`. New context fields are additive/optional.

## Alternatives considered

### Alternative 1: Single generic `strata-payload/1` envelope for everything

**Pros:** one schema.
**Cons:** payloads have different consumers and stability needs; a generic
envelope pushes schema validation into every plugin. Named payloads match
the existing `strata-entities/1` precedent.

### Alternative 2: Let plugins emit facts directly into the fact store

**Pros:** simpler pipeline.
**Cons:** bypasses provenance/trust tagging and schema validation —
violates contract §9 rules outright. Rejected.

### Alternative 3: WASM sandbox before defining the catalog

**Pros:** security first.
**Cons}: the catalog is transport-independent; trusted-local plugins
already exist (`echo`, `classify-report`). Defining payloads now does not
commit to any runtime; sandboxing remains gated by M7.

## Consequences and trade-offs

### Positive consequences

- Plugin authors get a stable, documented surface; the host gets validation
  points.
- Trust levels are explicit in code and manifests today; the catalog
  defines what "sandbox-required" will eventually unlock.
- Plugin-produced facts carry honest provenance from day one.

### Negative consequences

- Payload versioning is a new compatibility obligation (mitigated by the
  "additive within a version" rule and schema-version rejection).
- `trust:<level>` in `assumptions` is a stopgap string; a real column waits
  on the storage-schema decision.
- Catalog growth must stay demand-driven; `strata-change-plan/1` is
  deliberately deferred.

### Trade-offs

- Keeping v1 subprocess-only means "sandbox-required" plugins are refused,
  which is honest but limits the ecosystem until the WASM spike (M7/S3).

## Evidence or research links

- `docs/research/plugin-and-build-sandboxing.md` — trust tiers, WASM
  recommendation, build-execution isolation.
- `docs/decisions/plugin-runtime.md` — protocol v1 decision.
- `docs/planning/integration-contracts.md` §9; roadmap 2G/G2–G4;
  mid-term M7.
- `core/src/plugin.rs` — `PluginTrust`, `PluginContext`,
  `SUPPORTED_PAYLOADS`, `JsonSchema` validation.

## Assumptions and conditions

### Assumptions

- Payload shapes can be validated with the existing `JsonSchema` subset or
  serde schemas.
- Trusted-local is acceptable for first-party plugins while the WASM spike
  is pending.

### Conditions for revisiting

- The WASM sandbox spike lands → `sandbox-required` plugins become
  runnable; revisit capability imports and payload access rules.
- A consumer needs streaming/persistent plugin sessions → protocol v2
  decision (payloads unaffected).
- Plugin-produced facts need queryable trust levels → promote the
  `assumptions` stopgap to a column.

## Related decisions

- [`plugin-runtime.md`](plugin-runtime.md)
- [`provenance-evidence-envelope.md`](provenance-evidence-envelope.md)
- [`canonical-build-model.md`](canonical-build-model.md)

## Evidence basis

Based on inspection of `core/src/plugin.rs` (manifest, trust enum, context,
payload advertisement, schema validation) and the plugin examples on
2026-12-09. The catalog table proposes payloads beyond the three advertised
today; the §3 plugin-fact provenance write path is implemented
(`plugin run --db` + `cli::facts::import_plugin_facts`, 2026-12-11).

## Last updated

2026-12-11
