# Decision: Budgeted entity evidence bundles (`strata-bundle/1`)

**Status:** Accepted
**Date:** 2026-12-13

## Context and forces

Capability X40 (`docs/planning/capability-extensions.md`) asks for
self-contained, budgeted evidence bundles an agent or reviewer can
consume without re-querying the store: identity, call neighborhood,
findings with provenance, and concept evidence for one entity. The
dossier command (X43) renders the same evidence for humans; the bundle
is the machine-readable, export-stable form.

Constraints:

- Fact payloads must round-trip verbatim — bundles are evidence, so
  they reuse the `strata export` row shape (`cli::facts::
  exported_to_json`) rather than inventing a second serialization.
- Bundles must stay bounded on large stores: every section is capped
  (`--limit`, default 100, `0` unbounded) with `total`/`truncated`
  reported per section.
- Entity resolution must match `strata dossier`/`strata impact`
  (canonical id, `::`-suffix, unique leaf, `file:`/`module:` anchors).

## Decision

- **`strata bundle <facts.db> <entity> [--limit N] [--out FILE]
  [--json]`** emits a `strata-bundle/1` JSON document to stdout (or
  `--out`), bypassing the `strata-result/1` envelope like `export`/
  `import` — the document *is* the artifact.
- **Sections** under `facts`: `symbols`, `anchors` (`semantic_entity`),
  `callers`/`callees` (resolved `call_edge` rows), `possible_callers`/
  `possible_callees` (`call_candidate` hints), `findings` (all
  `FINDING_FACT_TYPES` rows for the entity's function-column names,
  tagged `{type, fact}`), `classifications`, `overrides`. Top-level
  `variants` unions the canonical variant tags observed on emitted
  rows (`{}` = agnostic).
- **`FactQuery` gains `caller`/`callee` exact-match filters** on the
  normalized `call_edge` endpoint columns so bundles stay index-backed
  instead of scanning every call edge. Exact match only: bundles
  resolve to canonical ids first, so the `::{suffix}` convention used
  by `callers_of` is unnecessary; edges with unresolved callees
  (`callee` NULL) never match, same as `callers_of`.
- **Deduplication** mirrors dossier: findings dedupe on
  `(fact_type, data)`; call candidates match on the payload's
  `caller`/`candidate` fields.
- **Limitations (first slice):** `call_candidate` matching scans the
  family (no endpoint index); `semantic_entity`/classification
  sections filter payload `entity_id`/`entity_id` fields in memory
  (no dedicated column); `derived_from` links are emitted verbatim —
  resolution to stored-fact counts remains `strata explain`'s job.

## Alternatives considered

- **Reuse `dossier` output**: rejected — text/`strata-result/1` rows
  are display summaries, not verbatim evidence; bundles need the
  export row shape for losslessness.
- **New `Fact → JSON` serializer**: rejected — the stored-payload
  serialization is intentionally private to `fact_store` (insert path)
  and duplicated serializers drift; `ExportedFact` rows already carry
  payload + provenance + variant verbatim.
- **Per-section cursors for huge sections**: deferred — `--limit 0`
  plus `total`/`truncated` covers the budgeted use case; pagination can
  layer on `query_page` later if needed.
