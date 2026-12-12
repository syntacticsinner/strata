# Decision: Variant-Differential Findings — `strata findings --variant-diff` (Capability X6)

**Status:** Accepted
**Date:** 2026-12-12

## Context and forces

Capability catalog X6 (`docs/planning/capability-extensions.md`) calls for
*variant-differential analysis*: the same code under different
configuration produces different facts — a `#[cfg]`-gated null use or a
platform-specific dead branch should be visible as
configuration-conditional, not silently merged. The variant dimension
(`decisions/variant-dimension.md`) already tags every stored fact with a
canonical variant constraint, and data-flow producers record per-function
variants (`#[cfg]`, `//go:build`, C preprocessor conditionals).

Constraints:

- The catalog's stated hard dependency is "per-variant scheduler runs" —
  re-running analyses once per configuration. That machinery does not
  exist; the first slice must work over *already-stored* variant tags.
- Findings already have stable identity (`FindingKey`,
  `decisions/finding-baselines.md`); the differential reuses it rather
  than inventing a second identity model.
- Output is a report, not a gate: conditional findings are information
  about configuration sensitivity, not CI failures.

## Decision

`FactStore::query_by_type_with_variants` returns each fact paired with
its stored canonical variant string (`None` for pre-variant rows,
treated as agnostic). `core::findings::variant_diff` groups finding
keys by variant and classifies each key:

- **shared** — present under every variant observed on finding facts
  (configuration-insensitive);
- **conditional** — absent under at least one observed variant, with
  `present_under`/`absent_under` canonical variant lists.

`strata findings <facts.db> --variant-diff [--type T]... [--function F]
[--json]` prints per-variant instance counts plus the conditional
listings. Presence (not multiset count) drives the differential —
duplicate instances under one variant do not change classification.
The mode is mutually exclusive with `--record`/`--baseline`/`--compare`/
`--sarif`.

## Alternatives considered

- **Per-variant scheduler runs** (the catalog's probe): deferred —
  requires enumerating satisfiable variant combinations and re-running
  analyses per combination; the stored-variant slice answers "which
  recorded findings are config-dependent" without it.
- **Diffing raw facts instead of findings:** rejected for the first
  slice — evidence/summary facts dominate volume and their
  config-sensitivity is expected; the actionable signal is in finding
  families.
- **New `strata variants` command:** rejected — `findings` already owns
  finding identity, filters, and the result envelope; a flag keeps one
  surface.
- **CI-gate exit semantics** (nonzero on conditional findings):
  rejected — conditional findings are not defects; gating belongs to
  `--baseline`/`--compare`.

## Consequences

- `#[cfg]`-heavy codebases can see which findings only fire under
  specific configurations — e.g. a `null_use` present only under
  `{"features":["unsafe-libs"]}` is a config-coverage signal, not noise.
- Single-variant stores report everything as shared; the mode is a
  no-op until producers record multiple variants (Rust/Go/C
  `#[cfg]`/build-tag/preprocessor variants already do).
- `FindingKey`'s documented variant-agnostic collapse
  (`core::findings` limitations) is now complemented, not changed:
  baselines still diff the collapsed multiset.

## Limitations

- Differential is over *recorded* variants only — a configuration never
  analyzed cannot appear in `absent_under`.
- `absent_under` lists variants observed on *any* finding fact, which
  may be narrower than variants present on non-finding facts.
- Presence-based: a finding occurring twice under one variant and once
  under another is still "shared"; count-sensitive differentials are a
  possible follow-up.
