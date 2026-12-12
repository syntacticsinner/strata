# Change-Level Audit — F2 data-flow evidence predicates + JS `new` CallRecord

**Audit type:** Change-level (session batch)
**Audit scale:** Change-level
**Auditor:** Devin (autonomous work session)
**Date:** 2026-12-12
**Scope:** PR #267 (`5a3de36` — JS/TS `new_expression` CallRecord) and PR #268
(`7604a90` — `dataflow_evidence` predicate, `EntityProfile::dataflow`,
`DataflowEvidence` store loader, predicate vocabulary v4).
**Cadence trigger:** every 3–5 completed roadmap increments — the
`d4-consumer-v3` audit covered PR #265 and the DF-005/DF-006/v3 increments
(now PR #266); these two PRs complete the unaudited tail of that batch.

## Context and objectives

Verify the F2 data-flow evidence path (2F/F2 vocabulary v4) — persisted
analysis-finding counts flowing from the fact store into concept
profiles — and the JS/TS `new_expression` CallRecord fix for correctness,
convention fit, and doc accuracy.

## Evidence inspected

- `core/src/concepts.rs` — `EntityProfile::dataflow`,
  `Predicate::DataflowEvidence`
- `core/src/concept_file.rs` — `PredicateSpec::DataflowEvidence` TOML op,
  `PREDICATE_VOCABULARY_VERSION` = 4, version-gate tests
- `cli/src/concepts.rs` — `DataflowEvidence`, `DATAFLOW_FINDING_FAMILIES`,
  `fact_source_rel`, `load_dataflow_evidence`, `build_profiles` /
  `classify_repository` / `query_repository` / `export_entities` wiring
- `cli/src/main.rs` — `concepts`/`query` `--db` arms (store opened once,
  evidence loaded pre-classification, overrides post-classification)
- `cli/src/analyze.rs` — `--with-dataflow` moved before the concepts pass
- `cli/src/dataflow.rs` — `provenance.producer = analysis name`,
  `delete_for_source` replace-on-rerun scope
- `frontends/src/js/cfg.rs` — `new_record`, `collect_calls` descent,
  `is_bare_call`/`rhs_is_call` exclusion
- All eight `*/cfg.rs` `build_function` name assignments — graph names
  are leaf names, matching the evidence loader's `rsplit("::")` leaf
  extraction
- `core/src/entity.rs` — qualified-name rendering (context for leaf
  matching)

## Findings

### AUDIT-CONCEPT-002 — dataflow_evidence counts can double-count findings stored under different provenance source spellings

- **Finding:** `load_dataflow_evidence` counts every fact row returned by
  `query_by_type_for_configuration` for the five finding families. Rows
  are deduplicated only by replace-on-rerun, which scopes deletion to
  `producer` + exact `provenance.source` string
  (`FactStore::delete_for_source`, `cli/src/dataflow.rs`). The same
  file's findings stored under *different source spellings* — e.g. a
  per-file `strata dataflow src/foo.rs --db f.db` run (relative source)
  followed by `strata analyze . --db f.db --with-dataflow` (absolute
  source) — survive as separate rows, both canonicalize to the same
  repo-relative path in `fact_source_rel`, and both increment the same
  `(file, function leaf, family)` counter. A concept gating on
  `dataflow_evidence min = 2` can then match on what is really one
  finding recorded twice.
- **Affected area:** `cli/src/concepts.rs`
  (`load_dataflow_evidence`, `fact_source_rel`);
  `cli/src/dataflow.rs` (producer/source provenance);
  `core/src/fact_store.rs` (`delete_for_source` exact-source scope).
- **Evidence and locations inspected:** counting loop at
  `cli/src/concepts.rs` (`load_dataflow_evidence`); source recorded as
  `path.display().to_string()` verbatim in `cli/src/dataflow.rs`
  (`provenance.source`); `delete_for_source` matches the source string
  exactly or as a directory prefix — `src/foo.rs` and
  `/abs/repo/src/foo.rs` are different scopes; `fact_source_rel`
  canonicalizes both spellings to the same `rel` key, collapsing the
  distinction at count time.
- **Impact and likelihood:** Impact Low — evidence counts are hints for
  concept verdicts, not proofs; `min = 1` (the default) is unaffected,
  and inflated counts only matter for higher thresholds or
  count-sensitive future predicates. Likelihood Medium — mixed
  per-file `strata dataflow --db` and `strata analyze --db` usage of one
  store is a documented workflow.
- **Confidence:** Medium-High — traced through code; not reproduced
  end-to-end (would need a scratch store with both spellings).
- **Type:** Observed gap (latent)
- **Recommended action:** Dedupe at load time — key counts on
  `(rel_source, function, family, position)` (fact payloads carry
  `row`/`col`/block positions for most families) or collapse identical
  `(family, rel, leaf, payload)` rows before counting. Alternatively
  document that evidence counts are per-fact-row, not per-distinct-
  finding. Revisit if count-sensitive predicates land.

### Verified — no finding

- **`new_record` coverage and descent:** `collect_calls` pushes a
  `CallRecord` for every `new_expression` and still recurses into
  children, so nested calls in constructor arguments and nested `new`s
  are recorded; `method = false`, `receiver = None`, args keep
  positional `Option<Expr>` alignment like `call_record`. Verified the
  walk structure at `frontends/src/js/cfg.rs` (`collect_calls`).
- **`rhs_is_call` exclusion is correct:** `new K(t)` records a
  `CallRecord` (taint `call_context` sinks, call-site evidence) while
  `is_bare_call` stays `false`, so the interprocedural const-prop
  consumer cannot seed a `new` result from a plain function's `Const`
  return — matching the AUDIT-DF-006 `rhs_is_call` contract. Regression
  test `new_expression_records_call_record` asserts both halves.
- **`DataflowEvidence` variant semantics:** facts are read through
  `query_by_type_for_configuration`, so only rows whose variant
  constraints the invocation variant satisfies contribute; agnostic
  (NULL-variant) rows match every configuration — consistent with the
  rest of the store's variant model. `strata query` uses
  `configured_variant` (the command has no `--variant` flag); `concepts`
  and `analyze` use the same variant resolution as fact storage.
- **Function-key matching:** all eight lowerings set `FunctionGraph.name`
  to the leaf callable name (`compute` for `Widget::compute`, method
  leaf names for Java/C++), and `load_dataflow_evidence` keys on
  `rsplit("::")` leaf — matching `build_profiles`' `(rel, sym.name)`
  lookup where `sym.name` is the leaf symbol name. Same-named functions
  in one file merge counts — documented limitation, mirrors call-edge
  evidence.
- **File-entity aggregation:** `files` sums every function's counts
  including entity-less deferred contexts (`<lambda@…>`/
  `<closure@…>`/`<func_literal@…>` names never match a symbol key but do
  count toward the file total) — intended per the doc comment.
- **`export_entities` exclusion:** export passes
  `DataflowEvidence::default()` — documented: `strata-entities/1` is a
  source-level snapshot with no store consulted.
- **Analyze ordering:** moving `run_dataflow` before the concepts pass
  is required for same-run evidence and is safe — the data-flow pass is
  per-file CFG work with no dependency on call-graph or concept passes;
  `run_callgraph` still runs after concepts as before.
- **Vocabulary gating:** `PREDICATE_VOCABULARY_VERSION` bumped to 4;
  `dataflow_evidence` parses only in v4 files and `min` defaults to 1;
  definition `version` above `CONCEPT_DEFINITION_VERSION` is still
  rejected at parse time.
- **CLI wiring:** `concepts --db` opens the store once and shares it for
  evidence (pre-classification) and `store_classifications`/overrides
  (post-classification); error paths return `strata-error/1` via
  `cli_error`. No behavior change for `--db`-less runs (empty evidence,
  predicates never match — documented).

## Coverage limits

- Did not re-run the workspace test suite; relied on PR CI (all checks
  green) plus targeted code reading.
- Did not exercise `strata analyze --with-dataflow` + `concepts --db`
  end-to-end on a multi-variant store; the double-count finding is
  code-traced, not reproduced.
- `concept_suite` dataflow-map plumbing reviewed only via the diff
  (test-facing surface).

## Recommended follow-ups

1. Resolve AUDIT-CONCEPT-002 at leisure — low impact; a dedupe key or a
   doc note on count semantics suffices.
2. Consider whether `dataflow_evidence` should expose per-family fact
   *positions* later if count-sensitive concepts need precision.

## Last updated

2026-12-12
