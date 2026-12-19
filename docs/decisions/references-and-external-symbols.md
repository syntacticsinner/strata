# Decision: Reference and external-symbol fact representation

**Status:** Proposed
**Date:** 2026-12-09

## Context and forces

The semantic contract (`integration-contracts.md` §5, items 3–4, 7–8) calls
for declaration/reference distinction with resolved, candidate, and
unresolved states, plus explicit external symbols — referenced entities not
defined in the indexed project. Current state:

- `SemanticFile::references()` derives a per-file `Reference { kind, text,
  range }` view from `calls` + `imports`, but it is derived on demand and
  never persisted.
- `CallEdge` carries `callee: Option<EntityKey-id>` plus `candidates`
  (same-name entity hints, cap 8) persisted as `call_candidate` facts.
- `EntityKey` is file-scoped and snapshot-local; it cannot name an entity
  defined outside the indexed tree.
- Contract §1 requires: preserve unresolved/candidate identities explicitly,
  keep local/generated/external entities on separate identity rules, and
  never invent a target.

Without a persisted reference layer, queries like "what references this
symbol" or "which externals does this file depend on" require reparsing,
and external dependencies (stdlib, crates.io, npm packages) are invisible —
a real gap for the ecosystem model (contract §7, research note on
supply-chain modeling).

## Decision (proposed)

### 1. `reference` fact family

Persist references as facts alongside (not inside) `SemanticFile`:

```
fact_type: "reference"
payload:
  kind:            "call" | "import"            # ReferenceKind, extensible
  file:            <repo-relative path>
  range:           {start_row, start_col, end_row, end_col}
  text:            <referent as written>
  container:       <EntityKey id of enclosing function, for calls>
  resolution:      "resolved" | "candidate" | "external" | "unresolved"
  target:          <EntityKey canonical id>     # when resolved
  candidates:      [<EntityKey canonical id>]   # when candidate (cap 8)
  external:        <external symbol id>         # when external
  certainty:       via Provenance (Likely for syntax-directed)
```

Rules:

- `resolved` requires a project-graph resolution (existing call-graph or
  import-resolution machinery); never inferred from name alone.
- `candidate` carries `candidates` populated by the same name-match
  heuristic as `CallEdge::candidates`; candidates are hints, never
  resolutions.
- `unresolved` records the occurrence with no target — the honest "unknown"
  state required by evidence-first.
- References are replace-on-rerun per file, like `semantic_entity`/`symbol`
  facts.

### 2. External symbol identity

External symbols get a distinct identity form outside `EntityKey`:

```
external:<language>:<qualifier>
```

- `language` is the producing frontend's language tag (lowercase, matching
  `strata scan` language names).
- `qualifier` is the referent's best-known qualified name as written or
  resolved one level (e.g. `std::fs::read`, `react`, `os.path.join`). It is
  *not* guaranteed unique across package versions; package/version
  disambiguation is the dependency model's job (contract §7), not the
  reference layer's.
- External symbols are recorded only when the referent is well-formed;
  dynamic/unanalyzable referents stay `unresolved`.
- `EntityKey` remains file-scoped; `external:` ids never appear in
  `call_edge.callee` (edges to externals stay unresolved with an
  `external` hint if useful — decide at implementation time whether
  `call_edge` gains an `external` field or external references live only
  in `reference` facts; preference: `reference` facts only, keeping
  `call_edge` purely intra-project).

### 3. Relationship to existing facts

- `call_edge` facts stay the intra-project call graph; `reference` facts
  are the occurrence-level, cross-boundary view. `call_candidate` facts
  remain edge-level hints; `reference.candidates` duplicates that
  information at occurrence granularity — acceptable redundancy since both
  are derived from the same `attach_unresolved_candidates` pass.
- `strata entities --db` is the natural producer (it already extracts
  `SemanticFile`s and stores `semantic_entity`/`symbol`/`import` facts);
  call-graph producers may additionally enrich call references with
  resolutions.

## Alternatives considered

### Alternative 1: Extend `EntityKey` with an external flag

**Pros:** one identity type everywhere.
**Cons:** `EntityKey`'s canonical string and file/path invariants assume a
repo file; externals have no file, no snapshot-local qualifier guarantees,
and mixing them invites accidental merges with local symbols. Contract §1
explicitly requires separate identity rules.

### Alternative 2: Persist only resolved references; drop unresolved

**Pros:** smaller fact volume.
**Cons:** violates evidence-first ("unknown is a result") and makes coverage
questions ("did we miss a call target?") unanswerable without reparsing.

### Alternative 3: Wait for compiler-backed producers before modeling references

**Pros:** higher fidelity later.
**Cons:** the declaration/reference distinction is needed by search, diff,
concepts, and future LSP *now*; retrofitting a fact family across six
frontends is exactly the migration debt the contracts exist to prevent.

## Consequences and trade-offs

### Positive consequences

- "What references X" and "what externals does this file use" become
  queryable without reparsing.
- External dependencies become first-class evidence for the ecosystem model
  and supply-chain work.
- Unresolved occurrences become measurable coverage signal for the corpus
  program.

### Negative consequences

- Fact volume grows (one row per call/import occurrence); mitigated by
  replace-on-rerun scoping and the existing `function`/`name` index
  patterns.
- `external:` qualifiers are best-effort strings; consumers must not treat
  them as resolved package identities.

### Trade-offs

- Occurrence-level duplication between `call_edge`/`call_candidate` and
  `reference` facts is accepted for query ergonomics; a later projection
  could unify them.

## Evidence or research links

- `docs/research/code-intelligence-interchange-schemas.md` — SCIP
  `external_symbols` and declaration/reference distinction.
- `docs/research/historical-entity-identity.md` — identity confidence
  model.
- `docs/research/ecosystem-dependency-and-supply-chain-modeling.md` —
  external dependency evidence needs.
- `core/src/semantic_model.rs` (`Reference`, `references()`),
  `frontends/src/callgraph.rs` (`CallEdge::candidates`).

## Assumptions and conditions

### Assumptions

- `SemanticFile::references()` is sufficient as the occurrence source for
  all six frontends (it already covers calls + imports).
- Name-match candidates remain acceptable as `Possible`-certainty hints.

### Conditions for revisiting

- Compiler-backed producers supply typed resolution that makes
  `candidate`/`external` states richer (then `external:` gains package
  identity fields).
- Fact volume on corpus projects proves prohibitive (then occurrence-level
  facts may move behind a projection).
- `call_edge` needs external targets for graph queries (then the
  `call_edge.external` option is revisited).

## Related decisions

- [`entity-identity.md`](entity-identity.md)
- [`canonical-semantic-model.md`](canonical-semantic-model.md)
- [`evidence-first.md`](evidence-first.md)
- [`provenance-evidence-envelope.md`](provenance-evidence-envelope.md)

## Evidence basis

Based on inspection of `core/src/semantic_model.rs`,
`frontends/src/callgraph.rs`, `core/src/entity.rs`, and fact-store call-edge
handling on 2026-12-09. This record proposes a fact-family design;
nothing here was implemented at that date (see Landed slices).

## Landed slices

- **2026-12-12 — occurrence-level `reference` facts (first slice).**
  `Fact::Reference { kind, text, file_path, row, col }` persists the
  occurrence view (`SemanticFile::references()` over `calls` + `imports`)
  via `strata entities --db`, replace-on-rerun per file, `text` indexed
  under the `name` column. `kind`/`file`/`range`/`text` match §1; the
  `container`, `resolution`, `target`, `candidates`, and `external`
  fields remain unimplemented — references today record occurrences,
  not links.
- **2026-12-19 — X16 consumer note.** `core::testimpact`'s deferred
  `reference`-fact join needs caller attribution: the §1 `container`
  field (enclosing `function:` entity id) is the specified mechanism.
  `Symbol::range` exists on all eight frontends, so innermost-range
  attribution at extraction time is feasible; store-time position joins
  are the alternative. Resolution-state enrichment (`resolved`/
  `candidate`/`external`) remains project-layer work per §3.

## Last updated

2026-12-19
