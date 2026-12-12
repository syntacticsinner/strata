# Decision: Analysis orchestration contract and first interprocedural summary

**Status:** Proposed
**Date:** 2026-12-09

## Context and forces

`core::passes` now defines the pass-metadata contract (`AnalysisPass`:
name/version, inputs, outputs, scope, precision, assumptions, advisory
resource budget, cache-key inputs, invalidation dependencies, determinism,
limitations) with the in-process `PASSES` registry covering all current
analyses — exposed via `strata passes`. What does not exist: a scheduler
that orders/caches/invalidates passes, stable function identity inside CFGs
(roadmap D2), and any interprocedural analysis (D4). Mid-term M5/P2–P4 and
contract §11/§6 define the target shape.

The near-term plan requires the *contract* before the scheduler, and one
bounded interprocedural summary with explicit uncertainty before deeper
engines (LT4 ordering: unused/unreachable → taint → bounded interprocedural
→ abstract interpretation…).

## Decision (proposed)

### 1. Orchestration contract (in-process first)

- **Pass graph:** `PASSES` gains explicit `depends_on` edges (pass names)
  alongside the existing `invalidation_deps`. The scheduler topologically
  orders passes; cycles are a contract error, not a runtime surprise.
  *(First slice landed 2026-12-12: `AnalysisPass::depends_on` plus
  `core::passes::pass_order`/`order_passes` (Kahn topological sort,
  `PassGraphError::{UnknownDependency,Cycle}`); the only edge today is
  `concepts → entities`, matching the existing `producer=entities`
  invalidation coupling. `strata passes` text/JSON expose the field.)*
- **Profiles:** named selections, not a fast/slow toggle —
  `editor` (low latency, partial results), `cli` (balanced),
  `ci` (reproducible/baseline-comparable), `corpus` (max measurable
  coverage), `deep` (expensive on-demand). Profiles select pass sets,
  precision, caching, and budgets explicitly and are recorded in fact
  provenance (`configuration` or a dedicated field — decide at
  implementation).
  *(First slice landed 2026-12-12: `core::profiles` defines the five
  profiles; `strata analyze --profile <name>` selects the profile's
  `--with-dataflow` analysis set — only `editor` narrows today — and
  records `analysis-profile=<name>` in fact provenance `configuration`.
  Pass-set/precision/budget selection and the scheduler remain open.)*
- **Execution:** a dependency-aware in-process runner that (a) checks the
  content-addressed caches declared by `cache_key_inputs`, (b) runs passes
  in dependency order, (c) records per-pass status (`ok`/`skipped`/
  `failed`/`budget-exceeded`) as structured diagnostics, (d) supports
  cancellation between passes. No distributed scheduler; the contract is
  deployment-independent.
- **Invalidation:** pass facts are deleted/recomputed per the existing
  producer+source(+variant) scoping; `depends_on` determines *ordering*,
  `invalidation_deps` determines *deletion scope* — keep them distinct.

### 2. CFG identity prerequisite (D2, minimal slice)

*(Landed 2026-12-12: `FunctionGraph::function_id` carries the canonical
`EntityKey` id — `function:{file}::{qualified}` — stamped by
`FunctionGraph::assign_function_id` in all eight CFG lowerings;
`interprocedural_summaries` propagates it as `InterproceduralSummary::entity`
into `function_summary` fact payloads and `--json` output. Statement/
expression identity is positional `(block, statement, def)` — documented
as the stability guarantee in `core::dataflow`'s module docs (2026-12-12);
`FunctionGraph::deferred` now marks entity-less contexts structurally
(AUDIT-DF-005). Scoped variable identity and result source ranges remain
open.)*

Before interprocedural summaries: `FunctionGraph` gains a stable
`function_id` field carrying the canonical `EntityKey` id
(`function:file::qualified`) in addition to the display name. `VariableId`
stays name-based for now (scoped variable identity is a separate, larger
change); statement/expression ids already exist implicitly via indices —
make the stability guarantee explicit in docs, not new fields.

### 3. First interprocedural summary: context-insensitive value summaries

Choose **parameter/return constant-and-copy summaries** as the first
interprocedural analysis:

- For each resolved function, compute a summary over the existing
  `{constant, overdefined}` lattice extended with `param(i)` inputs and a
  `return` output: which parameters flow to which returns/uses, and which
  constants each parameter/return may hold.
- Context-insensitive: one summary per function, merged across call sites.
- **Unresolved calls** contribute `overdefined` to affected variables —
  never guessed (evidence-first).
- Recursion: summaries iterate to a fixpoint with a documented widening
  (any cycle → affected outputs `overdefined`) and a step bound recorded
  in provenance.
- Results persist as a new fact family `interprocedural_summary` with
  `derived_from` links to the contributing `constant_propagation` /
  `call_edge` facts, `certainty: Likely`, and explicit `assumptions`
  (context-insensitive, unresolved-call overdefinition, name-based
  variable identity).
- Consumer: `constant_propagation` gains an optional interprocedural mode
  (profile-gated, `deep`/`corpus`) that seeds call results from summaries;
  default `cli` profile stays intraprocedural.
  *(Landed 2026-12-12: `core::dataflow::constant_propagation_interprocedural`
  seeds `value: None` definitions flagged `rhs_is_call` — set by each CFG
  lowering only when the assignment RHS is exactly one call — paired with
  exactly one recorded call and exactly one such def per statement, from
  resolved callees' `SummaryCell::Const` return cells; wrapped calls
  (`-f()`, `f() as T`, `f()?`) never inherit the raw return (AUDIT-DF-006).
  Seeds key on
  `(block, statement, def)` position so cloned `Definition`s in branch
  leaves meet correctly. `strata analyze --with-dataflow --profile deep|corpus`
  selects the mode and records an `interprocedural mode` provenance
  assumption; all other profiles stay intraprocedural. Direct
  `strata dataflow` runs have no profile and stay intraprocedural.)*

Rationale over the alternatives:

- *Call-target-aware reaching definitions* needs points-to analysis —
  strictly harder, and unresolved receivers make it mostly `unknown` on
  real code.
- *Taint source→sink* needs per-language source/sink vocabularies — a
  design project of its own; it is the correct *second* interprocedural
  analysis once summary infrastructure exists.
- Constant/copy summaries reuse the existing lattice, are bounded,
  explainable (`derived_from` chains to call edges + intraprocedural
  facts), and immediately improve a shipped analysis.

### 4. What this does NOT include

- No path/context sensitivity (profiles defer it).
- No abstract interpretation, symbolic execution, or model checking —
  LT4 ordering and the "evidence substrate must explain results first"
  gate still apply.
- No new language; summaries run on the six existing CFG lowerings with
  per-language `*_CFG_ASSUMPTIONS` provenance.

## Alternatives considered

### Alternative 1: Taint tracking first

**Pros:** higher user-visible value (security-flavored findings).
**Cons:** requires source/sink taxonomies per language, alias tracking,
and sanitizers — a much larger contract surface before summary plumbing
exists. Sequenced second instead.

### Alternative 2: Build the scheduler before any interprocedural analysis

**Pros:** orchestration purity.
**Cons:** the scheduler's value is ordering/caching; the first
interprocedural pass can run through the existing CLI pass shape and
register in `PASSES` like everything else. Contract fields (`depends_on`,
profiles) are defined now so the scheduler lands without rework.

### Alternative 3: Path-sensitive summaries immediately

**Pros:** more precise.
**Cons:** exponential blowup risk, harder explainability, and the
near-term plan explicitly sequences context-insensitive first with
`balanced`/`deep` profiles later.

## Consequences and trade-offs

### Positive consequences

- `PASSES` becomes an executable contract, not just metadata.
- First interprocedural result is bounded, explainable, and improves an
  existing analysis rather than adding a disconnected one.
- `function_id` entity-key wiring begins D2 without committing to full
  scoped variable identity.

### Negative consequences

- Fixpoint iteration adds runtime cost — gated behind profiles and cache
  keys that include call-graph inputs.
- Summary facts increase store size; `derived_from` JSON arrays grow —
  acceptable at pilot scale, revisit at corpus scale.
- Context-insensitive summaries are weak on polymorphic/dynamic code —
  recorded as `Likely` + assumptions, not hidden.

### Trade-offs

- Choosing constant/copy summaries means the first interprocedural win is
  modest; accepted because it exercises the whole contract (identity,
  provenance, invalidation, profiles) with bounded risk.

## Evidence or research links

- `docs/research/prior-art-open-source-projects.md` — Glean/CodeQL
  summary-model prior art.
- `docs/planning/near-term-phase-2.md` §2D; `mid-term-phase-3-4.md` M5;
  `integration-contracts.md` §6, §11; roadmap 2.2/D1–D6.
- `core/src/passes.rs`, `core/src/dataflow.rs` (lattice, `DefValue`).

## Assumptions and conditions

### Assumptions

- Call graphs resolve enough edges on pilot projects for summaries to be
  useful (measurement comes from the corpus program).
- The `{constant, overdefined}` lattice extends cleanly to param/return
  positions.

### Conditions for revisiting

- Corpus shows summaries rarely fire (too many unresolved calls) →
  invest in call-graph resolution or switch first interprocedural
  analysis to taint.
- Fixpoint cost is prohibitive → tighten step bounds or restrict to
  `deep` profile.
- Consumers need effect/resource summaries → LT2 effect model becomes the
  driver and this decision is superseded for that fact family.

## Related decisions

- [`entity-identity.md`](entity-identity.md)
- [`provenance-evidence-envelope.md`](provenance-evidence-envelope.md)
- [`structured-query-results.md`](structured-query-results.md)
- [`references-and-external-symbols.md`](references-and-external-symbols.md)

## Evidence basis

Based on `core/src/passes.rs`, `core/src/dataflow.rs`, and the planning
documents as of 2026-12-09. No scheduler or interprocedural analysis
exists yet; this record proposes the contract and first analysis choice.

## Last updated

2026-12-12
