# Decision: Rayon Parallelism for Per-File Analysis

**Status:** Accepted
**Date:** 2026-12-13

## Context and forces

Roadmap 4.1's remaining perf item is parallelism
([`../planning/performance-and-efficiency.md`](../planning/performance-and-efficiency.md)
§3.6). After the lossless cache batches, warm `strata analyze
--with-dataflow --with-callgraph` on the ripgrep checkout is dominated
by per-file CPU work — `dataflow` ~68s, `entities` ~26s, `concepts`
~11s, `callgraph` ~8s (measured via the new `stages_ms`) — none of
which is parse-bound anymore. Every phase iterates files
independently; the only serial resource is the single-writer
`FactStore` (`!Sync` by design).

## Decision

Add `rayon` (work-stealing `par_iter`, no runtime) to `strata-cli` and
parallelize **per-file compute only**, under a strict determinism
contract:

- Parallel map over the ordered file list producing owned results;
  `collect::<Vec<_>>()` on an indexed `par_iter` preserves input
  order — never completion order.
- All fact-store writes stay **serial**, in the original file order,
  inside the existing `transact` scopes — rowids, `created_at`
  ordering, and replace-on-rerun semantics are unchanged, so stores
  remain byte-comparable.
- Anything with interior mutability or `!Sync` state
  (`CompileCommandResolver`'s DB cache, `FactStore`) is either
  resolved serially up front or used only in the serial phase.
- Thread count is rayon's default (`num_cpus`); peak RSS grows by
  ~worker-count parses/products — accepted, monitored via corpus
  `memory_bytes` metrics.

First application: `entities::extract_entities` — per-file semantic
lowering (cache-backed), `VariantFile` parsing, and fact
construction run in parallel; diagnostic/entity inserts stay serial.

## Alternatives considered

- **`std::thread` scoped threads + manual chunking** — no new dep but
  hand-rolled work distribution, no work stealing, more code for the
  same result. Rejected.
- **Parallelize including store writes** (one `FactStore`/connection
  per worker) — violates the single-writer design, breaks
  transaction nesting assumptions, and makes fact order
  nondeterministic. Rejected.
- **Do nothing / cache-only** — leaves the dominant warm-run cost on
  the table; the corpus benchmark gate exists precisely to validate
  this kind of change. Rejected.

## Consequences and trade-offs

- Near-linear speedup on the per-file compute phases within worker
  count; store writes remain the serial floor.
- New third-party dependency (`rayon` + `rayon-core` + `either`) —
  mature, widely used, no runtime.
- `entities` fact output must stay identical: verified by the
  existing integration tests plus the corpus A/B metric check.
- `dataflow`'s `run_analysis_inner` interleaves compute and store
  writes per analysis; parallelizing it needs a compute-then-store
  split and is deferred to a follow-up batch rather than rushed here.

## Evidence or research links

- Plan: [`../planning/performance-and-efficiency.md`](../planning/performance-and-efficiency.md) §3.6
- Warm-run stage measurements: `strata analyze --with-dataflow
  --with-callgraph --json` `stages_ms` on ripgrep (2026-12-13)

## Evidence basis

Written 2026-12-13 with the `rayon` dependency and the
`extract_entities` parallel compute / serial store split.

## Last updated

2026-12-13
