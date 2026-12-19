# Payload catalog

Versioned JSON payload schemas exchanged between Strata components
(CLI `--json` output, `strata export`/`import`, plugin protocol
requests, `--export` documents). Roadmap 2G/G2.

Rules:

- Every payload has a `schema` string of the form `strata-<name>/<version>`.
- Versions bump on breaking changes; additive optional fields do not.
- Consumers must reject unknown `schema` values rather than guessing.

## Catalog

| schema | producer | consumer | status |
| --- | --- | --- | --- |
| `strata-entities/1` | `strata concepts --export` | `strata plugin run --input`, external tools | stable |
| `strata-facts/1` | `strata export <facts.db>` | `strata import <facts.db>` | stable (see note) |
| `strata-semantic-file/1` | `SemanticFile` serde (`SEMANTIC_SCHEMA_VERSION`) | `entities --cache` artifacts (`SemanticCacheEntry` adds `diagnostics`), future frontends | stable |
| `strata-result/1` | every CLI `--json` command (`core::result::ResultEnvelope`) | scripts, agents | stable (G1) |
| `strata-error/1` | CLI `--json` failures (`cli_error`, stderr) | scripts, agents | stable (G1) |
| `strata-diagnostics/1` | `strata diagnostics <facts.db>` | scripts, agents, plugins | stable (see body) |
| `strata-findings-baseline/1` | `strata findings --record` | `strata findings --baseline`/`--compare` CI gates | stable (X3) |
| `strata-bundle/1` | `strata bundle <facts.db> <entity>` | evidence consumers, plugins | stable (X40) |
| plugin protocol v1 | `strata plugin run` | plugins | stable (see `decisions/plugin-runtime.md`) |

## `strata-entities/1`

```json
{"schema": "strata-entities/1", "profiles": [...], "classifications": [...]}
```

- `profiles`: `core::concepts::EntityProfile` — entity ref (canonical
  `EntityKey` id + kind + name), language, doc, in-scope source text,
  symbol kinds, build-stage evidence, `calls`/`called_by`,
  generated/entry-point flags, `location`.
- `classifications`: `core::concepts::Classification` — concept
  name/version, verdict (`match`/`candidate`/`rejected`), supporting /
  absent-required / counterevidence items, provenance.

Produced by `cli::concepts::export_entities`; consumed by plugins via
`strata plugin run <dir> <command> --input <file.json>`.

## `strata-facts/1`

`strata export <facts.db>` emits a **bare JSON array** of fact objects
(no envelope). Each element:

```json
{
  "fact_type": "call_edge",
  "data": { "...": "payload JSON, embedded verbatim" },
  "source": "...", "producer": "...", "configuration": null,
  "assumptions": ["..."],
  "source_kind": "repository_file|generated_file|manifest|compiler_output|user_input|plugin|other|null",
  "revision": "...|null",
  "certainty": "certain|likely|possible|unknown|conflicting|not_analyzed|failed",
  "producer_version": "0.1.0",
  "derived_from": ["..."],
  "variant": { "platform": null, "features": [], "versions": {}, "build_type": null },
  "schema_version": 1
}
```

- `data` is the fact payload as structured JSON (falls back to a raw
  string on parse failure).
- `schema_version` is `core::fact_store::FACT_SCHEMA_VERSION` (= 1);
  absent in exports predating the field (reads back as 1).
- The array shape is the `strata-facts/1` contract; a future envelope
  (`{"schema": "strata-facts/2", "facts": [...]}`) is the planned
  migration path if a header is ever needed.

## `strata-semantic-file/1`

`core::semantic_model::SemanticFile` serializes with
`SEMANTIC_SCHEMA_VERSION` (= 7): symbols (incl. `attributes` and
`visibility`), imports, exports, doc
comments, CFG/analysis extension points, structured diagnostics.
Language frontends produce it; caches and (future) A4 extension
payloads key off it.

`SemanticFile.extensions` (added 2026-12-08, roadmap 2A/A4) is a
namespaced map `"<language>.<name>" → JSON` for language-specific
details; consumers must ignore unrecognized namespaces. All eight
frontends currently populate `"<lang>.parse_error"` (bool) so the
parse-error signal survives lowering into the semantic model.

`Symbol.container` (added 2026-12-08, roadmap 2A/A4) is an optional
`::`-joined enclosing scope qualifier (`Class` for methods, impl self
types, inline `mod` names, enclosing function names) matching
`FunctionCalls::container`; `Symbol::qualified_name()` renders
`Container::name` for canonical entity ids. Additive —
`#[serde(default)]`, did not force a version bump.

`SemanticFile.diagnostics` (added 2026-12-08, roadmap 2A/A4, schema
version 2) carries the frontend's structured
`core::diagnostics::Diagnostic`s (parse errors, missing tokens). The
C frontend is the first to emit `UnsupportedConstruct`: `#include_next`
directives (which parse as `preproc_call`, outside `imports()`)
produce an `Unknown`-severity diagnostic since they are neither
recorded nor resolved.
`SemanticFile::references()` derives the declaration-vs-reference
view: `Reference{kind: call|import, text, range}` records for every
call site and import in source order. Resolution and unresolved-target
candidates are project-layer concerns — `CallEdge.candidates` (added
same day) records same-named function entity ids on unresolved call
edges (name-match heuristic, capped at 8); `strata calls --db`
persists them as `call_candidate` facts (`caller`, `callee_text`,
`candidate`, position, provenance) — hints, never resolutions.

## CLI `--json` `data` payload shapes

Every `--json` command wraps its output in the `strata-result/1`
envelope (`core::result::ResultEnvelope` — schema name, request
parameters, snapshot identity, status, limitations, coverage, page
metadata); failures emit `strata-error/1` on stderr. The shapes below
are the inner `data` values; commands whose `data` is itself a
versioned payload (`strata-diagnostics/1`,
`strata-findings-baseline/1`, `strata-bundle/1`,
`strata-build-model/1`) carry a `schema` marker inside. Commands:
`strata versions --json`, `strata symbols --json`, `strata scan --json`, `strata calls --json`,
`strata callers`/`callees --json`, `strata concepts --json`,
`strata query --json`, `strata diff --json`, `strata entities --json`,
`strata plugin list --json`, `strata config --json`,
`strata confirm --json`, `strata overrides --json`,
`strata dataflow --json`, `strata search --json`, `strata reach --json`,
`strata deps --json`, `strata passes --json`,
and the build-model commands
(`build`/`cargo`/`cmake`/`meson`/`package`/`compile-commands`/`cmake-presets`/`generated --json`) emit
their native model verbatim as `data` (unversioned inner shapes).
Representative `data` shapes:

- `versions`: `[{name, version, kind, source, capabilities?}]` —
  `capabilities` (with `--capabilities`) is
  `[{feature, since, availability, note}]` from the
  `core::capabilities` knowledge base (audit F3): `available` /
  `unavailable` / `unknown` against the declared version string
- `deps`: `[{name, version, ecosystem, source}]` — dependency
  versions from lockfiles/requirements files (2B/B3)
- `passes`: `[AnalysisPass]` — the serialized pass-metadata registry
  (2D/D1): name/version/inputs/outputs/scope/precision/assumptions/
  resource_budget/cache_key_inputs/invalidation_deps/determinism/
  limitations
- `symbols`: `{file, has_error, symbols: [Symbol]}`
- `calls`: `{root, callers_of, graph: CallGraph}`
- `diff`: `{from, to, diff: SemanticDiff}`
- `entities`: `{root, db, files, entities, symbols, imports, calls}`
- `callers`/`callees`: `{db, entity, direction, edges}`
- `plugin list`: `{dir, plugins: [{dir, manifest | error}]}`
- `config`: the serialized `ProjectConfig` (compiled matchers omitted)
- `confirm`: `{db, concept, entity, verdict, note}` acknowledgement
- `overrides`: `{db, overrides: [{concept, entity, verdict, note}]}`
- `dataflow`: `{file, analysis, total, functions: [{function, results}],
  diagnostics: [Diagnostic]}` (empty on `--cache` hits) where `results`
  are the serialized per-analysis result structs (representative:
  `ReachingDefinition`, `UseDefChain`, `DeadStore`, `BlockLiveness`,
  `BlockAvailable`, `BlockAvailableDefs`, `BlockAvailableExprs`,
  `ConstantFact`, `UnusedVariable`, `UnreachableBlock`; the set grows
  with `core::dataflow::ANALYSES` — 26 analyses as of 2026-12-19)
- build models: the serialized model verbatim (`BuildModel`,
  `CargoModel`, `CMakeModel`, `MesonModel`, `PackageModel`,
  `CompileDatabase`, `CMakePresets` — all derive `serde::Serialize`)
- `concepts`: the `strata-entities/1` document (versioned)
- `query`: `{results: [{classification, location, source}]}`
- `search`: `{db, query, results: [<strata-facts/1 element>]}` — FTS5
  hits over the fact store, bm25-ranked, `--limit` capped (2E/E4)
- `reach`: `{db, entity, direction, max_depth, results: [{entity,
  depth}]}` — bounded transitive call-edge traversal (2E/E5)

`strata plugin run` needs no `--json` flag: stdout is already the
plugin's protocol-v1 `output` value (arbitrary JSON, schema-validated
against the manifest's command spec when declared); failures are
reported on stderr with a non-zero exit code. 2G/G1 coverage is
otherwise complete; the `data` field names above remain semi-stable
(additive fields may appear without a version bump).

## `strata-diagnostics/1`

Status: **landed 2026-12-11** — `strata diagnostics <facts.db>` emits this payload inside the `strata-result/1` envelope (`cli::diagnostics`). The
payload is the versioned envelope around
`core::diagnostics::Diagnostic` lists:

```json
{
  "schema": "strata-diagnostics/1",
  "diagnostics": [ { "kind": "...", "severity": "...", "message": "...",
                     "file": "...", "row": 0, "col": 0,
                     "end_row": null, "end_col": null,
                     "snippet": null, "producer": "..." } ],
  "coverage": { "matched_rows": 0, "malformed_rows": 0,
                "files_with_diagnostics": 0, "suppressed": 0 }
}
```

- `diagnostics[]` elements are `core::diagnostics::Diagnostic` verbatim
  (`Serialize`/`Deserialize`): `kind` ∈ `parse_error | missing_token |
  unsupported_construct | analysis_finding | unknown` (snake_case,
  bump-compatible additions), `severity` ∈ `error | warning | info |
  unknown` (lowercase), `row`/`col` 0-based tree-sitter-convention
  positions in bytes, `end_row`/`end_col`/`snippet` optional,
  `producer` names the emitting frontend or analysis engine.
- `coverage` is a small producer-chosen counter summary so consumers
  can distinguish "no problems found" from "analysis did not run" —
  required because an empty `diagnostics` array is ambiguous without
  it. `strata diagnostics` emits `matched_rows`, `malformed_rows`
  (fact payloads that failed `Diagnostic` deserialization), and
  `files_with_diagnostics` (distinct `file` values). `suppressed`
  counts diagnostics partitioned out by `[[suppress]]` rules
  (`finding = "diagnostic"`, optional `kind`/`rule_id`/`entity`/`path`
  narrowing — X28; 2026-12-18).
- Producers of the *element* shape: `dataflow --db`, `entities --db`,
  and `analyze` store `diagnostic` facts (producers `dataflow.parse`,
  `entities.parse`, analysis engines); `strata diagnostics` reads them
  back. `dataflow --json` also embeds diagnostics per file.

## `strata-build-model/1`

Status: **implemented 2026-12-12.** Produced by
`strata build-model --json` as the `strata-result/1` envelope payload
(`cli::buildmodel::payload`), serialized `core::build::project::BuildProject`
verbatim under `project`. Advertised in `plugin::SUPPORTED_PAYLOADS`.
The payload is:

```json
{
  "schema": "strata-build-model/1",
  "project": { "<canonical BuildProject serialization>" }
}
```

The canonical model fields are specified in the decision record:
`id`/`kind`/`root`/`name`/`version`, `members`, `targets`
(`CanonicalTarget`), `edges` (`BuildEdge`), `packages`
(`CanonicalPackage`), `commands` (`BuildCommand`), `variants`
(`VariantSource`), `diagnostics`, and `extensions`
(`BTreeMap<String, Value>` native-model payloads — consumers must
ignore unrecognized keys). The per-parser `--json` commands
(`build`/`cargo`/`cmake`/`meson`/`package`/`compile-commands`/
`cmake-presets`/`generated`) continue to emit their native model verbatim
inside the `strata-result/1` envelope and are treated as unversioned.

## Reserved / planned

- `strata-query-result/1` — **realized as `strata-result/1`** (G1):
  `core::result::ResultEnvelope` wraps every CLI `--json` payload with
  schema name, request parameters, snapshot identity, status,
  limitations, coverage, and page metadata. The reserved name is kept
  here only for history; new consumers should target `strata-result/1`.
