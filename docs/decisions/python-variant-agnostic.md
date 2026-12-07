# Decision: Python Facts Remain Agnostically Variant-Tagged

**Status:** Accepted
**Date:** 2026-12-07

## Context and forces

Roadmap 2.7 tracks build-configuration → `Variant` derivation for every
fact producer. Rust (`#[cfg]`/`cfg_attr`/`#![cfg]`), Go (`//go:build`,
`// +build`, filename constraints), and C (`#if`/`#ifdef`/`#elif`/`#else`
regions) all derive per-entity or per-file variants statically.
Python was the only producer left: `python::cfg` data-flow facts,
`python_project` call edges, and Python concept entities are tagged
agnostic unless the caller passes `--variant`.

The question: does Python have a conditional-compilation analog worth
modeling, or should its facts stay agnostic?

## Decision

Python facts remain agnostically tagged. Python has no build-time
conditional-compilation mechanism: there is no preprocessor, no
`#[cfg]`-style attribute gating, and no filename-implied constraint
analogous to Go's `_linux.go` suffixes. Platform and version selection
in Python happens at *runtime* (`sys.platform`, `sys.version_info`,
`os.name`, `typing.TYPE_CHECKING`, environment markers in packaging
metadata), which is semantic evaluation over program state — out of
scope for the static CFG/symbol frontends that produce variants today.

Callers that analyze a Python project under a known configuration
(e.g. a specific platform or Python version) continue to supply it via
`--variant` / `analysis.default_variant`; the store's constraint
queries (`query_by_type_for_configuration`) treat agnostic facts as
holding under every configuration, which is the correct semantics for
unconditionally-evaluated Python code.

## Alternatives considered

- **Derive variants from `if sys.platform == ...` / `sys.version_info`
  guards:** rejected for now — this is path-sensitive semantic
  evaluation, not syntax-directed variant extraction, and belongs with
  future abstract-interpretation work (roadmap 2.2), not the variant
  dimension. A follow-up could revisit once expression-level analysis
  exists.
- **Model `typing.TYPE_CHECKING:` blocks as a `typing` feature
  variant:** rejected — `TYPE_CHECKING` is a runtime-false constant
  whose branches are still parsed and analyzed; treating it as a build
  variant would hide real code from analyses that should see it.
- **Tag all Python facts with a `python` version variant from
  `language_version` facts:** rejected — version facts describe the
  *declared toolchain*, not a per-fact extraction constraint; mixing
  the two would conflate provenance with semantics.

## Consequences and trade-offs

- Positive: closes the last variant-producer gap in roadmap 2.7 with
  no new machinery; agnostic tagging is semantically honest for
  unconditional Python code.
- Negative: Python facts produced under different runtime platforms
  cannot be distinguished unless the caller supplies `--variant`;
  `sys.platform`-gated code is analyzed as if all branches were live
  (the same approximation the CFG already makes for `if` statements).
- Revisit if a future analysis engine performs path-sensitive
  evaluation of `sys.*` guards — at that point platform/version
  variants could be derived for Python the way `#[cfg]` gates are
  derived for Rust.

## Evidence or research links

- Decision: [`variant-dimension.md`](variant-dimension.md) (variant
  model and existing producer coverage)
- Roadmap: [`../development/implementation-roadmap.md`](../development/implementation-roadmap.md) §2.7
- Handoff noting the gap:
  [`../reports/handoff-2026-12-07-phase2-increments.md`](../reports/handoff-2026-12-07-phase2-increments.md)

## Assumptions and conditions

- Assumes Python's lack of build-time conditional compilation remains
  true; packaging-level environment markers (`Requires-Dist ;
  sys_platform == ...`) describe install-time selection, not per-file
  extraction constraints.
