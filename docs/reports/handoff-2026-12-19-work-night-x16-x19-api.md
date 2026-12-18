# Handoff — Work/Night Session: X16 Attributes, X19 Visibility Arc, `strata api`

**Date:** 2026-12-19
**Session type:** `work` / `night` (large multi-item batches per round)
**Status:** Complete — all rounds landed on `main`; scope for cheap
slices is again thinning, next session should pick `plan`/`research`
or a gated remainder.

## Task Summary

**What was the task?**
Autonomous `/kickoff work night` session: select, implement, verify,
and PR successive capability-catalog batches until a stop condition,
applying cadence artifacts (batch audits) at their triggers.

**What did you accomplish?**
Six PRs merged this session, all CI-green:

- **#392 `a0aaeff`** — X16/X2 attribute-marked test roots:
  `Symbol::attributes` (`SEMANTIC_SCHEMA_VERSION` 5→6,
  `CACHE_FORMAT_VERSION` 11→12), Rust `#[...]` attrs + inherited
  `#[cfg(test)]`-family gates via `test_gates`, Python decorators,
  Java annotations; `Fact::SymbolAttribute` family;
  `deadcode`/`testimpact` treat `is_test_marker_attribute` matches as
  entry-point roots.
- **#393 `e86ccec`** — X19 visibility first slice:
  `Symbol::visibility` canonical vocabulary (`public`/`protected`/
  `package`/`restricted`/`private`, schema 6→7, cache 12→13) across
  all eight frontends; `Fact::SymbolVisibility` family; `deadcode`
  roots `public`/`protected`; decision `symbol-visibility.md`.
- **#394 `1d84b9d`** — `strata api <facts.db>` command
  (`cli/src/api.rs`): visibility-surface listing with
  `--entity`/`--visibility` filters, offset pagination,
  `strata-result/1` envelope.
- **#395 `27cb2f7`** — audit-found doc fix: `api --visibility` label
  vocabulary corrected.
- **#396 `8566d75`** — cadence audit of #392–#394
  (`docs/audits/2026-12-19-prs392-394-x16-x19-batch-audit.md`): no
  defects, four observations; findings-index updated + sources list
  backfilled with missing prs385-387 entry.
- **#397 `71e3aff`** — X19 remainder: `strata api --variant JSON`
  filter + per-row variant column (`Variant::allows` direction);
  Java JLS implicit-visibility defaults (interface/annotation
  members + enum constants → `public`, class/enum/record members +
  top-level → `package`); C++ access-specifier tracking with
  class-key defaults (`class`→`private`, `struct`/`union`→`public`).

**Status:** Complete.

## What You Inspected

- `core/src/semantic_model.rs` — attributes/visibility fields,
  `is_test_marker_attribute`, `cfg_predicate_requires_test`
- `core/src/fact_store.rs` — new fact-family serialize/deserialize
  arms, `query_by_type_with_variants`, `insert_with_variant`
- `core/src/deadcode.rs`, `core/src/testimpact.rs` — root scans,
  function-kind universe scoping
- `frontends/src/{rust,python,java,go,cpp,ts,js,c}.rs` — per-language
  attribute/visibility extractors
- `cli/src/{api,entities,workarounds,page,main,lib}.rs` — command
  conventions (envelope, `Page`, `cli_error`)
- `docs/decisions/symbol-visibility.md`, `capability-extensions.md`

## What You Changed

Files actually changed across the six squash commits (see `git show`
per PR for exact lists): `core/src/{semantic_model,fact_store,
deadcode,testimpact,explain,cache}.rs`, `cli/src/{entities,api,
main,lib}.rs`, all eight `frontends/src/*.rs`, and docs
(`capability-extensions.md`, `project-status.md`,
`repository-map.md`, `docs/decisions/{symbol-visibility.md,
dead-code-entry-points.md,README.md}`, `docs/audits/`).

New files: `cli/src/api.rs`, `docs/decisions/symbol-visibility.md`,
`docs/audits/2026-12-19-prs392-394-x16-x19-batch-audit.md`.

## Resume State

- Active task: none — session ended at a clean `main` boundary.
- Next action: pick the next batch per `agent-kickoff-prompt.md`.
  Cheap ungated slices are thinning; recommended next session type is
  `plan` or `research` (per prior handoff's guidance, still valid).
- Session item count since last audit: #395–#397 (3 items) — next
  audit trigger at 3–5 landed items, so the next session should
  audit early or fold #395–#397 into its first batch audit.

## What Remains

- **X16 remainder:** `Fact::Reference` lacks enclosing-function
  attribution — reference-fact joins (test→reference, impact
  consumers) need a producer/fact-schema change; pytest-fixture and
  per-language test conventions deferred.
- **X19 remainder:** member-visibility inheritance (interface
  implementors, C++ `using` members), `pub use` re-export surface
  (Rust `Use` symbols already record `public` via `rust_visibility`
  — `strata api` lists them today; a `--kind` filter would separate
  re-exports), per-variant API diffs.
- **Audit observations not yet addressed:**
  `cfg_attr(..., cfg(test))` applied gates unrecognized by
  `is_test_marker_attribute`; `#[cfg(test)]` descendant helpers
  appear as testimpact coverage roots (noise).
- **X12 payload bindings/user enums, X9 error idioms, X21 symbolic
  execution, X28/X30 remainders, roadmap 4.4 sandboxing** — all
  gated/deep; unchanged from prior handoff.

## Where to Look

- Start here: `docs/planning/capability-extensions.md` rows X16/X19;
  `docs/decisions/symbol-visibility.md` (amended twice this session).
- Key code: `core/src/semantic_model.rs` (`is_test_marker_attribute`,
  visibility vocab doc), `core/src/fact_store.rs` (`symbol_attribute`/
  `symbol_visibility` arms ~`:1740-1772`, `:4065-4118`),
  `core/src/deadcode.rs` (`attribute_roots`/`visibility_roots`),
  `cli/src/api.rs`, `frontends/src/cpp.rs` (`cpp_visibility`,
  `access_label`), `frontends/src/java.rs` (`java_visibility`,
  `java_default_visibility`).
- Audit report: `docs/audits/2026-12-19-prs392-394-x16-x19-batch-audit.md`.

## Verification Performed

```bash
cargo fmt --check && cargo build && \
cargo clippy --workspace --all-targets -- -D warnings && \
cargo test --workspace
```

All green before each PR (≈1300+ tests); CI green on all six PRs.

## Uncertainty

- C++ `access_specifier` handling verified against tree-sitter-cpp
  0.23.4 parse output for the common cases; exotic layouts (access
  labels inside nested/templated bodies, `enum class` bodies) follow
  the same ancestor logic but lack dedicated tests.
- `strata api --variant` uses `Variant::allows` in the
  `query_by_type_for_configuration` direction — verified by unit
  test, but real multi-variant stores were not exercised end-to-end.

## Commits

```
71e3aff feat(entities): X19 remainder — api --variant, Java/C++ visibility defaults (#397)
8566d75 docs(audits): PRs #392-#394 batch audit (#396)
27cb2f7 docs(cli): correct api --visibility label vocabulary (#395)
1d84b9d feat(cli): strata api command — symbol_visibility API surface (X19) (#394)
e86ccec feat(entities): symbol visibility + public/protected dead-code roots (X19) (#393)
a0aaeff feat(entities): symbol attributes + attribute-marked test roots (X16/X2) (#392)
```

Branch: `main` (all work merged via PR; no open branches).
