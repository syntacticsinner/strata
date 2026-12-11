# Decision: Structured query/result envelope for CLI, plugins, LSP, and UI

**Status:** Accepted — `strata-result/1` envelope implemented for all `--json` command output, `strata-error/1` structured errors implemented for `--json` command failures, the `--format json|text` alias, populated `snapshot.revision`/`config_fingerprint`, and keyset cursor pagination on `strata facts` implemented (2026-12-11); per-command payload normalization remains deferred (see Consequences).
**Date:** 2026-12-09

## Context and forces

`integration-contracts.md` §10 and mid-term M1 require machine-readable
results before LSP/UI/plugin consumers exist. Current state (verified
2026-12-09):

- `--json` flags on `scan`/`symbols`/`versions`/`calls`/`concepts`/`query`/
  `diff` emit serde-serialized internal types — useful but **not** a
  versioned contract: shapes change with refactors, carry no schema name,
  no truncation metadata, no limitations field.
- `strata facts`/`reach`/`search`/`export`/`import`/`passes` expose
  store-level queries with their own ad-hoc output.
- Errors are human-readable strings; exit codes are inconsistent.
- Plugin `SUPPORTED_PAYLOADS` already anticipates
  `strata-query-result/1` (`plugin-payload-catalog.md`).

Without an envelope, every new consumer (LSP custom requests, graph
explorer, agent context bundles, plugins) will invent its own wrapper —
the exact integration debt the contracts exist to prevent.

## Decision (proposed)

### 1. Result envelope `strata-result/1`

Every structured command result is wrapped in a versioned envelope:

```json
{
  "schema": "strata-result/1",
  "command": "calls",
  "request": { "...": "normalized request parameters" },
  "snapshot": {
    "root": "…",
    "revision": "… | null",
    "config_fingerprint": "… | null",
    "variant": "… | null"
  },
  "status": "ok | partial | failed",
  "results": [ "…typed payload items…" ],
  "evidence": [ "…optional derivation/provenance links…" ],
  "limitations": [ "…known gaps for this run…" ],
  "coverage": { "…optional analyzed/unknown counts…" },
  "page": { "limit": 100, "returned": 42, "truncated": true, "cursor": "…" }
}
```

Field rules:

- `schema` is `strata-<surface>/<int>`; additive fields are allowed within
  a version, removals/renames require a bump.
- `status: partial` is used when some inputs failed but results exist —
  partial results are explicit, never silent (M6/R3).
- `limitations` carries the pass/producer limitation strings from
  `core::passes` plus frontend `UnsupportedConstruct` summaries.
- `page` is present whenever results can be truncated; `cursor` is
  opaque and deterministic for the same snapshot.
- `evidence` entries reference fact ids/entity keys/provenance — never
  embedded human text as the only form (contract §2 rule).

### 2. Per-command payload mapping (first slice)

**Implemented deviation:** `results` carries each command's existing `--json`
payload verbatim (the same shapes listed below, nested one level down)
rather than being normalized into per-item arrays up front. Per-command
payload shapes are versioned separately under the payload catalog
(`plugin-payload-catalog.md`); normalization to typed item arrays is a
follow-on once consumers exist. `page.cursor` carries the keyset
cursor on `strata facts` (`--cursor <id>` continues a `--limit` page;
the cursor is the last row's insertion id) and is unset elsewhere;
`page.truncated` remains the conservative `returned >= limit` signal.
`snapshot.revision` is populated from the enclosing git worktree
(`core::vcs`, `.git` metadata reads — omitted outside worktrees) and
`config_fingerprint` carries the hex `ProjectConfig::fingerprint` on
commands that discovered a `strata.toml`; `root` and `variant` are
populated where the command has them. `limitations` is
populated for `dataflow` (CFG assumptions + config/compile-command
provenance assumptions) and empty elsewhere. `export`, `import`,
`concepts --export`, and corpus baseline files intentionally bypass the
envelope — they are file/payload formats, not command results.

| Command | `results` payload | Notes |
|---|---|---|
| `scan` | `FileEntry` | already serde-ready |
| `symbols` | `Symbol` + file context | entity-key qualified names |
| `entities` | `semantic_entity`/`symbol`/`import` fact payloads | aligns with `strata-entities/1` |
| `dataflow` | analysis results + `diagnostic` facts | include `certainty`/assumptions |
| `calls`/`callers`/`callees`/`reach` | `CallEdge` / traversal nodes | `reach` adds depth/edge-count metadata |
| `facts` | `ExportedFact` rows | verbatim payloads |
| `search` | FTS5 hits with bm25 rank + snippet | rank is a score, label as such |
| `concepts`/`query` | classifications + `EntityLocation` evidence | `strata-entities/1` reuse |
| `diff` | `DiffEntry` records | include snapshot identities |
| `versions`/`deps` | version/dependency records | provenance included |
| `passes` | `AnalysisPass` records | already serde |
| `plugin list`/`run` | manifest summaries / plugin output | output is payload-defined |
| `build`/`cargo`/`cmake`/`meson`/`package`/`compile-commands`/`cmake-presets`/`generated` | native model serde | wrap native models until `BuildProject` lands, then migrate to `strata-build-model/1` |

### 3. CLI surface

- Standardize on `--format json|text` (default `text`); existing `--json`
  flags become aliases during a deprecation window, then removed.
  **Implemented 2026-12-11 (alias direction):** `normalize_format_args`
  in `cli/src/main.rs` rewrites `--format json`/`--format=json` to `--json`
  and drops `--format text`/`--format=text` before command dispatch, so
  every `--json` command accepts the `--format` spelling; `--json`
  remains supported (deprecation/removal deferred).
- Text output remains a renderer over the same structured results —
  never a separate code path (M1/Q3).
- Errors become structured objects: `{ "schema": "strata-error/1",
  "code": "<stable-snake-case>", "message": "…", "context": {…} }` with
  documented exit-code classes (usage / not-found / analysis-failed /
  internal). **Implemented 2026-12-11:** `core::error::ErrorEnvelope`
  (`ERROR_SCHEMA`, `ErrorClass` serialized kebab-case) is emitted on
  stderr by the `cli_error` helper for every `--json` command failure;
  `code` is a stable snake-case identifier assigned per failure site
  (`not_found`, `usage`, `parse_failed`, `analysis_failed`,
  `store_error`, `io_error`, `serialization_failed`, `internal_error`).
  Failures raised before `--json` is parsed (e.g. a malformed `--variant`
  value) and on commands without `--json` (`export`, `import`,
  `plugin run`) keep plain-text errors.

### 4. In-process query library

- Structured results are produced by an in-process query layer in
  `strata-core`/`strata-cli` lib that CLI, future LSP, UI, and plugins
  consume. The contract is transport-independent; a daemon/service is
  deferred until a concrete consumer needs one (M1/Q4).
- Plugin `strata-query-result/1` payload = the same envelope, so plugins
  can act as query transformers without a second schema.

## Alternatives considered

### Alternative 1: Keep per-command `--json` shapes, document them ad hoc

**Pros:** zero work now.
**Cons:** shapes track internal types; every consumer re-derives
truncation/limitations/status handling; guarantees integration debt.
Rejected — this is the status quo the contract exists to fix.

### Alternative 2: JSON:API / GraphQL-style generic envelope

**Pros:** ecosystem familiarity.
**Cons:** heavier machinery than needed; Strata's needs (bounded
traversal, evidence links, variants) are specific; a small purpose-built
envelope is easier to keep honest.

### Alternative 3: Wait for LSP/UI before defining result schemas

**Pros:** learn from real consumers.
**Cons:** CLI `--json` already exists and plugins already advertise
payloads; defining the envelope now is cheaper than migrating three
surfaces later. Consumers can still request additions additively.

## Consequences and trade-offs

### Positive consequences

- One envelope serves CLI, plugins, LSP custom requests, UI projections,
  and agent context bundles.
- `status`/`limitations`/`coverage` make partial failure and unknowns
  first-class in every output mode — direct evidence-first payoff.
- Pagination/truncation becomes uniform before large-result commands
  (facts, search, reach) hit corpus scale.

### Negative consequences

- Wrapping existing `--json` output is a real refactor across ~12
  commands; text renderers must be checked for parity.
- Envelope fields consumers don't need still cost bytes; acceptable at
  current scale.
- `cursor` pagination needs deterministic ordering guarantees per query —
  some queries (FTS5 rank) need explicit tie-breakers.

### Trade-offs

- Envelope-first means some fields (`coverage`, `evidence`) will be sparse
  until diagnostics/coverage work (contract §12) matures; they are
  optional/additive for that reason.

## Evidence or research links

- `docs/research/lsp-and-editor-integration.md` — LSP capability/query
  shape; structured results before UI.
- `docs/research/agent-facing-semantic-interfaces.md` — agent context
  bundles need citations, budgets, truncation metadata.
- `docs/planning/integration-contracts.md` §10, §14; mid-term M1/Q1–Q4;
  roadmap 2G/G1.
- `docs/decisions/plugin-payload-catalog.md` — `strata-query-result/1`.

## Assumptions and conditions

### Assumptions

- Most existing `--json` payloads are serde-serializable already (verified
  for the listed commands).
- Text renderers can be adapted to consume envelopes without behavior
  changes.

### Conditions for revisiting

- A consumer needs streaming/incremental results → envelope gains a
  streaming variant or protocol v2.
- Corpus-scale queries show pagination cursors inadequate → revisit with
  keyset-pagination design.
- The query surface grows into a service → transport binding added behind
  the same envelope.

## Related decisions

- [`plugin-payload-catalog.md`](plugin-payload-catalog.md)
- [`provenance-evidence-envelope.md`](provenance-evidence-envelope.md)
- [`canonical-build-model.md`](canonical-build-model.md)

## Evidence basis

Based on inspection of `cli/src/*.rs` `--json` output paths and
`core/src/plugin.rs` payload advertisement on 2026-12-09. Implemented
2026-12-11: `core::result` (`ResultEnvelope`, `SnapshotInfo`,
`ResultStatus`, `PageInfo`, `RESULT_SCHEMA`) wraps every `--json` stdout
payload in `cli/src/main.rs` and `cli/src/summaries.rs`; `strata-result/1`
is advertised in `plugin::SUPPORTED_PAYLOADS` (realizing the catalog's
`strata-query-result/1` row under the envelope's own schema name).
Implemented 2026-12-11 (same day): `core::error::ErrorEnvelope`
(`strata-error/1`) on stderr for `--json` command failures via the
`cli_error` helper in `cli/src/main.rs`, and the `--format json|text`
alias via `normalize_format_args`.
Implemented 2026-12-11 (same day, continued): `snapshot.revision`
is populated from the enclosing git worktree via `core::vcs`
(`.git` metadata reads, no subprocess) and `snapshot.config_fingerprint`
carries the hex `ProjectConfig::fingerprint` on commands that discovered
a `strata.toml`.
Implemented 2026-12-11 (same day, continued): keyset cursor
pagination for `strata facts` — `FactQuery::after_id` +
`FactStore::query_page` emit the last row id as `page.cursor` on full
pages; other paginated commands keep `cursor: null` until their orderings
are cursor-stable.
Deferred per the table above: per-command payload normalization.

## Last updated

2026-12-11
