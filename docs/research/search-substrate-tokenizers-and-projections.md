# Search substrate: FTS5 tokenizer choice and graph-projection triggers

## Question

1. Is SQLite FTS5 sufficient for Strata's symbol/path/content search, and
   which tokenizer configuration (unicode61, ascii, porter, trigram, or a
   custom/identifier-aware scheme) should `search_fts` use?
2. When is a materialized graph projection justified versus Strata's
   current on-demand recursive-CTE traversals (`strata reach`,
   `callers`/`callees`, `strata api`) — what evidence would trigger it?

## Context

`core::fact_store` maintains a single `search_fts` FTS5 virtual table
(default `unicode61` tokenizer) over `"{fact_type} {source} {producer}
{data}"` text per fact, queried by `strata search` with bm25 ranking and
a sanitized AND-of-quoted-terms fallback
(`sanitize_fts5_query`, `fact_store.rs:5099-5118`). The backlog rows ask
whether this suffices and what would justify materialized projections.
Prior art is already recorded in
[`frontend-and-search-substrate-options.md`](frontend-and-search-substrate.md)
(FTS5 survey; "consider trigram only after measuring substring-search
needs") and
[`prior-art-open-source-projects.md`](prior-art-open-source-projects.md)
(Zoekt trigram indexing, SCIP/Glean materialized indexes, Joern CPG).
This note adds the tokenizer-detail evidence gathered since.

## Sources

### SQLite FTS5 documentation
- Type: Official documentation
- URL: https://sqlite.org/fts5.html (checked 2026-12-19)
- Key findings:
  - Four built-in tokenizers: `unicode61` (default; Unicode 6.1
    general-category L/N/Co are token chars, everything else —
    including `_` connector punctuation — is a separator; case- and
    diacritic-folding), `ascii`, `porter` (stemming wrapper),
    `trigram` (every contiguous 3-char run is a token → substring
    matching).
  - unicode61 therefore splits `parse_request` into `parse` + `request`
    but keeps `parseRequest` as ONE token — a query for `parse` does not
    match camelCase identifiers. This is the concrete recall gap for
    code search, not exotic Unicode.
  - Trigram requires query terms of ≥3 characters; shorter terms need a
    `LIKE` fallback (practitioner-documented pattern).
  - Custom tokenizers are supported via the FTS5 tokenizer API
    (`xCreateTokenize`), so an identifier-aware variant is possible but
    adds C-API surface inside `libsqlite3-sys` usage.

### Practitioner evidence on tokenizer strategies
- Type: Technical articles / crate docs (secondary)
- URLs:
  - https://zenn.dev/kanseilink/articles/kanseilink-fts5-trigram-cjk-20260507 (2026-05)
  - https://www.whyzaa.com/articles/databases/db-fts5-tokenizers-decide-matches
  - https://docs.rs/next-plaid/latest/next_plaid/text_search/enum.FtsTokenizer.html
- Date accessed: 2026-12-19
- Key findings:
  - **Dual-table pattern:** keep a `unicode61` table for term queries
    (clean bm25) and a `trigram` table for substring/CJK queries; route
    by query shape. Directly applicable if Strata ever needs substring
    identifier search.
  - **Identifier-aware tokenization:** `next_plaid`'s `IdentifierAware`
    mode pre-tokenizes content — splitting identifiers on
    camelCase/snake_case boundaries while *preserving the original
    compound token* — then runs unicode61 over the result. A query for
    `parse` then matches `parseRequest`, `ParseRequest`, and
    `parse_request`. This is the cheapest fix for Strata's camelCase
    gap: transform `search_text` output at index time, no tokenizer
    surgery, no second table.
  - bm25 over a single concatenated text column is noisy when payload
    JSON dominates the document; field-separated indexes or dedicated
    columns rank better (consistent with `storage-normalization`'s
    per-query-pattern column posture).

### Prior art already on file (not re-researched)
- [`frontend-and-search-substrate-options.md`](frontend-and-search-substrate-options.md):
  FTS5 feature survey; "trigram only after measuring substring-search
  needs"; SQLite sufficient for the next increment.
- [`prior-art-open-source-projects.md`](prior-art-open-source-projects.md):
  Zoekt = trigram-indexed substring/regex search (Sourcegraph's engine);
  OpenGrok = Lucene + ctags; Glean/SCIP = index-time materialized fact
  stores queried by many consumers.
- [`code-intelligence-interchange-schemas.md`](code-intelligence-interchange-schemas.md):
  SCIP document-centric indexes, Glean deduplicated fact DAG, Kythe
  build-coupled indexing.

## Conclusion

### FTS5 tokenizer choice

1. **Keep `unicode61` as the tokenizer.** It is case-folding, handles
   the current AND-of-terms query sanitizer correctly, and bm25 ranking
   behaves predictably on token-boundary matches. `porter` is wrong for
   code (identifiers aren't English); `ascii` loses non-ASCII
   identifiers for no gain.
2. **The real gap is identifier segmentation, not tokenization.** Fix
   at index time: extend `search_text` (or add a parallel indexed
   field) to emit identifier-split forms — `parseRequest` indexes as
   `parseRequest parse Request` (compound preserved + parts added),
   snake_case already splits under unicode61. This is the
   `IdentifierAware` pattern; cost is a few extra tokens per identifier,
   zero schema/transport change, and it composes with the existing
   sanitizer unchanged.
3. **`trigram` is the measured fallback for substring search** (e.g.
   `parse` → `parseRequest` *without* pre-splitting, or partial
   identifiers). If adopted, use the dual-table pattern (separate
   `search_fts_trigram` table, route substring-looking queries), accept
   the ≥3-char limit with a `LIKE` fallback for short terms, and expect
   higher storage/write cost. Do **not** replace unicode61 — term
   queries and bm25 stay cleaner there.
4. **Custom FTS5 tokenizer: not worth it.** The tokenizer API adds
   `libsqlite3-sys` surface for a problem index-time preprocessing
   solves more simply.
5. **Corpus-scale benchmarks remain the open piece** — FTS5 handles the
   pilot corpus trivially; the decision trigger for tokenizer/table
   changes is measured recall/latency on `corpus run` baselines, which
   is internal measurement, not external research.

### Materialized graph projections

Prior art is consistent: SCIP, Glean, and Joern materialize graphs at
index time because they serve *many consumers at editor latency* from a
single build-integration pass. Strata's `reach`/`callers`/`callees`/
`api` queries are bounded recursive CTEs over normalized `idx_*`
columns — appropriate while queries stay bounded and fact families stay
a handful of edge types.

A materialized projection is justified when **any** of these become
measured reality:

- **Unbounded or deep traversals become common** — e.g. impact
  analysis beyond `--depth` caps, community/coupling detection, or
  k-hop neighborhood queries that recursive CTEs answer too slowly.
- **Cross-family graph queries emerge** — queries joining
  `call_edge` + `import` + `build_edge` + `concept_classification`
  evidence + `reference` facts into one typed-edge view (the
  "developer knowledge graph" direction in `long-term-vision.md`).
  Today each family has its own traversal path; a unified edge
  projection is the natural substrate.
- **Corpus-scale latency busts budgets** — the performance plan's P6
  rule already requires a documented bottleneck before physical
  projections; `corpus run` baselines are the measurement vehicle.

Until then, on-demand traversal + the existing indexes are the correct
default — consistent with `storage-normalization`'s "columns per
measured query pattern" posture.

## Caveats and limitations

- Practitioner sources (zenn, whyzaa, next_plaid docs) are secondary;
  the tokenizer facts themselves are confirmed against sqlite.org.
- The camelCase claim for unicode61 follows from the documented
  general-category rule (Pc/`_` is a separator; camelCase has no
  boundary) — worth a one-line fixture test before relying on it.
- No corpus-scale FTS5 benchmarks exist yet; all performance statements
  are qualitative.
- bm25 behavior on Strata's concatenated payload text is unmeasured;
  ranking quality may matter more than recall for `strata search` UX.

## Assumptions

- `strata search`'s primary use is exploratory lookup ("find facts
  mentioning X"), not precise symbol resolution — symbol lookup already
  has `strata symbols`/`entities`/`query` surfaces.
- Substring identifier search is a nice-to-have, not a committed
  requirement.

## Project consequence

- Backlog row "Is SQLite FTS5 sufficient…" stays **Partially answered**:
  tokenizer choice is now recorded (unicode61 + index-time identifier
  splitting; trigram dual-table only on measured substring need), but
  the corpus-scale benchmark plan remains open.
- Backlog row "When is a materialized graph projection justified…"
  stays **Partially answered**: the trigger criteria are now explicit
  (deep/unbounded traversals, cross-family graph queries, measured
  latency); the measurements themselves are internal corpus work.
- Candidate near-term increment (not committed): identifier-aware
  `search_text` splitting + a fixture test for camelCase recall — small
  enough to slot into a `work` session without a decision record, or
  fold into the storage-normalization decision if that lands first.
- No new decision record drafted: both conclusions extend existing
  Accepted/Proposed positions rather than changing them.

## Date

2026-12-19

## Related decisions

- [`../decisions/storage-normalization.md`](../decisions/storage-normalization.md)
  (Proposed — JSON-canonical + per-query-pattern columns)
- [`../decisions/structured-query-results.md`](../decisions/structured-query-results.md)
- [`../decisions/keyset-cursor-tokens.md`](../decisions/keyset-cursor-tokens.md)

## Related planning documents

- [`../research/frontend-and-search-substrate-options.md`](frontend-and-search-substrate-options.md)
- [`../research/prior-art-open-source-projects.md`](prior-art-open-source-projects.md)
- [`../research/code-intelligence-interchange-schemas.md`](code-intelligence-interchange-schemas.md)
- [`../planning/research-backlog.md`](../planning/research-backlog.md)
