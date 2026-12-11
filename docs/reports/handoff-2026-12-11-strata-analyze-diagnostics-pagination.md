# Handoff — 2026-12-11 (strata analyze, diagnostics payload, call-edge pagination)

Continuation of the autonomous kickoff session. Prior handoff:
`handoff-2026-12-11-strata-error-format-snapshot-cursor-plugin.md`.

## What shipped (all squash-merged to `main`, CI green)

| PR | Commit | Scope |
|----|--------|-------|
| #229 | `986c7b7` | `strata analyze <dir>` umbrella command (G5 first slice) — `cli::analyze::run` composes `entities::extract_entities` + `versions`/`deps` fact storage + `concepts::classify_repository`/`store_classifications` into one `FactStore` (default `<dir>/.strata/facts.db`, `--db` override); `ANALYZE_LIMITATIONS` documents excluded passes |
| #230 | `6eae139` | G2 payload schemas defined: `strata-diagnostics/1` envelope + `strata-build-model/1` (blocked on `core::build::project`) documented in `docs/architecture/payload-catalog.md`; `strata-query-result/1` marked realized as `strata-result/1` |
| #231 | `0e1f7b8` | `strata diagnostics <facts.db>` — `cli::diagnostics` reads `diagnostic` facts via `FactQuery`/`query_page`, emits `strata-diagnostics/1` inside `strata-result/1`; first standalone producer for the G2 diagnostics schema; `--kind`/`--producer`/`--source`/`--variant`/`--limit`/`--cursor` |
| #232 | `7d4f01d` | Keyset pagination for `strata callers`/`callees` — `FactStore::callers_of_page`/`callees_of_page` (`id > after_id` + conditional `LIMIT`, dynamic SQL params like `exported_sql`), `--limit`/`--cursor`, `page` metadata in envelope |

## Roadmap status

- **2G structured CLI results: effectively complete.** All named items
  landed (envelope, errors, `--format`, snapshot revision/config
  fingerprint, cursor pagination on facts/callers/callees/diagnostics,
  analyze umbrella, diagnostics payload producer). Remaining deferred:
  per-command payload normalization (explicitly deferred until
  consumers exist), pagination for `strata search`/`reach` ordered
  outputs (reach is a computed traversal — pagination may not apply;
  search is FTS5/bm25-ranked, needs score+rowid keyset design).
- **G2 payload catalog: all five schemas defined**; diagnostics has a
  producer, build-model blocked on `core::build::project`.
- **G5 analyze: first slice only.** The real completion is extracting
  the dataflow (~1300-line arm at `cli/src/main.rs` `Some("dataflow")`)
  and call-graph pipelines into `cli::` lib functions so `analyze` can
  compose them; `ANALYZE_LIMITATIONS` already tells consumers.

## Notable implementation details

- `cli_error(json, code, class, msg)` lives in `cli/src/lib.rs`; the bin
  is a thin shell over `strata_cli` modules.
- `diagnostics::collect` counts `malformed` rows (payloads failing
  `Diagnostic` deserialization) into `coverage.malformed_rows` rather
  than failing — forward-compatible with future diagnostic kinds this
  build can't parse? (No — `Diagnostic` deserialization is strict; a
  malformed row is counted, not fatal.)
- `call_edges_page` builds `LIMIT`/`id >` clauses conditionally
  (`LIMIT NULL` raises SQLite datatype mismatch — do not bind NULL).
- Full-page cursor convention: cursor emitted iff `returned == limit`
  (a trailing empty page is expected; same as `query_page`).
- `strata callers/callees` entity arg: full canonical id
  (`function:<abs-path>::<name>`) or `::{suffix}`/bare-name suffix —
  NOT `::name` alone (pattern becomes `%::::name`).

## Remaining candidates (all large — dedicated batches)

- Extract dataflow/call-graph pipelines from `main.rs` → `cli::` lib;
  extend `analyze` coverage (completes G5).
- Audit F1 (variant derivation for remaining producers/build config),
  F3 (capability facts under variant model).
- 2.1 type information, 2.3 finer invalidation, 2.7 semantic fabric,
  2H corpus pilot runs.
- Plugin sandboxing/protocol v2 (blocked on WASM spike);
  `strata-build-model/1` producer (blocked on `core::build::project`).
- Dependabot PRs #210–#213 open (tree-sitter/rusqlite/toml bumps —
  likely need code changes; unreviewed).

## Verification

`cargo build/test/clippy -D warnings/fmt --check` clean on every PR
(808+ tests). E2E verified: analyze stores queryable facts; diagnostics
returns real `missing_token` from an `entities --db` run; callers
pagination walks 2 edges across `--limit 1` pages.
