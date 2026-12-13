# Findings-lifecycle batch audit — comment facts, workarounds, findings --base forwarding, dossier (2026-12-13)

## Audit metadata

**Audit title:** Findings-lifecycle batch audit — `comment` fact family + `strata workarounds` (X18), `findings --base` option forwarding + `dead_store`/`tainted_use`/`null_use` premise links (X34/X27), `strata dossier` entity card (X43)

**Audit type:** Change-level audit

**Audit scale:** Change-level audit

**Auditor:** Devin

**Date:** 2026-12-13

**Scope:** Merged PRs #303 (`a47b6b7`) and #304 (`442eb36`): `Fact::Comment` variant plumbing (`core::fact_store`, `core::explain::fact_ref`), `cli::entities::attributed_comments` + comment-fact emission, `core::workarounds` + `cli::workarounds`, `cli::findings` `--variant`/`--profile`/`--definitions` forwarding to the `--base` analyze run, `cli::dataflow` premise links on three finding families, and the new `cli::dossier` command.

**Timebox:** Single session

## Context and objectives

**Why this audit?**
Agent-cadence trigger: every 3–5 completed roadmap items within a phase requires a scoped audit (`docs/development/agent-cadence.md`). This session batch completed four bounded increments (X18, X34 remainder, X27 remainder, X43 first slice).

**What are we trying to learn?**
- Does the new `comment` fact family round-trip cleanly and attribute entities sensibly?
- Do the new `derived_from` premise links resolve to facts that can actually exist?
- Are the new CLI surfaces (`workarounds`, `dossier`) consistent with sibling commands' error handling and resolution semantics?

**What triggered this audit?**
Cadence rule in `docs/development/agent-cadence.md` (3–5 roadmap items per scoped audit).

## Evidence inspected

**Files and directories:**
- [x] `core/src/fact_store.rs` — `Fact::Comment` variant, `provenance()`/`insert`/`deserialize_fact` arms, `inserts_and_queries_comment_facts` test, `index_columns` coverage check
- [x] `core/src/explain.rs` — `fact_ref` `Comment` arm (`{file_path}|{row}|{col}`), `positional_ref`/`resolve_links` scheme consistency vs `UseDefChain`/`ReachingDefinition` keys
- [x] `core/src/workarounds.rs` — `MARKERS` needle table, `contains_marker` boundary logic, `classify_text` whitespace normalization, `scan`
- [x] `core/src/dataflow.rs` — `use_def_chains` emission condition (chains only for defs reaching ≥1 use)
- [x] `cli/src/entities.rs` — `attributed_comments` block grouping, container/follower attribution, `COMMENT_ATTACH_GAP_ROWS`, entity-fact emission under variant merge
- [x] `cli/src/workarounds.rs` — `run`/`WorkaroundsOptions`, `--kind`/`--entity` filters, grouping output, tests
- [x] `cli/src/dossier.rs` — `resolve`/`edge_endpoints`/`entity_findings`/`entity_classifications`/`entity_variants`/`finding_line`, `run`, tests
- [x] `cli/src/findings.rs` — `--base` forwarding (`variant` default = base tree `[analysis] default_variant`), `AnalyzeOptions` wiring, request echo
- [x] `cli/src/dataflow.rs` — `dead_store`/`tainted_use`/`null_use` `provenance_with_links` arms
- [x] `cli/src/main.rs` — dispatch/usage wiring for `workarounds` and `dossier`, `findings --variant/--profile/--definitions` parsing
- [x] `core/src/entity.rs`, `cli/src/entities.rs` `SemanticEntity` emission — `file:` anchors live on `semantic_entity` facts, not `symbol` facts

**Documentation:**
- [x] `docs/decisions/workaround-comment-facts.md`, `docs/planning/capability-extensions.md` rows X18/X27/X34/X43, `docs/project-status.md`, `docs/repository-map.md` — claims match implementation

**Tests:**
- [x] `cargo build --workspace --all-targets`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check` — all green at merge
- [x] Smoke: `strata analyze` + `strata dossier`/`workarounds`/`explain` on `tests/fixtures/vertical-slice` — resolution, ambiguity listing, JSON envelope, and link resolution (`-> 1 stored fact(s)`) verified

**Coverage limits:**
- `attributed_comments` verified on synthetic `SemanticFile`s and one mixed-language fixture; per-frontend comment-range conventions (e.g., Python vs Rust doc comments) not exhaustively exercised.
- `--base` forwarding verified on a small fixture diff; variant/profile/definition forwarding to the base `analyze` covered by code review, not a dedicated integration test.
- Workaround marker recall on a real corpus unmeasured (no planted-marker fixture yet — X36 territory).

## Findings

### AUDIT-CLI-001 — `strata dossier` cannot resolve `file:` entity anchors

- **Finding:** `dossier::resolve` queries only `symbol` facts, but `file:{path}` canonical ids are carried by `semantic_entity` facts (`cli/src/entities.rs` emits `EntityKey::file(rel)` there; `symbol` facts cover `function:`/`class:`/`module:`/`use:` ids). `strata dossier <db> file:src/lib.rs` therefore fails with "no symbol matches" even though `Resolved.kind`'s `None` "anchor" path and the module docs anticipate anchor resolution. `module:` ids do resolve (they are `symbol` facts).
- **Affected area:** `cli/src/dossier.rs` (`resolve`)
- **Evidence:** `resolve` calls `store.query_by_type("symbol")` only (`cli/src/dossier.rs` ~line 59); `Fact::SemanticEntity { entity_id }` is emitted per file with `EntityKey::file(rel)` (`cli/src/entities.rs` ~line 300); `core/src/entity.rs` `EntityKind::File` serializes `file:`.
- **Type:** Observed gap
- **Impact:** Low — file-level dossiers are a plausible query; workaround is querying `semantic_entity` facts.
- **Status:** Resolved same-day — `resolve` falls back to `semantic_entity` facts for `file:`/`module:` anchors when no symbol matches (see commit on this branch).

### AUDIT-CLI-002 — `strata dossier` swallows call-edge query errors

- **Finding:** `callers_of`/`callees_of` results are taken via `.map_err(|e| e.to_string()).unwrap_or_default()`, so a store-level failure silently renders empty `callers`/`callees` sections while every sibling query in the same command (`entity_findings`, `entity_classifications`, `entity_variants`) propagates `cli_error`.
- **Affected area:** `cli/src/dossier.rs` (`run`, ~lines 374–381)
- **Evidence:** inspected `run` — the two edge queries are the only store reads whose errors are discarded.
- **Type:** Observed gap
- **Impact:** Low — masked failures produce misleading empty dossiers rather than an error.
- **Status:** Resolved same-day — edge queries now return `cli_error` on failure.

### AUDIT-CLI-003 — Workaround suppression needles match prose, miss no-space variants

- **Finding:** The suppression needle table is deliberately lexical but over- and under-matches: bare tool names (`checkstyle`, `nolint`, `noqa`, `nosonar`) hit any prose mention (e.g., "// checkstyle rules enforced in CI" → suppression hit), while common no-space directive spellings (`gofmt:off`, `fmt:off`, `eslint-disable` is covered but `eslint disable` prose forms are not distinguished from directives) are uncovered. Multi-word needles depend on whitespace normalization, so `pylint : disable` (space before colon) misses.
- **Affected area:** `core/src/workarounds.rs` (`MARKERS`, `classify_text`)
- **Evidence:** inspected needle table (~lines 63–97) and `contains_marker` boundary rules; module docs record the lexical-first-slice intent.
- **Type:** Observed gap (documented trade-off)
- **Impact:** Low — recall/precision tuning belongs with the X36 planted-marker corpus, which can measure both directions.
- **Status:** Open — accept as first-slice lexical behavior; revisit with corpus-measured precision (X36) or tighten to directive-shaped patterns (`//`-prefix + tool name + optional `:`/rule list).

### AUDIT-CLI-004 — `dead_store` premise links resolve to zero by construction

- **Finding:** `dead_store` facts link `derived_from` → `use_def_chain` at the definition position, but `use_def_chains` only emits a chain for definitions that reach ≥1 use (`uses_by_def` is built from reaching-definition results at use sites — `core/src/dataflow.rs` ~line 840). A dead store's definition reaches no uses, so no `use_def_chain` fact exists at that position even when the family is stored; `strata explain` will always report `-> 0 stored fact(s)` for these links. The in-code comment acknowledges the empty chain but not that the fact is absent entirely.
- **Affected area:** `cli/src/dataflow.rs` (`dead_store` store arm, ~line 612–628); premise scheme `core/src/explain.rs`
- **Evidence:** `use_def_chains` filter_map over `uses_by_def` (~line 850); `positional_ref("use_def_chain", ...)` emitted unconditionally on every `dead_store` fact.
- **Type:** Observed gap (latent — links are honest, just unresolvable)
- **Impact:** Low — explanation surfaces show a dangling link; no wrong results.
- **Status:** Open — options: drop the link for `dead_store`, link to a liveness/block-scoped premise instead, or teach `use_def_chains` to emit empty chains for dead defs (changes fact volume). Defer decision to the X27 remainder cleanup.

## Summary

The batch is in good shape: the `comment` fact family round-trips correctly, attribution logic is conservative (containment before doc-block attachment, `use` symbols excluded from followers), variant merging and replace-on-rerun invalidation reuse the existing entity-fact path, and `findings --base` forwarding mirrors `analyze`'s own variant-default semantics (`Some(agnostic)` ≡ `None` via `unwrap_or_default`).

Four low-severity findings recorded; two resolved same-day (AUDIT-CLI-001/002), two left open with documented follow-ups (AUDIT-CLI-003 pending X36 measurement, AUDIT-CLI-004 pending an X27-scheme decision).

## Recommendations

1. Keep AUDIT-CLI-003 open until the X36 mutation/planted-bug corpus can measure marker precision/recall on real comment text.
2. Resolve AUDIT-CLI-004 when the remaining X27 producers are wired — pick one premise scheme for negative-evidence findings (dead store, possibly unreachable block) rather than per-family improvisation.
3. Extend `dossier::resolve`'s anchor fallback to `build_target`/`build_command` canonical ids if build-entity dossiers become a use case (currently symbols + file anchors only).
