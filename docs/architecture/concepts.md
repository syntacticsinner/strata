# Higher-Level Concepts

This document describes the concept system for representing higher-level roles, responsibilities, and architecture. Mostly **proposed**; a first executable subset is implemented in `core::concepts` (see below).

## Implemented subset (roadmap 1.8)

`core::concepts` implements the core of this design:

- `ConceptDefinition`: `applies_to` entity kinds, `required` / `supporting` / `counterevidence` predicate lists, `min_supporting` threshold, `source_links`, and recorded `assumptions`
- `Predicate`: executable checks over `EntityProfile` (kind, language, name/doc/source substring, symbol kinds, build-stage membership and dependency position, generated/entry-point flags, `Calls`/`CalledBy` call-graph evidence, `Any` combinators)
- `evaluate` / `classify`: deterministic evaluation producing `Classification`s with `match` / `candidate` / `rejected` verdicts and full evidence (matched, absent, and counterevidence items)
- `builtin_definitions()`: the `data-transformer` v3 concept
- `EntityLocation`/`SourceRange` on profiles plus `query`/`QueryFilter`: concept-to-code navigation returning classifications joined with source locations and evidence
- `core::concept_file`: versioned TOML concept definition files — `name`/`version`/`applies_to`/`min_supporting` plus `op`-tagged predicate tables mapping 1:1 onto `Predicate`; loaded via `--definitions <file-or-dir>` on `strata concepts`/`strata query`, composed additively with builtins (duplicate names are errors), with the definition path recorded in fact provenance
- Persistence via `concept_classification` facts; `strata concepts <dir> [--db <path>] [--definitions <path>]...` and `strata query <dir> [--definitions <path>]...` commands; profiles consume canonical `SemanticFile`s and resolved Rust/Python/Go/C/JavaScript call-graph evidence
- Project-local concept paths via `strata.toml` `[concepts] paths = [...]` (relative to the config directory): directories of `*.toml` definitions or individual files, combined with `--definitions` paths when loading definitions for `concepts`/`query`/`diff`
- `strata diff` participation: each revision's snapshot classifies entities with its own `[concepts] paths` definitions (plus `--definitions` overrides on the command), so file-defined concept verdict changes appear as `classification` diff records; a revision whose definitions fail to load falls back to the built-in catalog
- Concept relations v1 (planning 2F/F4): `ConceptDefinition::relations` declares `subconcept_of`, `mutually_exclusive_with`, `alternative_to`, and `requires` links to other concepts; `classify` applies them as a post-pass that can downgrade `Match` to `Candidate` and records explanations in `Classification::relation_notes`. File-defined concepts declare them via `[[relations]]` tables (`relation` + `concept`). Relations never promote verdicts and never reject outright; a full ontology/hierarchy is still future work

- Human verdict overrides via `strata confirm <facts.db> <entity> <concept> --verdict V [--note TEXT]` / `strata overrides <facts.db>`: stored as `concept_override` facts — a fact family separate from inferred `concept_classification` facts — with `user_input` source kind and `certain` certainty (planning 2F/F5)

Not yet implemented: concept relationship hierarchy/ontology beyond the four v1 relations, scope/configuration conditioning, concept discovery, and builtin override/disable. Per-concept test suites exist as TOML case files evaluated by `core::concept_suite` (`tests/fixtures/concept-suites/`); version-migration tracking is still proposed. Module and type-container entities (struct/enum/union/trait/class) are classified alongside file and function entities (planning 2F/F1); finer symbol kinds remain file-level evidence only. Layered concept recognition — larger patterns composed from smaller concepts' verdicts via a `concept_verdict` evidence channel — is proposed in [`../decisions/concept-evidence-layers.md`](../decisions/concept-evidence-layers.md). See [`../decisions/concept-definition-files.md`](../decisions/concept-definition-files.md).

## Predicate vocabulary

`core::concept_file::PREDICATE_VOCABULARY_VERSION` (= 4) versions the `op` tags accepted in definition files. Each op maps 1:1 onto a `Predicate` variant; `any`/`all`/`not` nest other ops. Catalog:

| op | payload | checks |
| --- | --- | --- |
| `kind_is` | `kind` | entity kind equals `kind` (`file`, `function`, `module`, `class`, …) |
| `language_contains` | `pattern` | entity language contains `pattern` (case-insensitive) |
| `name_contains` | `pattern` | entity name contains `pattern` (case-insensitive) |
| `doc_contains` | `pattern` | entity doc comment contains `pattern` |
| `source_contains` | `pattern` | entity source text contains `pattern` |
| `has_symbol_kind` | `kind` | entity's symbol kinds include `kind` |
| `in_build_stage` | — | entity belongs to a build stage |
| `stage_depends_on_any` | — | entity's stage has any dependency |
| `stage_required_by_any` | — | entity's stage is required by another stage |
| `stage_depends_on` | `pattern` | entity's stage depends on a stage matching `pattern` |
| `stage_required_by` | `pattern` | entity's stage is required by a stage matching `pattern` |
| `stage_name_contains` | `pattern` | at least one of the entity's build-stage names contains `pattern` (v3) |
| `generated` | — | entity is generated code |
| `entry_point` | — | entity is a pipeline entry point |
| `calls` | `pattern` | entity calls a function matching `pattern` (call-graph evidence) |
| `called_by` | `pattern` | entity is called by a function matching `pattern` |
| `variant_contains` | `pattern` | entity's variant constraints contain `pattern` — rendered atoms `platform:…`, `build-type:…`, `cfg:…`, `version:lang=…` (v2; entities without variant evidence never match) |
| `any` | `predicates` | at least one nested predicate matches |
| `all` | `predicates` | every nested predicate matches (v3) |
| `not` | `predicate` | the nested predicate does not match (v3) |
| `dataflow_evidence` | `analysis`, `min` (default 1) | entity has at least `min` persisted data-flow findings of the `analysis` fact family — `dead_store`, `unused_variable`, `unreachable_block`, `dead_branch`, `tainted_use`, `null_use` (v4). Evidence comes from stored analysis facts: `strata concepts --db`, `strata query --db`, and `strata analyze` (which runs `--with-dataflow` before classification) populate `EntityProfile::dataflow`; runs without a store leave it empty and the predicate never matches. Function entities match on the leaf name of the fact's `function` field; file entities aggregate all functions' counts |

Reserved for future vocabulary versions (not yet implemented): type/effect predicates and definition-level scope conditioning.

## Overview

The concept system provides executable specifications for higher-level software concepts. It turns a "database of concepts" into a concept system where definitions can be tested, evolved, and explained.

## Concept definitions

A concept definition specifies:

- **Entities it applies to:** Which types of entities can have this concept (functions, classes, files, modules, etc.)
- **Required evidence:** Facts that must be present for the concept to apply
- **Optional supporting evidence:** Facts that strengthen the classification
- **Counterevidence:** Facts that contradict the concept
- **Relationships to other concepts:** How this concept relates to others (subconcepts, mutually exclusive, etc.)
- **Scope and configuration:** Under what conditions the concept applies
- **Confidence and ambiguity handling:** How to handle uncertain or conflicting evidence
- **Source links:** Where the concept is documented or defined
- **Test cases:** Examples that should and should not match

## Example: "adapter" concept

An "adapter" concept might be inferred from a combination of:
- Interface relationships (implements an interface)
- Dependency direction (depends on one interface, implements another)
- Conversion behavior (transforms between representations)
- Use sites (called by components expecting the adapted interface)

But it should remain a candidate classification unless the evidence is strong or a maintainer explicitly confirms it.

## Explainable inference

For each inferred role, the system should show:

- **Why the entity matched:** Supporting evidence
- **Which other candidates were considered:** Alternative classifications
- **Which evidence was strongest:** Relative strength of evidence
- **Which evidence was absent:** Missing evidence that would strengthen the classification
- **What contradictory evidence exists:** Evidence against the classification
- **Whether a maintainer has confirmed it:** Human confirmation status

This allows users to understand and trust (or question) automated classifications.

## Multiple roles and contexts

Avoid a single label per file or component. A component may serve several roles in different workflows.

Model roles as relations with scope:
- Component A participates as role R in workflow W
- Under configuration C
- Based on evidence E

For example:
- `UserAuthService` serves as "authentication service" in "HTTP request workflow"
- Under configuration "production"
- Based on evidence "implements AuthService interface, called by RequestHandler"

## Evolvable concept definitions

Store concept definitions with versions and test suites. When a definition changes, show:

- Which classifications changed
- Which projects are affected
- Whether the change is broader or narrower
- Which examples became counterexamples
- Whether old results need recomputation

This allows concept definitions to improve over time without losing track of changes.

## Concept testing

Each concept definition should have a dedicated test suite including:

- **Clear positive examples:** Cases that should match
- **Clear negatives:** Cases that should not match
- **Ambiguous examples:** Cases where classification is uncertain
- **Examples from different languages:** Cross-language applicability
- **Known counterexamples:** Cases that test the boundaries
- **Version migration tests:** How classification changes across definition versions

This prevents a concept catalog from becoming a collection of untested intuitions.

**Current implementation (partial):** `core::concept_suite` loads TOML suite files — `concept`/`version` plus `[[cases]]` entries carrying an `EntityProfile` description (`entity_kind`, `entity_name`, `language`, `doc`, `source`, `symbol_kinds`, `stages`, `depends_on`, `required_by`, `generated`, `entry_point`, `calls`, `called_by`) and an `expect` verdict (`match`/`candidate`/`rejected`/`unclassified`). `run_builtin_suites` evaluates a directory of suites against the built-in catalog plus file-defined concepts in a sibling `concepts/` subdirectory; fixtures live at `tests/fixtures/concept-suites/`. Version-migration cases are not yet modeled.

## Concept categories

Potential concept categories (examples, not exhaustive):

### Architectural roles
- Adapter
- Service
- Repository
- Factory
- Strategy
- Observer
- Decorator
- Proxy

### Workflow roles
- Request handler
- Data processor
- Validator
- Transformer
- Orchestrator
- Coordinator

### Business concepts
- User session
- Order processing
- Payment processing
- Inventory management
- Notification delivery

### Cross-cutting concerns
- Logging
- Security
- Caching
- Monitoring
- Configuration

## Concept discovery vs. definition

The system may suggest new concept categories based on recurring structure, names, interfaces, dependencies, and history. This is distinct from defining a concept:

- **Discovery:** Suggest candidate concepts based on patterns
- **Definition:** Formalize a concept with executable specification and tests

Discovered concepts should be proposed for review, not silently made authoritative.

## Bidirectional abstraction

Let users move:
- **Upward from code to inferred concepts:** "What role does this function serve?"
- **Downward from concepts to code:** "Show me all adapters"

If a human corrects a high-level classification, the system could use that correction to refine the relevant model without pretending it has changed the source facts.

## Open questions

- **Concept representation language:** How to express concept definitions formally?
- **Evidence strength modeling:** How to quantify and compare evidence strength?
- **Concept hierarchy:** How to represent subconcepts and concept relationships?
- **Human review workflow:** How to integrate human confirmation into the workflow?
- **Concept discovery algorithms:** How to automatically suggest new concepts?

## Related documentation

- [`overview.md`](overview.md) — High-level architecture
- [`representations.md`](representations.md) — Concept model as one representation
- [`analysis-engines.md`](analysis-engines.md) — How concepts are inferred

## Evidence basis

Based on the accompanying technical blueprint. The "Implemented subset" section reflects `core::concepts`, `core::concept_file`, and `strata concepts`/`strata query` as of 2026-12-08; everything else remains proposed.

## Last updated

2026-12-19
