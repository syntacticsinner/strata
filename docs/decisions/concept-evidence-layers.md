# Decision: Classifications as evidence — layered concept recognition

**Status:** Proposed
**Date:** 2026-12-19

## Context and forces

The concept system ([`../architecture/concepts.md`](../architecture/concepts.md))
classifies entities (`file`/`function`/`module`/`class`) against
versioned predicate definitions, producing `match`/`candidate`/`rejected`
verdicts persisted as `concept_classification` facts. Today a
classification is a **terminal output**: nothing downstream can consume
another concept's verdict as evidence. `EntityProfile` carries source,
doc, symbol, build-stage, call-graph, variant, and data-flow evidence
fields — but no field for other concepts' classifications, and the
predicate vocabulary (`PREDICATE_VOCABULARY_VERSION` = 4,
`core::concept_file`) has no op that reads them.

The practical consequence: recognizable "large patterns" — auth flows,
request pipelines, scraping stacks — cannot be expressed as compositions
of smaller ones. A `login-handler` concept cannot require entities
classified as `credential-input` and `session-store`; an `http-server`
concept cannot require `request-handler` members. Concepts can only be
defined over raw evidence (names, source text, call edges, data-flow
finding counts), so every concept re-derives its own low-level signals
and the catalog grows linearly with pattern complexity.

Forces:

- **Evidence-first posture** ([`evidence-first.md`](evidence-first.md)):
  a layered verdict must remain explainable — which premise
  classifications (and transitively which facts) produced it.
- **Vocabulary versioning:** `PREDICATE_VOCABULARY_VERSION` already
  gates `op` tags in definition files; a new op is a v5 bump with
  `PredicateSpec` pairing enforced at compile time.
- **Ordering:** if concept A's predicates reference concept B, A must be
  evaluated after B. Cyclic references must be rejected or bounded, not
  silently iterated.
- **Human overrides:** `concept_override` facts (`strata confirm`)
  already let users settle a verdict; layered concepts should honor
  them so a human-confirmed leaf anchors the layers above.
- **Existing precedent:** `dataflow_evidence` (vocabulary v4) already
  implements exactly this shape — persisted facts → `EntityProfile`
  field → predicate op → classification. The missing channel is the
  same pattern applied to `concept_classification` facts themselves.

## Decision (proposed)

### 1. `EntityProfile::classifications` evidence channel

Add a profile field carrying the entity's verdicts for other concepts,
populated only when a fact store is consulted — mirroring
`EntityProfile::dataflow` (`strata concepts --db`, `strata query --db`,
`strata analyze`). Effective verdict per concept = `concept_override`
fact if present, else the stored `concept_classification` verdict.
Runs without a store leave the field empty and concept-evidence
predicates never match — the same "could not determine is never
reported as does not happen" contract as `dataflow_evidence`.

### 2. Predicate vocabulary v5: `concept_verdict`

New `op` in definition files mapping onto a new `Predicate` variant,
e.g. `concept_verdict { concept = "...", verdict = "match" }` (with
`match`/`candidate`/`rejected`/`any` verdict selectors TBD at
implementation). Follows the `PredicateSpec` serde-pairing convention;
bump `PREDICATE_VOCABULARY_VERSION` to 5 and document the op in
[`../architecture/concepts.md`](../architecture/concepts.md)'s
predicate table.

### 3. Layered classification pass

`core::concepts::classify` gains a pre-pass that orders definitions by
their `concept_verdict` references: build a dependency graph over
concept names (edge dependent → dependency), topologically sort, and
evaluate in that order, feeding each round's verdicts into the next
round's profiles. Concepts with no concept-evidence predicates are
layer 0 and evaluate exactly as today.

- **Cycles:** a dependency cycle among concept-referencing definitions
  is a hard error at load/classify time (same posture as
  `pass_order`'s `PassGraphError::Cycle`), not silent fixpoint
  iteration. Bounded iteration is a possible later refinement, not v1.
- **`strata analyze` integration:** the pass runs inside the existing
  concepts pass; `depends_on` ordering in `core::passes` is unchanged
  because layering is intra-pass, not inter-pass.
- **Provenance:** each layered `concept_classification` fact records
  the premise concept names (and their verdicts) in its evidence —
  transitively traceable to layer-0 facts through stored rows, with
  `derived_from` links to premise `concept_classification` fact refs
  where the store supports it.

### 4. Scope guardrails

- Layering applies to *classification evidence only*. Analysis facts
  (`dataflow_evidence`, call edges, build stages) remain the leaf
  layer; concepts may not reference analyses that reference concepts
  (no new cycles through the fact store).
- `min_supporting`/counterevidence semantics are unchanged — a
  `concept_verdict` predicate is just another required/supporting/
  counterevidence item.
- Concept relations (`subconcept_of`, `requires`, …) remain a
  verdict-consistency post-pass and are **not** promoted into evidence
  channels by this decision.

## Alternatives considered

### Alternative 1: Plugin-side composition only

A plugin already receives `strata-entities/1` (profiles +
classifications) and could emit derived facts for higher-level
concepts, deferring all core support.

**Pros:** zero core churn; arbitrary layering logic; untrusted-pattern
isolation already solved by the plugin runtime.
**Cons:** plugin facts are second-class (`plugin` source kind,
trust-gated), can't feed `strata concepts --db`/`query --db`/`analyze`
classification uniformly, and every consumer must reimplement the
layering. Acceptable as a *prototype path* — a plugin can validate
vocabulary-v5 semantics before they land in core — but not as the
canonical mechanism.

### Alternative 2: Extend concept relations into evidence channels

Let `requires`/`subconcept_of` promote or gate verdicts directly
(e.g. `requires` blocks `Match` until the target matches).

**Pros:** no new predicate op; reuses the existing relations table.
**Cons:** conflates two different semantics — relations are
*consistency constraints on verdicts* (post-pass, never promote), while
layered recognition needs *evidence predicates* (per-entity, feed
supporting/required/counterevidence scoring). Folding them together
makes verdict math harder to explain and breaks the documented
"relations never promote" invariant.

### Alternative 3: Fixpoint iteration over the whole catalog

Classify all concepts, feed verdicts back, repeat until stable (or a
step bound).

**Pros:** no explicit layering declaration needed; handles mutual
recursion gracefully.
**Cons:** non-deterministic-ish convergence questions, harder
explainability (verdicts depend on iteration count), and most real
concept hierarchies are DAGs anyway. Rejected for v1; revisit if
legitimate cyclic concept families appear.

### Alternative 4: A separate "workflow"/"pattern" entity layer

Model composed patterns as a new entity kind rather than as concepts
referencing concepts.

**Pros:** clean separation; could carry workflow-scoped roles the
concept docs already envision ("role R in workflow W").
**Cons:** duplicates the definition/evaluation/provenance machinery;
the concept system was explicitly designed to grow into this space
(relationships, scope conditioning, discovery). Layered concepts are
the smaller increment.

## Consequences and trade-offs

### Positive consequences

- The concept catalog becomes compositional: leaf patterns (naming,
  call-shape, taint evidence) are defined once and referenced by
  larger patterns (flows, pipelines, architectural roles) — matching
  the "database of patterns" direction in
  [`../architecture/concepts.md`](../architecture/concepts.md)
  ("Concept discovery vs. definition", "Bidirectional abstraction").
- Human `concept_override`s propagate upward for free, giving users a
  practical way to anchor uncertain leaf classifications.
- Follows the proven `dataflow_evidence` template end-to-end: profile
  field → predicate op → stored-fact evidence → provenance, so the
  implementation surface is small and convention-consistent.

### Negative consequences

- Vocabulary v5 + `PredicateSpec` arm + docs + suite fixtures is a
  cross-cutting change (definition files, `core::concepts`,
  `cli::concepts` evidence loading, `strata analyze` ordering).
- Layered verdicts are only as good as leaf verdicts — a wrong
  `candidate` leaf can cascade. Mitigated by verdict selectors
  (requiring `match` vs accepting `candidate`) and full evidence
  chains, but precision debt moves up a level.
- Topological ordering adds a failure mode (cycles) that file-defined
  concept catalogs must now respect; needs clear error messages.

### Trade-offs

- Single topological pass over fixpoint iteration: simpler and
  deterministic, but genuinely recursive concept families are
  inexpressible until/unless revisited.
- Core support over plugin-only: pays the vocabulary-versioning cost
  now for uniform evidence semantics across `concepts`/`query`/
  `analyze`/`diff`.

## Evidence or research links

- Architecture: [`../architecture/concepts.md`](../architecture/concepts.md)
  — "Evolvable concept definitions", "Concept categories",
  "Bidirectional abstraction", open questions (concept hierarchy).
- Planning: [`../planning/long-term-vision.md`](../planning/long-term-vision.md)
  — boundary/workflow fact layer, developer knowledge graph,
  declarative rule layer evaluation (CodeQL/Joern/Semgrep prior art).
- Implementation: `core/src/concepts.rs` (`EntityProfile`,
  `Predicate`, `classify`, `apply_relations`),
  `core/src/concept_file.rs` (`PREDICATE_VOCABULARY_VERSION`,
  `PredicateSpec`, `[[relations]]`),
  `cli/src/concepts.rs` (`DataflowEvidence`, `build_profiles`,
  `classify_repository_with_cache`), `cli/src/analyze.rs` (concepts
  pass), `core/src/passes.rs` (`pass_order` cycle posture).
- Related decisions: [`concept-definition-files.md`](concept-definition-files.md)
  (vocabulary-versioned TOML definitions),
  [`analysis-orchestration.md`](analysis-orchestration.md) (pass
  ordering/cycle precedent),
  [`provenance-evidence-envelope.md`](provenance-evidence-envelope.md),
  [`evidence-first.md`](evidence-first.md).

## Assumptions and conditions

### Assumptions

- Real concept catalogs are (near-)DAGs; cyclic concept families are
  rare enough that a hard error is acceptable for v1.
- `concept_classification` facts are stable enough within a run to
  serve as same-run evidence (they already persist with
  `(concept, concept_version)` keys and `delete_for_source` scoping).
- Verdict granularity (`match`/`candidate`/`rejected`) is sufficient
  for premise selection; finer confidence scores are not needed yet.

### Conditions for revisiting

- Corpus/definition experience shows legitimate cyclic or mutually
  recursive concept families → adopt bounded fixpoint iteration
  (Alternative 3) with recorded step bounds in provenance.
- Users need workflow-scoped roles beyond entity-level concepts →
  Alternative 4 (dedicated pattern/workflow layer) becomes the right
  shape; this decision is superseded for that fact family.
- Plugin-based layering proves sufficient in practice → keep core
  vocabulary at v4 and document the plugin pattern instead.
- If `derived_from` links to classification facts prove too costly at
  corpus scale → record premise names in evidence text only.

## Evidence basis

Proposed 2026-12-19 from an analysis of the shipped concept subsystem
(`core::concepts`, `core::concept_file`, `cli::concepts`,
`cli::analyze`), the predicate vocabulary table in
[`../architecture/concepts.md`](../architecture/concepts.md), and the
planning docs listed above. No layered-classification code exists yet;
this record proposes the evidence channel, predicate op, and pass
ordering.

## Last updated

2026-12-19
