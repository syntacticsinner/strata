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
| `strata-semantic-file/1` | `SemanticFile` serde (`SEMANTIC_SCHEMA_VERSION`) | caches, future frontends | stable |
| plugin protocol v1 | `strata plugin run` | plugins | stable (see `decisions/plugin-runtime.md`) |
| CLI `--json` outputs | `versions`, `symbols`, `calls`, `diff` | scripts, agents | **unversioned — see below** |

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
`SEMANTIC_SCHEMA_VERSION` (= 1): symbols, imports, exports, doc
comments, CFG/analysis extension points. Language frontends produce
it; caches and (future) A4 extension payloads key off it.

## CLI `--json` outputs (unversioned)

`strata versions --json`, `strata symbols --json`,
`strata calls --json`, and `strata diff --json` emit structured JSON
but carry **no `schema` marker yet**. Shapes:

- `versions`: `[{name, version, kind, source}]`
- `symbols`: `{file, has_error, symbols: [Symbol]}`
- `calls`: `{root, callers_of, graph: CallGraph}`
- `diff`: `{from, to, diff: SemanticDiff}`

These are candidates for `strata-cli-output/1` envelopes once G1
coverage is complete (scan, dataflow, concepts/query, build models,
plugin run/list still pending). Until then treat field names as
semi-stable.

## Reserved / planned

- `strata-query-result/1` — structured `strata query` output (G1).
- `strata-diagnostics/1` — parse/unsupported-construct diagnostics (E3).
- `strata-build-model/1` — `strata build`/`cargo`/`cmake`/`meson`/
  `package` model output (G1).
