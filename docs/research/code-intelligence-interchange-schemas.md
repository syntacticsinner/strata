# Code-intelligence interchange and query schemas for Strata

## Question

Should Strata align its canonical semantic model, fact store, or query layer with existing code-intelligence schemas such as SCIP, Glean/Angle, and Kythe before adding more producers and consumers?

## Context

Phase 2 planning needs stable contracts for entity identity, symbols, references, diagnostics, relationships, and queries. The repository already has a canonical `SemanticFile`, a SQLite fact store, variants, concepts, and plugin payloads, but no durable schema-versioned interchange format. Prior art research identified SCIP and Glean as important references; this note checks their concrete schemas before deciding whether Strata should adopt, adapt, or merely learn from them.

## Sources

### SCIP protocol documentation
- Type: Official protocol documentation
- URL: https://scip-code.org/docs.html
- Source schema: https://github.com/scip-code/scip/blob/main/scip.proto
- Date accessed: 2026-12-08
- Key findings:
  - SCIP indexes are document-centric: an `Index` contains `Metadata`, `Document`s, and optional `external_symbols`.
  - A `Document` has a canonical project-root-relative path, language string, occurrences, symbols, and optional text/position encoding.
  - An `Occurrence` associates a source range with a symbol, symbol roles, syntax kind, documentation overrides, and diagnostics.
  - `SymbolInformation` uses string symbols with descriptor components (`name`, `disambiguator`, `suffix`) and suffix kinds such as namespace/package, type, term, method, type parameter, parameter, meta, local, and macro.
  - `Relationship` records implementation/reference-like symbol relationships; `Diagnostic` records severity, code, message, source, and tags.
  - SCIP explicitly supports both compiler-precision and syntax-directed heuristic indexers.

### Glean documentation
- Type: Official documentation
- URLs:
  - https://glean.software/docs/schema/syntax/
  - https://glean.software/docs/angle/guide/
  - https://glean.software/docs/schema/basic/
- Date accessed: 2026-12-08
- Key findings:
  - Glean stores unique facts described by a versioned schema. Predicates have key types, optional value types, and namespaces such as `src.File`.
  - Schemas can import or revise other schemas; predicate references can point directly to other predicates, enabling nested fact relationships.
  - Angle is a Datalog-like query language with patterns, joins, derived predicates, and query statistics.
  - Glean emphasizes sharing/deduplication of facts and indexes by key prefixes; query shape affects performance.
  - Glean is designed for monorepo-scale fact collection and querying, but it is a substantial external platform rather than a small embedded library.

### Kythe documentation
- Type: Official documentation
- URLs:
  - https://kythe.io/docs/schema-overview.html
  - https://kythe.io/docs/schema/
- Date accessed: 2026-12-08
- Key findings:
  - Kythe separates anchors (source regions), semantic nodes (abstract entities), facts (named values on nodes), and edges (typed relationships).
  - Jump-to-definition is modeled with definition anchors, reference anchors, and `defines/binding`/`ref` edges.
  - Call graphs are triples of call-site anchor, caller node, and callee node.
  - The schema is deliberately extensible: new node/edge/fact kinds can be added without a central authority.
  - Kythe is indexer/build-oriented and historically depended on build instrumentation for many languages.

## Conclusion

### What Strata should borrow

1. **Separate declarations from references.**
   SCIP and Kythe both distinguish definition sites, occurrences/references, and symbol roles. Strata's `SemanticFile` currently records symbols, imports, and calls but does not yet have a first-class reference/resolved-target model. Adding references is more important than adding more symbol kinds.

2. **Use qualified, disambiguated symbol identity.**
   SCIP's descriptor model (`name`, `disambiguator`, `suffix`) and Kythe's semantic nodes both show that bare names are insufficient. Strata needs symbol paths/container namespaces and overload/local disambiguators before Java/C++/TypeScript depth.

3. **Treat diagnostics as first-class index facts.**
   SCIP occurrences can carry diagnostics; Strata needs structured diagnostics for parse errors, unsupported constructs, and analysis findings.

4. **Version schemas and namespaces.**
   Glean's predicate namespaces and schema versions validate Strata's need for fact-family schema versions. Strata should not copy Angle, but should copy the discipline: stable names, explicit versions, migrations, and queryable key shapes.

5. **Support external/unresolved symbols explicitly.**
   SCIP's `external_symbols` and Kythe's graph model both acknowledge that not every referenced entity is defined in the indexed project. Strata should represent external candidates and unresolved references rather than silently dropping them.

### What Strata should not copy wholesale

- **Do not adopt SCIP as the canonical model.** SCIP is optimized for code navigation (definitions/references/hover) and does not model Strata's variants, provenance, derivation chains, concept evidence, build variants, or multi-representation fabric.
- **Do not adopt Glean/Angle as the core store.** Glean is the closest architectural analog, but it is a heavyweight fact platform with its own schema/query ecosystem. Strata can learn from its predicate/versioning/query model while retaining SQLite and its own query layer until measurements justify more.
- **Do not adopt Kythe's build-instrumentation model as the default.** Kythe shows the value of anchors/nodes/edges, but Strata's build-model-first approach is deliberately different and should preserve source-only approximate analysis.

### Recommended project consequence

Create optional interchange boundaries rather than making external schemas canonical:

- Strata canonical schemas remain authoritative.
- A future `scip-export` adapter can project Strata entities/references into SCIP for Sourcegraph/SCIP-compatible tools.
- A future `scip-import` adapter can ingest SCIP documents as evidence-bearing reference facts, clearly marked as external provenance.
- A future Glean-inspired predicate catalog can guide fact-family naming and query design without adopting Angle syntax.
- Kythe's anchor/node/edge vocabulary should inform Strata's entity/reference/relationship contracts, especially for LSP navigation.

## Caveats and limitations

- SCIP, Glean, and Kythe are evolving projects; schema details may change.
- This note is breadth-first. A dedicated SCIP mapping study is still needed before implementing import/export.
- Glean's Angle query performance depends on schema/key design; copying predicate ideas does not imply copying its storage engine.
- Kythe's practical coverage depends heavily on indexer/build integration; Strata should not assume equivalent coverage from syntax-only frontends.
- External schemas do not solve Strata's variant, provenance, uncertainty, or concept-inference requirements.

## Assumptions

- Strata's differentiator remains the semantic fabric plus evidence-first concepts, not merely code navigation.
- Interoperability is valuable, but external schemas should be adapters unless a concrete use case proves otherwise.
- The canonical semantic model can incorporate declaration/reference/diagnostic ideas without becoming a universal IR.

## Project consequence

- Update `integration-contracts.md` entity identity and semantic-model sections with declaration/reference/diagnostic requirements.
- Add research/design work for a SCIP adapter before implementing it.
- Keep Glean/Angle as a reference for future declarative query design, not an immediate dependency.
- Treat Kythe-style anchors/nodes/edges as vocabulary for source locations, semantic entities, and typed relationships.

## Date

2026-12-08

## Related decisions

- [`../decisions/no-universal-ir.md`](../decisions/no-universal-ir.md)
- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)
- [`../decisions/canonical-semantic-model.md`](../decisions/canonical-semantic-model.md)
- [`../decisions/variant-dimension.md`](../decisions/variant-dimension.md)

## Related planning documents

- [`../planning/integration-contracts.md`](../planning/integration-contracts.md)
- [`../planning/near-term-phase-2.md`](../planning/near-term-phase-2.md)
- [`../research/prior-art-open-source-projects.md`](prior-art-open-source-projects.md)
