# Decision: Shared Default Analysis-Artifact Cache

**Status:** Accepted
**Date:** 2026-12-13

## Context and forces

Roadmap 4.1 added a content-addressed [`ContentCache`]
(`core/src/cache.rs`) storing per-file and per-project analysis
products (semantic models, entity variants, CFGs, call graphs) keyed
by content + cache-format version + crate version. Before this
decision every consumer required an explicit `--cache <dir>` flag, so
the cache only helped users who knew it existed — repeat `strata
analyze`/`concepts`/`entities` runs re-parsed the whole repository.
The performance plan
([`../planning/performance-and-efficiency.md`](../planning/performance-and-efficiency.md)
§3.2/§8) calls for a shared default location so all directory-scoped
commands hit the same store without flags.

## Decision

Directory-scoped commands (`analyze`, `concepts`, `entities`) resolve
their artifact cache as follows (`cli/src/cache_dir.rs`):

1. `--no-cache` or `STRATA_NO_CACHE` set → caching disabled.
2. `--cache <dir>` → that directory (explicit).
3. `STRATA_CACHE_DIR` → that directory (environment override).
4. Otherwise → `<root>/target/.strata-cache`.

The default lives under `target/` because the repository scanner
(`core/src/scan.rs`) already prunes `target`, so cache files can never
inflate scan inventories or be mistaken for source; `target/` is also
the conventional build-output location users already ignore. Cache
entries are content-addressed and safe to delete at any time.

Open-failure semantics differ by resolution kind: an explicit
`--cache`/`STRATA_CACHE_DIR` path that cannot be opened is a command
error (as before), while the *default* path degrades to running
without a cache with a stderr warning — analyzing a read-only or
unusual root must never fail because a cache directory could not be
created.

File-scoped commands (`dataflow <file>`, `calls <file>`) keep
explicit-only `--cache`: a single file has no unambiguous repository
root, and these commands are typically driven by `analyze`/scripts
that already pass a cache dir.

## Alternatives considered

- **Keep explicit `--cache` only** — zero behavior change but the
  cache stays opt-in knowledge; repeat-run speedups (the main payoff)
  never materialize for typical users. Rejected.
- **`<root>/.strata/cache` next to the default fact store** —
  co-locates all Strata state, but `.strata/` is *not* in the scanner's
  skip list, so cache `.json` files could leak into scans of repos
  that analyze themselves; also `.strata/` is not universally
  gitignored the way `target/` is for Rust projects. Rejected.
- **Platform cache dir** (`~/.cache/strata/<hash-of-root>`) — survives
  `cargo clean` but adds root-hash bookkeeping, is invisible to the
  user, and leaks state across machines/user accounts. Rejected for
  now; could be added later as another override.
- **Default-on for file-scoped commands too** (walk up to `.git`) —
  more coverage but ambiguous root selection and extra discovery cost
  per invocation; deferred.

## Consequences and trade-offs

- Repeat `analyze`/`concepts`/`entities` runs get cache hits with no
  flags; first runs pay cache-write overhead (JSON serialization per
  artifact — small next to parse cost).
- Commands now write into the analyzed repo's `target/` directory.
  This is build-output space by convention; `--no-cache` opts out for
  users who want zero writes.
- `STRATA_CACHE_DIR`/`STRATA_NO_CACHE` give scripts and CI a
  flag-free override without changing command lines.
- `strata diff` and `findings --base` still run uncached: diff is not
  a repeat-hot path, and `--base` analyzes a throwaway worktree whose
  default cache dir would be discarded with it.

## Evidence or research links

- Plan: [`../planning/performance-and-efficiency.md`](../planning/performance-and-efficiency.md) §3.2, §8
- Cache contract: `core/src/cache.rs` module docs (content +
  `CACHE_FORMAT_VERSION` + crate version keys; atomic writes)
- Scanner skip list: `core/src/scan.rs` `SKIP_DIRS`

## Evidence basis

Written 2026-12-13 alongside the implementation in
`cli/src/cache_dir.rs` and the `--no-cache` flags on `analyze`,
`concepts`, and `entities`.

## Last updated

2026-12-13
