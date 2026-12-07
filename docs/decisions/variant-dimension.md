# Decision: Variant Dimension for the Fact Store

**Status:** Accepted
**Date:** 2026-12-06

## Context and forces

The 2026-12-06 scaling audit (finding F1) identified that Strata had no model
for configuration variants: facts produced under one platform, feature set,
build type, or toolchain version could not be distinguished from facts
produced under another. `Provenance.configuration` exists but records only a
per-invocation Makefile-style override string — it is provenance metadata,
not a queryable dimension. The audit warned this is cheap to add now and
expensive once fact volume grows.

## Decision

Define a canonical `Variant` type in `strata_core::variant` and tag every
stored fact with the variant it was extracted under:

- `Variant` is a set of optional constraints: `platform`, `build_type`,
  `features` (sorted set), and `versions` (named tool/language versions).
  `Variant::agnostic()` constrains nothing and holds under every
  configuration.
- Variants serialize to a canonical JSON string (sorted keys, empty
  dimensions omitted), making equality and storage comparisons cheap and
  deterministic. `to_canonical_string`/`from_canonical_string` round-trip.
- The `facts` table gains a `variant TEXT` column, populated by
  `insert_with_variant`; `insert` tags facts as agnostic. Existing stores
  are migrated via `PRAGMA table_info` + `ALTER TABLE`.
- Queries: `query_by_type` returns all facts regardless of variant;
  `query_by_type_for_variant` filters by canonical variant string;
  `query_by_type_for_configuration` returns facts whose stored variant
  constraints are satisfied by a requested configuration via
  `Variant::allows`. Legacy NULL rows are treated as agnostic and match
  every configuration query.
- `Variant::merge` conjoins two constraint sets (union features, merge
  versions, reject scalar conflicts). `core::cfgexpr` parses Rust/Cargo
  `cfg(...)` predicates into positive variant constraints; Rust
  data-flow lowering uses it so `strata dataflow <file.rs> --db` tags
  each function's facts with the invocation variant merged with that
  function's `#[cfg]` gates (including enclosing item gates).
- `ExportedFact`/`export_facts`/`import_facts` and the CLI's
  `strata export`/`strata import` JSON carry the variant field, so
  export/import remains lossless. Older exports without the field import
  as agnostic.

Variant matching in the store has two modes: exact canonical-string
equality for `query_by_type_for_variant`, and constraint satisfaction for
`query_by_type_for_configuration` (a fact tagged `V` holds under
configuration `C` when every constraint in `V` is satisfied by `C`).

## Alternatives considered

- **Reuse `Provenance.configuration`:** rejected — it is free-form
  per-invocation metadata (e.g., `PROFILE=debug`), not a structured,
  comparable dimension, and mixing the two would corrupt provenance.
- **Enumerate variant combinations as separate fact types or databases:**
  rejected — combinatorial explosion; the audit explicitly recommended
  tagging instead.
- **Variant as a JSON column inside `data`:** rejected — filtering would
  require JSON extraction per row and variant would be entangled with the
  fact payload rather than being store-level metadata.

## Consequences and trade-offs

- Positive: facts can be partitioned by configuration without schema churn
  per variant; export/import stays lossless; migration is automatic.
- Negative: `query_by_type_for_variant` matches exact canonical variants
  only, and `query_by_type_for_configuration` still requires a concrete
  configuration `Variant` — aggregate queries such as "any linux build"
  across all feature sets are not supported. Automatic derivation is
  partial: Rust data-flow facts derive constraints from `#[cfg]`,
  `cfg_attr`-applied `cfg`s (the `cfg_attr` guard is not modeled; the
  applied `cfg`'s constraints are a sound under-approximation of when
  the item is absent), and inner `#![cfg]` attributes, while Go
  data-flow facts derive file-level constraints from `//go:build` /
  `// +build` lines (`frontends::go::build`; GOOS tags map to
  `platform`, other tags to `features`, `||`/`!`/unparseable
  expressions become opaque `go:build:` atoms), and C data-flow facts
  derive per-function constraints from enclosing
  `#if`/`#ifdef`/`#ifndef`/`#elif`/`#else` regions
  (`frontends::c::preproc`; `defined(X)`/`#ifdef X` map to bare macro
  atoms, negations and compound expressions to `c:if:` atoms), and Go
  `call_edge` facts derive variants by merging each edge's caller- and
  callee-file build variants (`CallEdge::variant`;
  `frontends::go_project`), with conflicting endpoint constraints
  yielding an unsatisfiable `go:build:` atom. Rust `call_edge` facts
  merge endpoint functions' `#[cfg]` variants
  (`rust::cfg::function_variant` looked up via `RustFile::function_node`
  by symbol range; conflicts yield `cfg:unsatisfiable`), and C
  `call_edge` facts merge endpoint functions' preprocessor-conditional
  variants (`CFile::variant_for` via `CFile::function_node`), and
  `concept_classification` facts carry per-entity variants via
  `cli::concepts::entity_variants` (Go file build variants; Rust
  per-function `#[cfg]` plus file-level `#![cfg]` via
  `rust::cfg::file_variant`; C per-function `c::preproc` variants).
  Python call edges and Python concept entities still rely on
  `--variant` or remain agnostic (Python has no
  conditional-compilation analog).
- Trade-off: exact queries are cheap string comparisons, while
  satisfiability queries scan the requested fact type and parse stored
  variants in Rust; an index on `variant` is the likely next step if
  cardinality grows.

## Evidence or research links

- Audit: `docs/audits/2026-12-06-scaling-architecture-review.md` (F1)
- Code: `core/src/variant.rs`, `core/src/cfgexpr.rs`, `core/src/fact_store.rs`, `frontends/src/rust.rs`, `frontends/src/rust/cfg.rs`, `frontends/src/go/build.rs`, `frontends/src/go/cfg.rs`, `frontends/src/c/preproc.rs`, `frontends/src/c/cfg.rs`, `cli/src/main.rs`

## Assumptions and conditions

- Assumes variant identity is fully described by the four dimensions;
  new dimensions can be added to `Variant` with a schema-compatible
  canonical-string change.
- Revisit if consumers need aggregate variant queries (e.g. all facts for
  a platform regardless of features) or if variant cardinality makes the
  `variant` column a selectivity problem — an index on `variant` is the
  likely next step.
