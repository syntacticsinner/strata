# Declarative rule/analysis language options for Strata

## Question

What should Strata's declarative analysis/rule language look like —
syntax, semantics, expressiveness — and how should it avoid becoming a
DSL trap? (Backlog long-term row; also the `risks-and-unknowns.md`
"Analysis language design" Unknown, impact High.)

## Context

Strata already has two narrow rule surfaces: `core::concepts` predicate
definitions (TOML `op` tables over `EntityProfile`, vocabulary v4) and
`[[suppress]]` config rules. The open question is whether/when a general
declarative layer is needed for custom analyses — the
`analysis-engines.md` "declarative rule layer" proposal and
`long-term-vision.md`'s open question ("Datalog-like, SQL/recursive-CTE,
or a narrower rule format?"). Prior art is surveyed in
[`prior-art-open-source-projects.md`](prior-art-open-source-projects.md);
this note adds the rule-language-specific evidence.

## Sources

### QL (CodeQL) — SQL surface, Datalog semantics, OO classes
- Type: Official documentation + practitioner analysis
- URLs:
  - https://codeql.github.com/docs/ql-language-reference/about-the-ql-language/
  - https://codeql.github.com/docs/ql-language-reference/ql-language-specification/
  - https://spaceraccoon.dev/comparing-rule-syntax-codeql-semgrep/
- Date accessed: 2026-12-19
- Key findings:
  - QL is "a dialect of Datalog, using stratified semantics," with
    object-oriented classes; syntax resembles SQL (`select`/`where`)
    but semantics are logic-programming.
  - Recursion: least-fixed-point plus `+`/`*` closure operators.
  - Practitioner warning: "approaching QL like a database query
    language will only lead to ruin" — good QL requires deep knowledge
    of the CodeQL standard-library class hierarchy. The OO-class
    surface is the learning-curve cost, not the logic semantics.

### Angle (Glean) — typed Datalog, deliberately non-recursive
- Type: Official documentation
- URLs:
  - https://glean.software/docs/angle/intro/
  - https://glean.software/docs/angle/reference/
  - https://sparkles-docs.pages.dev/research/autological-artifacts/code-as-database
- Date accessed: 2026-12-19
- Key findings:
  - Angle is Datalog-derived over typed, deduplicated facts; queries
    are `term where statement; …; statement` — a nested-loop
    operational reading where **statement order affects performance**
    (documented explicitly).
  - **Production Angle is non-recursive**; recursion exists only behind
    `--experimental-recursion`. Glean chose to ship without fixpoint
    semantics first — evidence that non-recursive Datalog covers the
    common query shapes.
  - Glean stores *derived facts* (rule outputs persist as facts with
    provenance) — the same facts-with-derivation model Strata uses.

### Semgrep — pattern-oriented YAML rules
- Type: Official documentation
- URL: https://docs.semgrep.dev/writing-rules/rule-syntax
- Date accessed: 2026-12-19
- Key findings:
  - Rules are YAML with `id`/`message`/`severity`/`languages` plus one
    of `pattern`/`patterns`/`pattern-either`/`pattern-regex` —
    pattern-matching, not logic queries. Much shallower learning curve,
    much weaker expressiveness (no dataflow, no cross-function facts).
  - Severity vocabulary maps to SARIF-style levels — relevant to
    Strata's diagnostics model.

### Joern CPGQL / specialized graph DSLs
- Type: Academic paper + prior-art note
- URLs:
  - https://arxiv.org/html/2406.08098 ("Scalable Defect Detection via
    Traversal on Code Graph," 2024)
  - prior-art note: Joern = Scala/Gremlin DSL over Code Property Graph
- Date accessed: 2026-12-19
- Key findings:
  - A purpose-built graph-traversal DSL (`from/where/select` over CPG
    nodes) averaged ~16 lines per rule vs ~86 for equivalent CodeQL
    queries on common CWEs — specialization beats generality for the
    target domain.
  - Joern's CPGQL is Scala-embedded: powerful but inherits a general
   -purpose language's complexity — the DSL-trap risk in reverse.

### Restricted rule formats (Codesearch/StarLang precedent)
- Type: Academic paper (secondary via search)
- URL: https://arxiv.org/pdf/2404.12747
- Key findings: production static analysis can run on a deliberately
  *narrow* rule format — unnamed stand-alone rules as
  disjunction-of-conjunctions over pre-defined templates and predicates.
  Narrowness is a feature: rules stay inspectable, bounded, and
  testable.

## Conclusion

1. **The convergent substrate is Datalog-over-facts.** CodeQL (QL),
   Glean (Angle), ddisasm (Souffle), and Kythe's verifier (Souffle)
   are all Datalog-family; Strata's fact store + recursive CTEs
   (`FactStore::reachable`) are already a poor-man's Datalog. If a
   general rule layer is built, it should compile to bounded Datalog
   (or SQL/recursive-CTE) over fact families — not invent a new
   semantics.
2. **Non-recursive first, like Angle production.** Stratified
   non-recursive rules cover joins, filtering, and aggregation over
   facts; recursion (transitive closures) is already served by
   dedicated `reachable` primitives. Adopt Angle's posture: recursion
   is an experimental extension, never the default.
3. **Avoid the QL trap: no OO-class surface.** QL's cost is its
   standard-library class hierarchy, not its logic. Strata's rule
   format should reference fact families and entity fields directly
   (flat, inspectable), with composition via `any`/`all`/`not` —
   extending the existing `Predicate`/`PredicateSpec` pattern rather
   than adding a class system.
4. **Keep rules as data, not programs.** Semgrep's YAML and Strata's
   TOML definitions show rules-as-data stays versionable,
   diffable, and testable (`concept_suite` precedent). A Turing-
   complete rule language is the DSL trap; bounded evaluation with
   recorded limits is the evidence-first posture.
5. **Stage it:** (a) extend predicate vocabulary + `dataflow_evidence`
   style fact-family predicates (current trajectory); (b) a
   "rule = named predicate composition producing finding facts" layer
   when a concrete consumer exists; (c) only then evaluate a
   Datalog-flavored query surface. Each stage is reversible; skipping
   to (c) repeats the QL/Joern costs without demonstrated need.

## Caveats and limitations

- The arXiv DSL-conciseness numbers are one paper's benchmarks on
  common CWEs; directional, not definitive.
- Angle's non-recursive production mode may reflect Glean's specific
  scale constraints, not a universal verdict on recursion.
- No Strata rule-language requirements exist yet — this is direction-
  level evidence for a decision that should wait for a concrete
  consumer (per the "gain experience first" posture in
  `concept-definition-files.md`).

## Assumptions

- "Declarative rule layer" means user/project-authored analysis rules
  over Strata facts — not internal Rust analyses, which stay code.
- Rules must produce evidence-typed findings with provenance, per
  `evidence-first`.

## Project consequence

- Backlog long-term row "declarative rule language" → **Partially
  answered**: substrate choice (Datalog-over-facts, non-recursive
  first, rules-as-data, no OO surface) is recorded; the concrete
  syntax/semantics decision waits for a consumer.
- `risks-and-unknowns.md` "Analysis language design" → direction
  recorded; a decision record remains the next step when a consumer
  appears.
- Reinforces the existing trajectory: predicate vocabulary growth +
  fact-family predicates before any general rule engine.

## Date

2026-12-19

## Related decisions

- [`../decisions/concept-definition-files.md`](../decisions/concept-definition-files.md)
- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)
- [`../decisions/analysis-orchestration.md`](../decisions/analysis-orchestration.md) (Proposed)

## Related planning documents

- [`../architecture/analysis-engines.md`](../architecture/analysis-engines.md)
- [`../planning/long-term-vision.md`](../planning/long-term-vision.md)
- [`prior-art-open-source-projects.md`](prior-art-open-source-projects.md)
- [`../planning/research-backlog.md`](../planning/research-backlog.md)
