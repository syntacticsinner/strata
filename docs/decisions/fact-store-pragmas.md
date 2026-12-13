# Decision: SQLite Pragmas for the Derived-Facts Store

**Status:** Accepted
**Date:** 2026-12-13

## Context and forces

`FactStore` (`core/src/fact_store.rs`) is a single-writer SQLite store
of derived analysis facts. Producers replace fact families per
(file, analysis, producer, variant) scope on every run, so a typical
`strata analyze --with-dataflow` issues thousands of small
DELETE+INSERT transactions. The performance plan
([`../planning/performance-and-efficiency.md`](../planning/performance-and-efficiency.md)
§3.4/§8) flagged `journal_mode`/`synchronous` pragmas as a candidate
cheap win, with the caveat that `synchronous` changes crash-durability
semantics and therefore needed an explicit decision rather than a
silent change.

## Decision

`FactStore::open` applies, best-effort (`let _ =`, so read-only
filesystems and `:memory:` test connections keep working):

```sql
PRAGMA journal_mode=WAL;
PRAGMA synchronous=NORMAL;
```

- **WAL** lets readers proceed while a write transaction is open and
  avoids the rollback-journal exclusive lock during commits. The
  store's consumers are Strata's own CLI processes; nothing depends on
  rollback-journal file layout.
- **`synchronous=NORMAL`** skips the per-commit fsync under WAL. A
  power loss can lose the last committed transaction(s) — but every
  fact family is *derived*: re-running the producing command rebuilds
  it deterministically. There is no irreplaceable data in this store,
  so the durability downgrade is acceptable in exchange for the
  write-path speedup that matters at 100k+-fact scale.

`cache_size`/`mmap_size` were considered and left at defaults: they
tune read performance, but the measured bottleneck was writes and
parse reuse, not page-cache misses.

## Alternatives considered

- **Keep defaults (rollback journal + `synchronous=FULL`)** — maximum
  durability for zero risk, but every fact insert pays an fsync;
  on large stores this is the dominant write cost. Rejected: the data
  is reproducible, so paying for durability it doesn't need is waste.
- **WAL only, keep `synchronous=FULL`** — safe middle ground; WAL
  alone still fsyncs per commit under FULL, capturing less of the win.
  Rejected as leaving performance on the table for no real benefit.
- **`synchronous=OFF`** — fastest, but a crash can corrupt the
  database file itself, not just lose recent commits; NORMAL already
  avoids per-commit fsync under WAL with only tail-loss risk. Rejected.

## Consequences and trade-offs

- Fact-heavy writes (`analyze --with-dataflow`, `import`, corpus
  fact stages) commit faster; read queries are not blocked by
  concurrent writers.
- The store directory gains `-wal`/`-shm` sidecar files while a
  connection is open (removed/checkpointed on clean close).
- A machine crash/power loss may lose the most recent transaction —
  recovered by re-running the analysis, which is the documented
  workflow for a derived store anyway.
- `PRAGMA` failures are ignored: opening a store on a read-only
  filesystem or in `:memory:` mode silently keeps SQLite defaults
  rather than failing.

## Evidence or research links

- Plan: [`../planning/performance-and-efficiency.md`](../planning/performance-and-efficiency.md) §3.4
- SQLite docs: <https://sqlite.org/pragma.html#pragma_synchronous>,
  <https://sqlite.org/wal.html>

## Evidence basis

Written 2026-12-13 with the implementation in
`FactStore::open` (`core/src/fact_store.rs`). Durability argument
rests on the store being fully derived — verified by the replace-on-
rerun invalidation design (`delete_for_source*` producers).

## Last updated

2026-12-13
