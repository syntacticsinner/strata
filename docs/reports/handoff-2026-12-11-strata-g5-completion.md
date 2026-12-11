# Handoff — 2026-12-11 (G5 completion: analyze covers all passes)

Continuation of the autonomous kickoff session. Prior handoffs:
`handoff-2026-12-11-strata-error-format-snapshot-cursor-plugin.md`,
`handoff-2026-12-11-strata-analyze-diagnostics-pagination.md`.

## What shipped

| PR | Commit | Scope |
|----|--------|-------|
| #234 | `7de2b1b` | `strata dataflow` pipeline extracted to `cli::dataflow::run` (`DataflowOptions` + `out: &mut dyn Write` sink; ~1200-line arm moved out of `main.rs`, 50 `println!`→`writeln!`, output verified identical); `discover_config`/`engine_disabled`/`engine_disabled_quiet` moved to `cli::lib`; `strata analyze --with-callgraph` (corpus-style seeds → `build_call_graph`+`store_call_edges`, new `calls::call_graph_producer`) and `--with-dataflow` (all 13 analyses × every supported file, `io::sink()` output, failures counted); `AnalyzeOptions` + `analyze::limitations` replace `ANALYZE_LIMITATIONS` |

## Roadmap status

- **2G structured CLI results: complete.** Envelope, errors, `--format`,
  snapshot identity, cursor pagination (facts/callers/callees/
  diagnostics), analyze umbrella with full pass coverage, diagnostics
  payload producer — all landed. Only per-command payload normalization
  remains, explicitly deferred until consumers exist.
- **G5 analyze: complete.** All passes composable: entities/versions/
  deps/concepts always; callgraph + all 13 dataflow analyses opt-in.
- **G2 payload catalog: all five schemas defined**; diagnostics produced,
  build-model blocked on `core::build::project`.

## Notable implementation details

- `cli::dataflow::run(path, DataflowOptions, out)` — third param is the
  output sink; `strata analyze` passes `io::sink()`. Two `eprintln!`
  sites were briefly corrupted by a `println!`→`writeln!` regex
  (`eprintln!` contains `println!` as substring) — watch for that in
  future scripted rewrites.
- `calls::call_graph_producer(path)` maps file extension →
  (producer, assumptions); keep it in sync with the `strata calls` arm
  if producers change.
- `corpus::callgraph_seeds` is `pub(crate)` — seed selection caps:
  8/language (2 for Go), preferred entry names first, coverage dedup.
- `store_call_edges` does its own `delete_for_source(producer, root)` —
  callers must NOT pre-delete.
- `dataflow::run` opens its own `FactStore` from `db_path` — analyze
  passes the same db path string; separate SQLite connections are fine
  for sequential writes.
- analyze `--with-dataflow` re-parses each file once per analysis
  (13× parse cost) — acceptable for opt-in; a graphs-cache would be the
  optimization if it ever matters.

## Remaining candidates (all large — dedicated batches)

- Audit F1 (variant derivation for remaining producers/build config),
  F3 (capability facts under variant model).
- 2.1 type information, 2.3 finer invalidation, 2.7 semantic fabric,
  2H corpus pilot runs (runner exists; more pilots/baselines).
- Plugin sandboxing/protocol v2 (blocked on WASM spike);
  `strata-build-model/1` producer (blocked on `core::build::project`).
- `strata search`/`reach` pagination (search = FTS5 bm25 needs
  score+rowid keyset; reach is computed traversal — may not apply).
- Per-command payload normalization (deferred by decision until
  consumers exist).
- Dependabot PRs #210–#213 open and stale (tree-sitter 0.25→0.27,
  tree-sitter-python 0.23→0.25, rusqlite 0.41→0.43, toml 0.9→1.2 —
  major bumps likely needing code changes; main build check absent
  from their CI runs).

## Verification

`cargo build/test/clippy -D warnings/fmt --check` clean on every PR
(810 tests). E2E verified: `strata analyze <crate> --with-callgraph
--with-dataflow` → 1 call graph (2 edges), 13 dataflow runs, facts
queryable, rerun replaces cleanly; `strata dataflow` output identical
pre/post extraction.
