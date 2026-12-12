# Decision: CFG-Generic Uninitialized-Use Analysis (Capability X1 First Slice)

**Status:** Accepted
**Date:** 2026-12-12

## Context and forces

Capability catalog X1 (`docs/planning/capability-extensions.md`) calls
for definite-assignment / uninitialized-variable analysis. The catalog
estimated "per-language lowering ×8"; inspection showed the existing
`reaching_definitions` analysis already computes, per recorded use,
the set of definitions that may reach it — including the empty set.
A use with an empty reaching set on some path is exactly an
uninitialized (or not-yet-initialized) read under the analysis's
name-based variable identity, so the analysis can be implemented once
over `FunctionGraph`s and inherit all eight language lowerings for
free.

Constraints:

- Variable identity is by name only (documented limitation shared by
  every data-flow analysis); shadowing and same-named bindings in
  different scopes conflate.
- `reaching_definitions` is a may-analysis: "no def reaches" means
  *possibly* uninitialized; "no def may reach on any path" (empty
  intersection semantics are inverted here — a use is *definite* when
  every path lacks a reaching def, *possible* when some path lacks
  one) must be reported distinctly.
- Uses recorded inside Rust macro token trees are syntactic
  approximations (every identifier counts, for import tracking); they
  produce phantom uses that this analysis would report as definite
  findings. The `.`-field/`:`-field-name exclusions added to
  `is_variable_use` remove the dominant classes, but residual
  approximation noise remains (see Limitations).
- Results must carry provenance, stated assumptions, and explicit
  limitations, matching prior analysis decisions.

## Decision

`core::dataflow` gains `uninitialized_uses`, a forward may-analysis
derived from `reaching_definitions` results:

- For each recorded `VariableUse`, the reaching-definition result's
  `reaching` set is inspected. A use is reported when at least one
  reaching path carries no definition of that variable: **definite**
  when no path carries a def (reported as `uninitialized`),
  **possible** when some paths do and some do not (reported as
  `possibly uninitialized`).
- Only names defined somewhere in the function are reported —
  globals, imports, and type/field positions filtered by the
  lowerings never produce findings. Parameters are entry
  definitions, so parameter uses are covered.
- Findings persist as `uninitialized_use` facts
  (`Fact::UninitializedUse`: analysis/function/variable/use position/
  certainty/provenance, mirroring `null_use`) via the
  `dataflow.uninitialized-uses` pass (`PASSES`), run by
  `strata dataflow --analysis uninitialized-uses` and by
  `strata analyze --with-dataflow` under every non-`editor` profile.
- The Rust lowering's `is_variable_use` additionally excludes
  identifiers followed by `:` (struct-literal field names and labels
  inside macro token trees) and preceded by `.` (field/method names
  inside token trees — outside them they parse as `field_identifier`
  and never reach the check). Both exclusions are no-ops for real
  variable reads in Rust expression position.

## Alternatives considered

- **Per-language lowering ×8 (catalog estimate):** rejected — the
  CFG/use/def substrate is already language-generic; a bespoke
  lowering would duplicate `reaching_definitions` for no precision
  gain.
- **Must-analysis definite-assignment (all-paths-initialized):**
  rejected for the first slice — it answers the dual question (uses
  that are *safe*) and would miss the defect class (uses that may
  observe an uninitialized binding) the catalog item targets.
- **Suppress all token-tree-origin uses:** rejected — uses inside
  `assert_eq!`/`vec!`/`format!` are mostly real and needed by
  dead-store/unused-variable analyses; only the field-name/method-name
  approximations were cheap to exclude.

## Consequences

- All eight languages gain uninitialized-use findings with no
  per-language work; `ANALYSES` grows to seventeen entries.
- **Known noise (self-scan baseline ~188 findings / 80 workspace
  `.rs` files, 2026-12-12):** residual false positives trace to
  pre-existing lowering approximations, not the analysis:
  1. `?`-containing destructuring `let`s (e.g.
     `let (b, p) = parse_partial(rest)?;`) emit pattern uses at the
     binding sites and reaching definitions reports "no reaching
     definition" for the real bindings (defs missing or not
     propagated — undetermined which).
  2. Closures inside macro token trees are flat tokens: `|p|` params
     bind nothing and body uses land on the enclosing function,
     colliding with same-named outer bindings under name identity.
  3. Match-expression/scrutinee definition propagation gaps can
     leave `possibly uninitialized` findings on bindings that are
     in fact initialized on all modeled paths.
- Findings are heuristic leads, not defects: consumers should treat
  `uninitialized_use` facts like other may-analysis output — review
  before acting. Follow-up work should fix the lowering gaps above
  (they also affect `dead-stores`/`unused-variables` precision) and
  re-measure the self-scan baseline.
