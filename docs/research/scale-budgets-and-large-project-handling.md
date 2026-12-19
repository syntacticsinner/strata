# Scale budgets and large-project handling for Strata

## Question

1. What latency/memory budgets should Strata target for `editor`, `cli`,
   `ci`, and `corpus` analysis profiles — what do comparable code-indexing
   and search systems actually achieve?
2. How should indexing handle very large files, generated code, and
   monorepos — what limits and exclusion mechanisms do comparable tools
   use?
3. (Carried from the same backlog section) When should Strata add graph
   indexes, materialized projections, or analytics storage beyond
   SQLite/FTS5, and what failure/recovery semantics should long-running
   analysis services have?

## Context

The "Corpus, scale, and reliability" backlog section is mostly Open.
External evidence can anchor performance budgets (what peers achieve on
real corpora), file-size/generated-code/monorepo handling rules (what
peers converge on), and storage-scale triggers. Failure/recovery
semantics and pilot-project selection are internal design/measurement
questions — assessed below and deferred where appropriate.

Current Strata state verified for this note: `core::scan::FileEntry`
records `size_bytes` but **no file-size cap gates parsing**; generated
code is handled via header markers + `[scan] generated_dirs` +
`include_generated` (content-marker detection only); rayon parallelism
is installed globally (`cli/src/main.rs`); corpus baselines exist under
`corpus/baselines/` for nine pilot projects.

## Sources

### Comparable-tool benchmarks and sizing guidance
- Type: Documentation / benchmark reports (secondary, dated)
- URLs:
  - https://cree1116.github.io/lancet/docs/concepts/benchmarks.html (measured 2026-12-09)
  - https://sourcegraph.com/docs/self-hosted/deploy/search-performance
  - https://sourcegraph.com/docs/admin/how-to/monorepo-issues
  - https://github.com/sourcegraph/zoekt/issues/1018 (2026-03)
  - https://docs.repowise.dev/large-monorepos
- Date accessed: 2026-12-19
- Key findings:
  - **lancet** (trigram-indexed code search, always-fresh auto mode):
    on Linux kernel (86,680 files) index build 7.9s / 172MB disk /
    ~323MB peak; LLVM (146,319 files) 8.0s / 152MB / ~264MB; index-only
    queries 4–278× faster than ripgrep full scans. Order-of-magnitude
    anchor: a full-corpus index build for ~100k-file C/C++ trees is a
    ~10s, few-hundred-MB proposition on 4 vCPUs.
  - **Zoekt/Sourcegraph:** RAM guidance ≈ total text size of indexed
    repos for the searcher; `zoekt-webserver` ≈ 2.7× non-binary repo
    size. Zoekt `ShardMax` default cut 100MB→10–25MB improved cold-index
    parallelism ~2.7× on kubernetes (22.5s→8.3s) — shard sizing is a
    real lever for parallel index builds.
  - **repowise:** indexes a ~4M-line monorepo with full git history on
    8 vCPU/32GB; parse-worker count (`REPOWISE_PARSE_WORKERS`) is the
    main memory lever; exclusions via gitignore-syntax `.repowiseIgnore`
    at repo root; `--commit-limit` bounds history depth.

### File-size caps and generated-code detection
- Type: Documentation (secondary)
- URLs:
  - https://mondoo.com/docs/xgrep/code-scanning/file-filtering
  - https://github.com/ferax564/codixing/
  - https://github.com/colbymchenry/codegraph/blob/main/src/extraction/index.ts
- Date accessed: 2026-12-19
- Key findings:
  - **Every comparable scanner caps source file size:** Mondoo/xgrep
    skips files >1MB by default (matching Semgrep's `--max-target-bytes`
    default; `0` disables); codixing skips >2MiB; codegraph honors
    `MAX_SOURCE_FILE_SIZE_BYTES` to keep multi-MB generated/minified
    files out of the WASM heap. Rationale is uniform: AST/taint cost
    scales with file size and a few bundles can exhaust a scan budget.
  - **Per-file timeout guards** exist (xgrep: 60s default per file,
    `--timeout 0` disables) for pathological single files.
  - **Generated-code detection goes beyond `DO NOT EDIT` markers:**
    xgrep also recognizes content preambles — tree-sitter
    `tree_sitter/parser.h` + `STATE_COUNT`/`LANGUAGE_VERSION` table
    defines, GNU Bison, flex — because generators emit large
    low-signal output without standard markers.
  - Strata today has neither a size cap nor a per-file timeout;
    `size_bytes` is recorded but unused for gating (verified in
    `core/src/scan.rs`).

### Storage/scale and projections (on file, not re-researched)
- [`search-substrate-tokenizers-and-projections.md`](search-substrate-tokenizers-and-projections.md)
  (this session): explicit triggers for materialized graph projections —
  deep/unbounded traversals, cross-family graph queries, measured corpus
  latency.
- [`frontend-and-search-substrate-options.md`](frontend-and-search-substrate-options.md):
  SQLite + FTS5 sufficient for the next increment; no graph DB.
- [`storage-normalization.md`](../decisions/storage-normalization.md) (Proposed):
  JSON-canonical + per-query-pattern columns; corpus-measurement revisit
  triggers already defined.

## Conclusion

### Performance budgets (evidence-anchored, not commitments)

Peer data suggests these order-of-magnitude anchors for Strata's
profiles on ~100k-file corpora:

- **`corpus` profile:** full index build in low tens of seconds to a
  few minutes on 4–8 vCPUs is competitive (lancet: ~8s index-only for
  text search; Strata's semantic+CFG+dataflow passes are heavier —
  minutes-scale is the honest anchor until `corpus run` baselines
  measure it). Peak memory in the few-hundred-MB range for fact stores;
  Zoekt's "RAM ≈ repo text size" guidance is the upper bound for
  search-serving, not indexing.
- **`cli` profile:** single-shot scans should stay interactive —
  sub-minute for typical repos; the corpus baselines (nine pilots) are
  the measurement vehicle already in place.
- **`editor`/`ci` profiles:** no direct peer anchor (Strata has no
  daemon/LSP yet); borrow rust-analyzer's posture — sub-second
  incremental answers for touched files, with stale-while-revalidate
  honesty labels. This remains a design target, not an evidenced fact.
- **Index-build parallelism matters:** Zoekt's shard-size result and
  repowise's worker-count lever both say cold-build wall time is
  parallelism-bound, not throughput-bound — relevant when Strata's
  `analyze`/`corpus run` wall times are reviewed against baselines.

### Large files, generated code, monorepos — convergent rules

1. **Add a file-size cap.** Every peer converged on ~1–2MiB defaults
   with an override. Strata records `size_bytes` but never gates on
   it — candidate near-term increment: `[scan] max_file_bytes`
   (default ~1MiB, `0` = unlimited) emitting a `diagnostic`/`warning`
   fact for skipped files so coverage stays honest (evidence-first:
   a skipped file must be visible, not silent).
2. **Add a per-file parse/analysis timeout or size-proportional
   budget.** Peers guard pathological single files; Strata's
   tree-sitter parses are fast but CFG lowering + dataflow on a
   multi-MB generated file is unbounded today.
3. **Extend generated-code detection beyond header markers** with the
   content-preamble patterns peers use (tree-sitter parser headers,
   Bison/flex banners) — cheap, high-precision additions to the
   existing `generated` flag path.
4. **Monorepo handling:** Strata's nested `strata.toml` + gitignore
   matchers already cover the exclusion mechanism peers use
   (`.repowiseIgnore`-equivalent); document the guidance (exclude
   vendored/generated/fixture trees via `generated_dirs`/scan config)
   rather than adding new machinery. Worker-count/memory levers exist
   via rayon; record `REPOWISE_PARSE_WORKERS`-style tuning only if
   corpus baselines show memory pressure.

### Storage scale and failure/recovery

- **Storage:** the round-2 note's projection triggers stand; SQLite
  fact stores at ~100k-file corpus scale are unproven but peers'
  numbers (hundreds of MB indexes) suggest headroom. The
  `storage-normalization` Proposed decision's corpus-measurement
  revisit triggers are the right gate — no new external evidence
  changes that.
- **Failure/recovery semantics:** deferred — no daemon/service mode
  exists; designing recovery for a runtime that doesn't exist is
  premature (same posture as the plugin `remote-untrusted` tier).
  Revisit when L5/service mode enters scope.
- **Pilot projects:** the nine-pilot manifest with baselines is
  already the answer in progress; remaining work is running
  corpus-scale benchmarks, which is internal measurement.

## Caveats and limitations

- Peer benchmarks are vendor/community-published, measured on different
  hardware and corpora slices; treat as order-of-magnitude anchors,
  not targets. lancet's numbers are for index-only text search —
  Strata's semantic pipeline is heavier per file.
- The lancet benchmark page is a third-party comparison site; ratios
  are more trustworthy than absolute times (its own caveat).
- File-size defaults (1MB vs 2MiB) differ across tools; the convergent
  fact is "a default cap exists," not the exact value.
- No Strata corpus-scale measurements exist yet — all budget statements
  are external anchors pending `corpus run` data.

## Assumptions

- Strata remains a batch/CLI tool for the foreseeable horizon; no
  always-on service assumptions.
- The nine-pilot corpus is representative enough for budget-setting;
  disabled candidates (fd, httpx, curl) can extend coverage.

## Project consequence

- Backlog rows updated: budgets → Partially answered (anchors
  recorded; `corpus run` measurements pending); large-file/generated/
  monorepo handling → Partially answered (convergent rules recorded);
  storage-scale → unchanged (round-2 triggers + Proposed decision
  govern); failure/recovery → Deferred (no service runtime exists).
- Candidate near-term increments for a `work` session (no decision
  record needed — they extend existing scan/config machinery):
  `[scan] max_file_bytes` + skip-visibility diagnostic, per-file
  analysis budget, generated-preamble detection patterns.
- `editor`/`ci` budget targets stay open until an LSP/service surface
  exists to measure against.

## Date

2026-12-19

## Related decisions

- [`../decisions/storage-normalization.md`](../decisions/storage-normalization.md)
  (Proposed)
- [`../decisions/rayon-parallelism.md`](../decisions/rayon-parallelism.md)
- [`../decisions/per-project-config-file.md`](../decisions/per-project-config-file.md)
- [`../decisions/corpus-manifest.md`](../decisions/corpus-manifest.md)

## Related planning documents

- [`../research/frontend-and-search-substrate-options.md`](frontend-and-search-substrate-options.md)
- [`search-substrate-tokenizers-and-projections.md`](search-substrate-tokenizers-and-projections.md)
- [`../planning/near-term-phase-2.md`](../planning/near-term-phase-2.md)
- [`../planning/performance-and-efficiency.md`](../planning/performance-and-efficiency.md)
- [`../planning/research-backlog.md`](../planning/research-backlog.md)
