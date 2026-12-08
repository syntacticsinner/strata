# Decision: Versioned Concept Definition Files (TOML)

**Status:** Accepted
**Date:** 2026-12-08

## Context and forces

`docs/architecture/concepts.md` calls for concept definitions to be stored
as versioned data with evolvable test suites, but until now the only
concept catalog was `core::concepts::builtin_definitions()` — in-code
rules that users cannot extend, version, or diff. Roadmap item 1.8
recorded "concept definitions are in-code rather than versioned data
files" as a limitation, and the per-project-config decision
([`per-project-config-file.md`](per-project-config-file.md)) explicitly
reserved "config-defined concepts" for a later increment.

Forces:

- Definitions are untrusted input from analyzed repositories; parsing
  must be defensive and must never execute code.
- Every classification already carries provenance; the definition's
  origin must be recorded so "which rule produced this verdict" stays
  answerable.
- The predicate vocabulary is fixed (`core::concepts::Predicate`); the
  file format must map onto it exactly, with no expressive escape hatches
  that would fork the semantics.
- `toml` and `serde` are already workspace dependencies.

## Decision

Concept definitions can be loaded from TOML files via
`core::concept_file` and the `--definitions <path>` flag on
`strata concepts` and `strata query` (repeatable; each path is a `.toml`
file or a directory whose direct `*.toml` children load in sorted
order).

- **Format:** top-level `name` (required, non-empty), `version`
  (default 1), `applies_to` (required list of entity-kind strings),
  `min_supporting` (required), and optional `required`/`supporting`/
  `counterevidence` predicate lists plus `source_links`/`assumptions`.
  Each predicate is a table tagged by `op` (the `Predicate` variant name
  in snake_case) with the variant's payload field (`pattern`, `kind`,
  or `predicates` for `any`). Unknown keys and unknown `op`s are hard
  errors (`deny_unknown_fields` + serde's variant checking) so typos in
  hand-edited rules fail loudly.
- **Composition:** file definitions are *additional* to the built-in
  catalog — builtins always apply. Concept names must be unique across
  the combined set; a file redefining a builtin or another file's
  concept is an error, never a silent override.
- **Provenance:** the definition file's path is appended to the
  definition's `assumptions`, which `evaluate` copies into each
  classification's provenance — so stored `concept_classification` facts
  record which file produced them.
- **Storage:** `concept_classification` facts already key on
  `(concept, concept_version)`, so file-defined concepts persist and
  invalidate (`delete_for_source` on the repo scope) with no schema
  change.

## Alternatives considered

### Alternative 1: JSON or YAML definition files

JSON lacks comments; YAML adds a parser dependency and type-coercion
footguns (same reasoning as `per-project-config-file.md`). TOML is
already a dependency and nests predicate lists cleanly.

### Alternative 2: Definitions inside `strata.toml` (`[concepts.*]`)

The project config could declare concept paths or embed definitions.
Rejected for v1: `strata.toml` is discovered per analyzed repository and
warns on unknown keys; concept files deserve their own versioned,
directory-friendly format decoupled from scan config. A
`[concepts] definitions = [...]` key remains a possible later addition.

### Alternative 3: File definitions replace the built-in catalog

A `--no-builtin` flag or replace-on-same-name semantics would let users
fully control classification. Rejected: silent overriding of builtins
makes provenance ambiguous (a `data-transformer` verdict could come from
code or a file). Users who want different behavior can define a
*differently named* concept; duplicates are errors.

### Alternative 4: Datalog/expressive rule language

`docs/architecture/concepts.md` envisions richer definitions
(relationships, scope conditioning, test suites). Deferred: the current
predicate vocabulary covers the implemented evidence model; a richer
language should be designed against real definition needs, per the
roadmap's "gain experience first" posture.

## Consequences and trade-offs

### Positive consequences

- Concepts become versioned, diffable data files — the prerequisite for
  the "evolvable concept definitions" and per-concept test suites the
  architecture describes.
- Projects can ship their own concept catalogs without recompiling
  Strata; `--definitions <dir>` loads a whole directory.
- Strict parsing (required keys, denied unknowns) keeps rule files
  honest; every predicate maps 1:1 onto tested `Predicate` semantics.

### Negative consequences

- The TOML predicate DSL is less ergonomic than code for deeply nested
  `any` groups, and every new `Predicate` variant needs a matching
  `PredicateSpec` arm (a compile-enforced pairing today).
- File definitions cannot express anything the in-code predicates
  cannot; richer concepts still need engine work.
- Builtins cannot be overridden or disabled; a project stuck with an
  unwanted builtin verdict has no recourse yet.

### Trade-offs

- Strict errors over warn-and-skip: a malformed rule file fails the whole
  command rather than silently dropping a concept.
- Non-recursive directory loading keeps discovery predictable; nested
  concept directories are not descended into.

## Evidence or research links

- Architecture: [`../architecture/concepts.md`](../architecture/concepts.md)
  ("Evolvable concept definitions", "Versioned definition storage")
- Implementation: `core/src/concept_file.rs`,
  `core/src/concepts.rs` (owned predicate payloads),
  `cli/src/concepts.rs` (`load_definitions`),
  `cli/src/main.rs` (`--definitions` on `concepts`/`query`)
- Related decisions: [`per-project-config-file.md`](per-project-config-file.md)
  (reserved config-defined concepts), [`evidence-first.md`](evidence-first.md)

## Assumptions and conditions

### Assumptions

- The `Predicate` vocabulary is expressive enough for v1 file-defined
  concepts; file rules are thin data over tested semantics.
- Definition files are small; whole-file `toml::from_str` parsing
  suffices.
- `strata diff` continues to classify with the built-in catalog only;
  file-defined concepts do not yet participate in semantic diffs.

### Conditions for revisiting

- If users need to override/disable builtins, add an explicit
  replace/disable mechanism rather than relaxing the duplicate check.
- If `strata.toml [concepts]` lands, reconcile discovery precedence
  (CLI flag > project config > none) and bump `schema_version` if the
  format changes.
- If the predicate vocabulary grows, consider generating `PredicateSpec`
  from `Predicate` or moving both to a single serde-annotated enum.

## Evidence basis

Format and composition choices are new to Strata; they extend the
existing TOML/serde stack and the evidence-first provenance model.
Implemented 2026-12-08 with unit tests covering parsing, predicate
conversion, error cases, directory loading, end-to-end classification on
the vertical-slice fixture, and duplicate-name rejection.

## Last updated

2026-12-08
