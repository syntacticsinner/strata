# Release and versioning policy evidence for Strata's public surfaces

## Question

What release/versioning policy should Strata's public payloads, schemas,
and plugins follow before external consumers depend on them?

## Context

The backlog row is Open: "Needed before external consumers depend on
Strata." Strata already versions several axes independently —
`strata-<name>/<version>` payload schemas
([`../architecture/payload-catalog.md`](../architecture/payload-catalog.md)),
`SEMANTIC_SCHEMA_VERSION`, `FACT_SCHEMA_VERSION` + per-fact
`schema_version` column + `PRAGMA user_version` migrations,
`PREDICATE_VOCABULARY_VERSION`, `MANIFEST_VERSION`, plugin protocol v1,
and `CACHE_FORMAT_VERSION`. What is missing is a stated *policy*: what
bumps a version, what compatibility external consumers can rely on, and
how plugin manifests/versions relate. This note gathers the external
precedents.

## Sources

### SARIF (OASIS standard)
- Type: Official specification
- URLs:
  - https://docs.oasis-open.org/sarif/sarif/sarif-v2.1.0.html
  - https://docs.oasis-open.org/sarif/sarif/v2.2/sarif-v2.2.md (CSd01, 2026-10-09)
- Date accessed: 2026-12-19
- Key findings:
  - Every `sarifLog` carries a `version` string property naming the spec
    version the file conforms to — version lives **inside the payload**,
    not just the transport.
  - The prose specification and the JSON schema are versioned as
    separate artifacts (e.g. `sarif-schema-2.1.0.json`); consumers
    validate against a pinned schema URI.
  - SARIF 2.2 is in committee-spec-draft — the format evolves on a
    standards-track cadence independent of any tool release.

### SCIP (Sourcegraph code-index format)
- Type: Official design document
- URL: https://github.com/scip-code/scip/blob/main/docs/DESIGN.md
- Date accessed: 2026-12-19
- Key findings:
  - SCIP is explicitly a **transmission** format, not a storage format —
    producers emit it, consumers ingest it; Strata's payload catalog
    plays the same role.
  - Protobuf TLV encoding chosen partly because "rules for maintaining
    forward and backward compatibility are easily understood" — field
    numbers give additive evolution for free, matching Strata's
    serde-default additive-field convention.
  - String IDs over hashed/binary IDs for cross-language equality —
    same choice Strata made for entity ids and `strata-<name>/<version>`
    schema strings.

### LSP (Microsoft specification)
- Type: Official specification
- URL: https://microsoft.github.io/language-server-protocol/specifications/lsp/3.19/specification/
- Date accessed: 2026-12-19 (spec at 3.19; prior notes cite 3.17/3.18 lineage)
- Key findings:
  - Spec versions are date/feature-based (`3.17`, `3.18`, `3.19`),
    independent of any implementation's release cycle.
  - Capability negotiation at `initialize` lets a client and server
    agree on a feature subset — the direct analogue of Strata's
    `PluginContext.supported_payloads` and manifest-declared command
    specs.
  - Mandatory vs optional methods are explicitly partitioned; optional
    features arrive via `client/registerCapability` — a model for
    gating experimental Strata surfaces.

### Strata's existing versioning surface (project observation)
- `strata-<name>/<int>` payload names; catalog rule: bump on incompatible
  shape, additive serde-tolerant fields stay within a version, consumers
  reject unknown majors.
- `FACT_SCHEMA_VERSION` (=1) + per-fact `schema_version` column +
  `PRAGMA user_version` migration registry.
- `SEMANTIC_SCHEMA_VERSION` (=7), `PREDICATE_VOCABULARY_VERSION` (=4),
  `MANIFEST_VERSION`, `CACHE_FORMAT_VERSION` (=13), plugin protocol v1.
- release-plz derives crate semver from conventional commits.

## Conclusion

The external precedents converge on the policy Strata has already
half-stated; the gap is writing it down as a rule set:

1. **Version inside the payload.** Every public document already carries
   or implies its schema version (`schema` strings, `schema_version`
   columns). Keep the SARIF rule: the version travels with the data,
   not just the release notes.
2. **Independent version axes, never coupled.** Payload schema versions,
   fact-store schema, semantic-model version, predicate vocabulary,
   plugin protocol, and crate semver are separate axes — a patch release
   may bump any subset. This matches SARIF (spec vs JSON-schema
   artifacts) and LSP (spec version vs server implementation).
3. **Breaking-change rule (already the catalog rule, now general):**
   bump the major/int version only on incompatible shape; additive
   optional fields and new enum variants-with-defaults stay within a
   version. Consumers must reject unknown majors loudly (catalog rule —
   extend to all public surfaces).
4. **Compatibility window:** producers should read-tolerate the
   previous major for one release cycle where cheap (serde defaults make
   this nearly free for additive fields); deprecations get a documented
   window, not silent removal. No external precedent demands more.
5. **Plugins:** manifest `version` is producer provenance
   (`producer_version`), semver-recommended but not enforced;
   protocol/payload compatibility is negotiated via
   `supported_payloads` + command specs (the LSP capability-negotiation
   analogue). Signed plugins remain **Deferred** — no ecosystem demand
   yet; revisit when community plugins exist.
6. **Release mechanics:** release-plz + conventional commits already
   give crate semver; the policy to record is that *crate semver does
   not imply payload compatibility* — payload versions move only on
   shape breaks, documented in the payload catalog's changelog notes.

## Caveats and limitations

- SARIF/SCIP/LSP are all *interop* formats with external consumers;
  Strata's payloads currently have no external consumers, so the policy
  is preparatory — the cost of getting it slightly wrong now is low,
  which argues for documenting the existing de-facto rules rather than
  inventing stricter ones.
- No precedent mandates a specific deprecation window; "one release
  cycle" is a Strata-chosen convention.
- WASI/component-model versioning (from the plugin-runtime note) is a
  separate axis if WASM plugins land — pin at spike time.

## Assumptions

- External consumers are anticipated (agents, LSP/UI, plugins, CI) but
  none exist yet — policy is written ahead of demand per the backlog's
  own framing.
- The `strata-<name>/<int>` catalog convention is kept.

## Project consequence

- Backlog row "release/versioning policy" → **Answered**: the six rules
  above are the recorded conclusion; expected output is a short policy
  section (candidate: `docs/decisions/` record or a
  `docs/development/` compatibility note — a `work`/`plan` session can
  place it; no new decision record drafted here since the substance is
  already Accepted-adjacent convention).
- Signed-plugins row stays **Deferred** (ecosystem-demand gated).
- Build-script/plugin/remote-index sandboxing row → **Answered** by
  [`plugin-and-build-sandboxing.md`](plugin-and-build-sandboxing.md) +
  [`wasm-plugin-runtime-options.md`](wasm-plugin-runtime-options.md) +
  the Proposed `plugin-payload-catalog` decision.

## Date

2026-12-19

## Related decisions

- [`../decisions/structured-query-results.md`](../decisions/structured-query-results.md)
- [`../decisions/plugin-payload-catalog.md`](../decisions/plugin-payload-catalog.md) (Proposed)
- [`../decisions/release-process.md`](../decisions/release-process.md)
- [`../decisions/concept-definition-files.md`](../decisions/concept-definition-files.md)

## Related planning documents

- [`../architecture/payload-catalog.md`](../architecture/payload-catalog.md)
- [`../planning/research-backlog.md`](../planning/research-backlog.md)
