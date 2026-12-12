# Decision: Opaque Keyset-Cursor Tokens for Ordered Queries

**Status:** Accepted
**Date:** 2026-12-12 (implemented same day in PR #279; record written
retroactively — see "Retroactive decisions" in `README.md`)

## Context and forces

`strata-result/1` pagination (`page.cursor`, `--cursor`) shipped with
integer offsets: a cursor was a row offset into the query's ordering.
Offsets are unstable under concurrent inserts — a page boundary can
skip or repeat rows when the store changes between requests — and they
leak implementation detail (callers must not assume offset semantics
for every ordering). `strata search` and `strata reach` (incl.
`reach --build`) order by computed keys (`ORDER BY rank, id` over an
FTS5 match; `ORDER BY depth, entity` over a grouped-CTE traversal), so
a stable resume token must encode the ordering key, not a position.

Constraints: cursors must round-trip through `--cursor` on the CLI
and `page.cursor` in JSON; existing scripts passing integer offsets
must keep working; tokens must be deterministic for a fixed store
state.

## Decision

Paginated queries emit **opaque keyset tokens** encoding the last
row's ordering key:

- `sk:<rank>:<id>` — `SearchCursor { rank, id }` resuming
  `FactStore::search_keyset_page` after the `ORDER BY rank, id`
  ordering. FTS5 `rank` is a computed column, so the match runs in a
  subquery exposing it for the keyset predicate.
- `rk:<depth>:<entity>` — `ReachCursor { depth, entity }` resuming
  `FactStore::reachable_keyset_page` /
  `reachable_build_keyset_page` after the grouped-CTE
  `ORDER BY depth, entity` ordering.
- `--cursor` accepts the opaque tokens **or** legacy integer offsets;
  the `*_page` offset query variants are unchanged, and offset-path
  pages still emit numeric cursors. `strata facts` keeps its
  insertion-id cursor (already keyset-stable).

## Alternatives considered

- **Keep integer offsets everywhere:** simplest, but unstable under
  inserts and meaningless for computed orderings — rejected for
  `search`/`reach`.
- **Opaque base64/JSON blobs:** more future-proof against ordering
  changes but harder to debug in logs and scripts; the `prefix:key…`
  text form was chosen for readability while still versioned by
  prefix (`sk:`/`rk:` leave room for new token families).
- **Snapshot-pinned pagination:** fully stable but requires holding a
  store snapshot per cursor — disproportionate for a local analysis
  store.

## Consequences

- `page.cursor` values are opaque: clients must echo them back via
  `--cursor` and must not parse or construct them. New token families
  can be added behind new prefixes without breaking old clients
  (unknown tokens are a usage error, not a silent mis-page).
- Ordering changes to a query invalidate in-flight cursors —
  acceptable because tokens are per-query and short-lived.
- Integer-offset cursors remain accepted for backwards
  compatibility; new paginated surfaces should emit keyset tokens.

## Last updated

2026-12-12
