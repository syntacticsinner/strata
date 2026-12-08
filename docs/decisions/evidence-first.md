# Decision: Make Evidence, Provenance, and Uncertainty First-Class

**Status:** Proposed
**Date:** 2026-12-06

## Context and forces

Static analysis systems often present conclusions as binary facts: something is either true or false. However, real-world analysis involves:

- Approximations and heuristics
- Incomplete information
- Language features that are difficult to analyze
- Configuration-dependent behavior
- External dependencies with unknown behavior

A system that pretends certainty where none exists will:
- Produce misleading conclusions
- Lose user trust
- Make debugging difficult
- Hide the need for better analysis

Strata needs to:
- Explain how it reached conclusions
- Distinguish between proven facts and inferences
- Represent uncertainty explicitly
- Track where each fact came from
- Enable users to understand and question results

## Decision

Make evidence, provenance, and uncertainty first-class data in the system:

### Evidence and provenance

Every fact record includes:
- Subject (what the fact is about)
- Relation (what kind of fact it is)
- Object or value (the fact's content)
- Source location(s) (where in the code)
- Frontend or analysis pass (what produced the fact)
- Input revision and configuration (under what conditions)
- Assumptions (what this fact depends on)
- Certainty category (how confident we are)
- Timestamp or build identity (when was this produced)
- Derivation links (what facts this was derived from)

### Uncertainty representation

The model must distinguish at minimum:
- True (verified)
- False (disproven)
- Unknown (could not determine)
- Not applicable (doesn't apply in this context)
- Conflicting evidence (both supporting and contradicting evidence exists)
- Not analyzed (haven't tried to determine)
- Analysis failed (tried but failed)

Never map "could not determine" to "does not happen."

### Derivation chains

Every derived fact should link to the facts that produced it. This enables:
- Explanation trees (show how a conclusion was reached)
- Invalidation (when a premise changes, invalidate dependent conclusions)
- Confidence propagation (uncertainty in premises affects conclusions)

### Explicit mappings

Every translation between representations should be recorded:
- Input representation
- Output representation
- Transformation or serialization
- Configuration affecting the transformation
- Error or failure behavior
- Known unknowns

## Alternatives considered

### Alternative 1: Binary true/false with confidence scores

**Pros:**
- Simpler data model
- Familiar from many static analysis tools
- Easy to present to users

**Cons:**
- Confidence scores are often arbitrary (what does "73% confident" mean?)
- Doesn't explain why confidence is low
- Hides the distinction between different sources of uncertainty
- Doesn't support explanation trees well

### Alternative 2: No explicit uncertainty, just fail on unknown

**Pros:**
- Simpler implementation
- Only report what we're sure about

**Cons:**
- Would report very little for complex code
- Users can't distinguish "we haven't analyzed this" from "this is safe"
- No way to prioritize improving analysis
- Hides the need for better analysis

### Alternative 3: Uncertainty only at presentation layer

**Pros:**
- Keeps core data model simple
- Can add uncertainty later

**Cons:**
- Uncertainty can't be used in analysis decisions
- Can't propagate uncertainty through derivations
- Presentation layer can't explain uncertainty without evidence

## Consequences and trade-offs

### Positive consequences

- **Explainability:** Users can understand how conclusions were reached
- **Trust:** System is honest about what it knows and doesn't know
- **Debugging:** Easier to debug analyses when derivation chains are visible
- **Incrementality:** Can invalidate conclusions when premises change
- **Prioritization:** Can focus analysis effort on high-uncertainty areas
- **Composability:** Analyses can use each other's results with appropriate confidence

### Negative consequences

- **Complexity:** More complex data model and query logic
- **Storage:** More data to store (provenance, derivation links)
- **Performance:** May impact query performance if not carefully designed
- **Implementation effort:** More work to track and propagate evidence

### Trade-offs

- Accepting increased data model complexity in exchange for explainability and trust
- Accepting more storage in exchange for debuggability and incrementality
- Accepting more implementation effort in exchange for a more honest and useful system

## Evidence or research links

- Technical blueprint section 6: "Intermediate representations and identity"
- General knowledge of static analysis limitations and the value of explainability
- Inspiration from proof-carrying code and verified software approaches

## Assumptions and conditions

### Assumptions

- Users value explainability over simplicity
- The performance overhead of provenance tracking is acceptable
- The storage overhead is manageable
- Derivation chains don't become unmanageably deep

### Conditions for revisiting

- If provenance tracking proves too expensive in practice
- If users don't value explainability as expected
- If the complexity prevents effective implementation
- If a simpler uncertainty model proves sufficient

## Related decisions

- [`core-platform-language.md`](core-platform-language.md) — Core platform implementation
- [`no-universal-ir.md`](no-universal-ir.md) — Multiple representations architecture

## Implementation notes

When implementing:
- Design the fact schema with provenance fields from the start
- Implement derivation tracking early (hard to add later)
- Provide query APIs that can expose or hide provenance as needed
- Consider materialized views for queries that don't need full provenance
- Implement uncertainty propagation in the analysis scheduler

### Fact schema example

A fact record might look like:

```
{
  "subject": "entity:func:123",
  "relation": "calls",
  "object": "entity:func:456",
  "locations": ["file:foo.rs:10:5-10:15"],
  "source": "frontend-rust",
  "revision": "abc123",
  "config": "debug",
  "assumptions": ["no_macro_expansion"],
  "certainty": "certain",
  "timestamp": "2026-12-06T12:00:00Z",
  "derived_from": ["fact:789", "fact:790"]
}
```

### Certainty categories

Define clear certainty categories:
- **Certain:** Proven, no assumptions that could invalidate
- **Likely:** Strong evidence, minor assumptions
- **Possible:** Weak evidence, significant assumptions
- **Unknown:** No evidence or conflicting evidence
- **Impossible:** Disproven

## Evidence basis

This decision is based on the technical blueprint's recommendation and general knowledge of static analysis limitations. Provenance and explainable evidence are partially implemented in `core::fact_store`, `core::concepts`, and CLI outputs; full uncertainty/derivation machinery remains proposed.

## Last updated

2026-12-08
