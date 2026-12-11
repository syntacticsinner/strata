# Glossary

This document defines project-specific terminology used in Strata. Terms describe both implemented and proposed concepts; `project-status.md` distinguishes current implementation state.

## Overview

This glossary clarifies terms that might be ambiguous or specific to Strata's architecture and approach.

## Terms

### Semantic fabric

The interconnected set of multiple representations (source, semantic, control-flow, data-flow, etc.) connected by explicit mappings. Think of it as a fabric where each thread is a representation and the weave is the mappings between them.

### Universal IR

A single intermediate representation that attempts to capture all languages and all concepts. Strata explicitly avoids this in favor of multiple representations (see [`no-universal-ir.md`](../decisions/no-universal-ir.md)).

### Tier (frontend tier)

A level of frontend support, from Tier 0 (file recognition) to Tier 5 (ecosystem models). Each tier declares what capabilities a frontend provides. See [`frontend-model.md`](../architecture/frontend-model.md).

### Fact

A piece of information stored in the fact store, with provenance (where it came from) and uncertainty (how confident we are). Examples: "function A calls function B," "variable X has type Y."

### Provenance

The origin and derivation chain of a fact. Provenance includes source location, frontend or analysis pass, input revision, configuration, assumptions, and links to facts this was derived from.

### Uncertainty

The confidence level of a fact or conclusion. Strata distinguishes: true, false, unknown, not applicable, conflicting evidence, not analyzed, and analysis failed.

### Entity

A thing that can be the subject or object of a fact. Examples: function, class, file, module, build target, artifact, concept.

### Identity

A stable identifier for an entity that persists across changes. Source locations are not identities (they change when code moves). Identity is based on a combination of project, language, declaration context, and symbol information.

### Variant

A specific configuration of a project (e.g., debug vs. release, Linux vs. Windows, with feature flag X vs. without). Strata represents variants explicitly rather than storing one "project truth."

### Mapping

An explicit record of how one representation translates to another. Examples: source construct to compiler-generated construct, macro expansion chain, generated code to source.

### Concept

A higher-level role, responsibility, protocol, or architectural pattern. Examples: "adapter," "service," "request handler." Concepts are inferred from evidence in other representations.

### Evidence

The supporting facts for a conclusion. Evidence can be direct (observed in source) or derived (produced by analysis). Evidence chains enable explanation of how conclusions were reached.

### Derivation chain

The chain of facts that led to a derived fact. If fact C is derived from facts A and B, and A is derived from fact X, the derivation chain is X → A → C.

### Frontend

A component that extracts facts from source code or build systems. Language frontends extract facts from programming languages. Build system frontends extract facts from build tools.

### Analysis pass

A unit of analysis that produces facts from other facts. Example: a control-flow analysis pass produces control-flow facts from semantic facts.

### Analysis engine

A collection of analysis passes that work together for a type of reasoning. Example: data-flow analysis engine includes passes for reaching definitions, liveness, etc.

### Incrementality

The ability to update results efficiently when inputs change, by invalidating only results that depend on the changed inputs.

### Cache key

A content-addressed key that includes all inputs affecting an analysis: content hashes, frontend version, compiler version, flags, configuration, etc.

### Workflow

A sequence of operations that span multiple files, languages, or tools. Example: HTTP request handling from web server through business logic to database.

### Boundary

A point where systems interact: between languages, between processes, between a program and external services. Boundaries are where uncertainty is often highest.

### Contract

A specification of behavior at an interface. Can be formal (preconditions, postconditions) or informal (documentation, conventions).

### Plugin

 An extendable component that adds capabilities to Strata (e.g., a new language frontend, a new analysis). Plugins run in a sandbox with restricted permissions.

### Sandbox

An isolated execution environment for plugins or optional code execution, with restricted filesystem, network, and resource access.

### Deterministic

Producing the same output for the same input. Strata aims for deterministic outputs for the same source snapshot, configuration, and versions.

### Differential testing

Comparing Strata's output against an authoritative source (e.g., a compiler) to catch discrepancies.

### Metamorphic testing

Testing that a semantics-preserving transformation (e.g., renaming a variable) does not unexpectedly change unrelated conclusions.

### Corpus

A collection of real projects used for testing and evaluation. The corpus should be diverse in languages, sizes, and domains.

### Tier 0–5 (frontend)

See "Tier" above. Detailed in [`frontend-model.md`](../architecture/frontend-model.md).

### Representation

One of the multiple interconnected models in Strata's semantic fabric. See [`representations.md`](../architecture/representations.md) for the full list.

## Acronyms

- **IR:** Intermediate Representation
- **AST:** Abstract Syntax Tree
- **CST:** Concrete Syntax Tree
- **CFG:** Control-Flow Graph
- **SSA:** Static Single Assignment (a form used in some analyses)
- **LSP:** Language Server Protocol
- **API:** Application Programming Interface
- **FFI:** Foreign Function Interface (cross-language calls)

## Ambiguous terms to avoid

- **"Parse"** — Be specific: "syntax parse" (Tier 1) vs. "semantic parse" (Tier 2+)
- **"Analyze"** — Be specific: which analysis? what depth?
- **"Support"** — Be specific: which tier of support?
- **"Understand"** — Be specific: what level of semantic understanding?
- **"Model"** — Be specific: which representation?

## Adding terms

When adding a term to this glossary:

1. Check if the term is already defined
2. Ensure the term is specific to Strata or used in a Strata-specific way
3. Provide a clear, concise definition
4. Link to related documentation where relevant
5. Avoid defining standard computer science terms unless Strata uses them in a specific way

## Related documentation

- [`../architecture/overview.md`](../architecture/overview.md) — Architecture overview
- [`../architecture/representations.md`](../architecture/representations.md) — Representations
- [`../architecture/frontend-model.md`](../architecture/frontend-model.md) — Frontend model

## Evidence basis

This glossary is based on the technical blueprint and standard terminology in the field. Implemented terms are reflected in `project-status.md` and the architecture docs.

## Last updated

2026-12-08
