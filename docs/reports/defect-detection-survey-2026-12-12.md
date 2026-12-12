# Defect-Detection Capability Survey — 2026-12-12

## Context

The question asked: *which types of mistakes/errors/criticals can the
current and future Strata project find and explain?* The answer was
dispersed across the roadmap, near-term plan, decision records, and
`core/src` — there was no single catalog organized by detectable defect
class. This survey consolidates it into
[`../architecture/detection-capabilities.md`](../architecture/detection-capabilities.md)
and records the reasoning here.

## Scope

- **Included:** all shipped detection surfaces — the 15 data-flow
  analyses in `core::dataflow::ANALYSES`, diagnostic facts from the
  eight frontends and the build-model pass, concept classification,
  semantic diff, version/dependency/capability detection, variant
  conflict atoms, and the proposed D6/engine-portfolio/planning
  directions.
- **Excluded:** code changes (docs-only task), external prior-art
  research (already covered by
  [`../research/prior-art-open-source-projects.md`](../research/prior-art-open-source-projects.md)),
  and per-analysis precision audits (the 2026-12-09 self-analysis audit
  already covers false-positive classes).

## Method

1. Enumerated `core/src/dataflow.rs::ANALYSES`, the `Fact` enum in
   `core/src/fact_store.rs`, `core/src/diagnostics.rs`, and
   `core/src/profiles.rs` for the implemented surface.
2. Read roadmap §2.2, `near-term-phase-2.md` §2D (D1–D6),
   `analysis-orchestration.md`, `taint-analysis.md`,
   `interval-analysis.md`, `diagnostics-model.md`,
   `project-dreaming-synthesis.md`, and `long-term-vision.md` for the
   proposed surface.
3. Cross-checked the 2026-12-09 self-analysis audit for evidence of real
   findings vs. analyzer-limitation noise.

## Findings

### What Strata finds today

- **Syntax/structural errors:** parse errors, missing tokens, and
  unmodeled constructs as `diagnostic` facts across all eight
  frontends, plus build-model diagnostics.
- **Dead/suspicious code:** dead stores, unused variables/parameters,
  unreachable blocks, and dead branches — all must- or may-analyses
  over per-function CFGs, with documented noise mitigations.
- **Value reasoning:** constant propagation (incl. the file-local
  interprocedural constant-summary slice under `deep`/`corpus`
  profiles) and integer interval bounds with per-edge guard
  strengthening.
- **Null reasoning (first slice):** definitely-null uses
  (`null_use` facts); maybe-null and `Option` are out of scope.
- **Taint (documented subset):** uses depending on unmodeled
  definitions (`tainted_use`), bounded source sets, `call_context`
  sink attribution on all eight lowerings — uncertainty evidence, not
  vulnerability verdicts.
- **Architecture/change/ecosystem:** concept classifications with
  evidence chains and human overrides, semantic diffs, unresolved-call
  recording, version/capability/dependency facts, variant-conflict
  atoms, generated-code tagging.
- **Explanations of non-coverage:** `*_CFG_ASSUMPTIONS` provenance,
  `unknown`-severity diagnostics, unresolved edges, truncation flags.

### What it deliberately does not claim

No type-aware resolution, ownership/borrow checking,
uninitialized-variable or use-after-free detection, overflow findings
(interval bounds exist but no finding layer consumes them yet),
macro/template expansion fidelity, or any runtime evidence. Per
`evidence-first.md`, "could not determine" is never reported as "does
not happen."

### What the roadmap adds next

D6 order: resource/effect summaries → bounded symbolic execution;
plus deeper taint (source/sink vocabularies, sanitizers,
interprocedural), richer abstract interpretation (sign/bitvector
domains, narrowing, `!=` refinement, path sensitivity), maybe-null/
`Option` reasoning, and scoped variable identity as the precision
prerequisite. Beyond that, the engine portfolio (model checking,
theorem proving, statistical ranking) stays gated behind the evidence
substrate, and the dreaming synthesis catalogs finding classes
(semantic merge conflicts, test rot, hidden coupling, workarounds,
breakage surface) that remain uncommitted probes.

### Doc drift found and fixed

- `analysis-engines.md` still claimed taint `call_context` and
  interprocedural summaries were Rust-only; both are populated by all
  eight CFG lowerings as of 2026-12-12.
- `overview.md` evidence basis said "thirteen data-flow analyses";
  `ANALYSES` has fifteen.
- `near-term-phase-2.md` §2D "Current state" omitted
  null-analysis/interprocedural-summaries from the implemented list and
  still said "no analysis profiles" — `core::profiles` landed
  2026-12-12.

## Recommendations

- Use `docs/architecture/detection-capabilities.md` as the canonical
  answer to "what can Strata find"; update it when analyses or D6
  items land (same trigger as `analysis-engines.md`).
- When D6 items 5–6 (effect summaries, symbolic execution) are
  scheduled, extend the catalog's Proposed section rather than only
  the roadmap.
- The diagnostics v2 proposal (`rule_id`/`evidence`/`CoverageGap`) is
  the main gap between "findings" and "explainable findings at scale" —
  worth prioritizing before LSP/UI surfaces consume findings.
- Consider a periodic self-analysis rerun (the audit's long-term
  recommendation) now that capture/use-recording fixes landed, to
  measure the real false-positive rate of the finding classes.

## Evidence

- New doc: [`../architecture/detection-capabilities.md`](../architecture/detection-capabilities.md)
- Code: `core/src/dataflow.rs` (`ANALYSES`, `ConstValue::Null`,
  `TaintedUse`, `NullUse`, `DeadBranch`, `IntervalFact`),
  `core/src/fact_store.rs` (`Fact` variants, `Certainty`),
  `core/src/diagnostics.rs`, `core/src/profiles.rs`,
  `core/src/summaries.rs`
- Planning: `docs/development/implementation-roadmap.md` §2.2,
  `docs/planning/near-term-phase-2.md` §2D,
  `docs/planning/long-term-vision.md`,
  `docs/planning/project-dreaming-synthesis.md`
- Decisions: `evidence-first`, `taint-analysis`, `interval-analysis`,
  `branch-guards`, `analysis-orchestration`, `diagnostics-model`
- Audit: [`../audits/2026-12-09-self-analysis-audit.md`](../audits/2026-12-09-self-analysis-audit.md)

## Related documentation

- [`../architecture/analysis-engines.md`](../architecture/analysis-engines.md)
- [`../architecture/detection-capabilities.md`](../architecture/detection-capabilities.md)
- [`../reports/state-of-strata-2026-12-11.md`](state-of-strata-2026-12-11.md)

## Last updated

2026-12-12
