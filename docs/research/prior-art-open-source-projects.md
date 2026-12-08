# Prior-art open-source projects relevant to Strata

## Question

Which important, widely used open-source projects map onto Strata's architecture and roadmap, and what can Strata learn from — or potentially interoperate with — each of them as capability milestones/checkpoints?

## Context

Strata is a cross-language software-understanding platform: it parses source into a semantic fabric of typed, provenance-carrying facts, runs analyses over them, and answers high-level questions.
Several mature open-source projects have solved overlapping subsets of this problem.
This research catalogs them, assesses their architecture and maturity, and maps them to Strata's roadmap phases (vertical slice → Phase 2 expansion: more frontends, storage, plugins, semantic fabric) so that future work can use them as reference implementations, interoperability targets, or explicit "match X's capability" checkpoints.

## Sources

### rust-analyzer
- Type: Documentation / source
- URLs: https://rust-analyzer.github.io/book/contributing/architecture.html, https://rust-analyzer.github.io/blog/2023/07/24/durable-incrementality.html
- Date accessed: 2026-12-06
- Key findings: Architecture = salsa-based incremental on-demand computation over an in-memory input state (crate graph + file texts, never does IO).
  - Derives a fully-resolved semantic model lazily.
  - Key techniques: query graph with memoization, early cutoff (reusing results when re-computed values are equal, e.g., AST unchanged after comment edits), durability tiers (deps vs. workspace).
  - Most direct architectural precedent for Strata's own platform.

### salsa
- Type: Documentation / source
- URLs: https://salsa-rs.github.io/salsa/reference/algorithm.html, https://github.com/salsa-rs/salsa
- Date accessed: 2026-12-06
- Key findings: Rust incremental computation framework extracted from rust-analyzer; inputs/functions queries, revision tracking, backdating, durability. rust-analyzer migrated to a rewritten salsa (PR rust-lang/rust-analyzer#18964). Candidate library for Strata's analysis scheduler / incremental invalidation (roadmap 2.3).

### tree-sitter
- Type: Documentation / source
- URLs: https://tree-sitter.github.io/tree-sitter/using-parsers/3-advanced-parsing.html, https://github.com/tree-sitter/tree-sitter/blob/master/docs/src/using-parsers/queries/4-api.md
- Date accessed: 2026-12-06
- Key findings: GLR-style error recovery via error-cost branch competition (parser.c `ts_parser__recover`); incremental reparsing via `ts_tree_edit` + old-tree sharing; Query API with captures/patterns. Already Strata's Tier-1 parser; its query API is underused potential for fact extraction. 426+ grammars available (see [programming-language-landscape](programming-language-landscape.md)).

### SCIP (Sourcegraph) and LSIF
- Type: Protocol documentation / project sites
- URLs: https://scip-code.org/, https://github.com/scip-code/scip, https://sourcegraph.com/blog/announcing-scip, https://sourcegraph.com/blog/the-future-of-scip
- Date accessed: 2026-12-06
- Key findings: Language-agnostic protobuf schema for code-index facts (symbols, occurrences, relationships) powering go-to-definition/find-references.
  - Emitted by indexers for ~10 languages (rust-analyzer, scip-typescript, scip-java, scip-clang, scip-python, scip-ruby, scip-dotnet, scip-dart, scip-php).
  - Governance moved to an independent Core Steering Committee (Uber, Meta) in 2025 — a living standard now.
  - LSIF is its predecessor, effectively superseded.
  - Relevant as a fact-schema precedent and potential interchange format.

### Glean (Meta)
- Type: Documentation / source
- URLs: https://glean.software/, https://github.com/facebookincubator/Glean, https://glean.software/docs/introduction/
- Date accessed: 2026-12-06
- Key findings: Closest architectural analog to Strata found: a system for collecting, deriving, and querying typed, schema-defined facts about source code.
  - Facts stored in RocksDB as an immutable DAG with automatic dedup; queried via "Angle", a typed Datalog-style logic language with derived facts.
  - Full indexers for C/C++, Hack, Haskell, JS/Flow, Python; ingests SCIP/LSIF for Rust, Go, TypeScript, Java, Python, .NET.
  - Built for monorepo scale ("billions of facts").
  - Directly relevant to Strata's fact store, schema design, and the "Datalog-like" query service in `architecture/overview.md`.

### Kythe (Google)
- Type: Documentation / repository
- URLs: https://kythe.io/, https://github.com/kythe/kythe/blob/master/RELEASES.md, https://en.wikipedia.org/wiki/Kythe
- Date accessed: 2026-12-06
- Key findings: Language-agnostic code-indexing ecosystem: instrumented build produces indexing facts → stored as a cross-reference graph → queried for code navigation/search.
  - Still releasing (v0.0.76, 2026-07) but the US-based team was laid off in April 2024 and replaced with a small maintenance team; community reports characterize it as near-dormant externally.
  - Indexers are build-integration-heavy (extractors per language tied to build instrumentation).
  - Cautionary data point on per-language extractor maintenance burden; also a design contrast (build-coupled indexing vs. Strata's build-model-first approach).

### Joern / Code Property Graph
- Type: Documentation / source
- URLs: https://joern.io/, https://docs.joern.io/, https://github.com/joernio/joern
- Date accessed: 2026-12-06
- Key findings: Open-source code-analysis platform generating language-agnostic Code Property Graphs (nodes/typed edges, AST+CFG+PDG layers) stored in OverflowDB, queried via a Scala/Gremlin DSL; includes taint analysis.
  - Parses ~12 languages "fuzzily" without requiring a working build (CDT, JavaParser, GraalVM JS, JavaCC Python, Ghidra binaries, Soot JVM, go.parser, PHP-Parser, ANTLR Ruby, SwiftSyntax, Roslyn C#).
  - Mature for C/C++ and Java.
  - Notable tension: CPG *is* a universal IR — Strata's `no-universal-ir` decision is a deliberate alternative; Joern is the existence proof that a normalized graph + DSL queries can work at scale, and a source of frontend/parser choices.

### CodeQL, Semgrep, Infer (program analysis engines)
- Type: Documentation / comparative studies
- URLs: https://docs.semgrep.dev/faq/comparisons/codeql, https://arxiv.org/html/2505.22052v2, https://lup.lub.lu.se/student-papers/record/9189955
- Date accessed: 2026-12-06
- Key findings: Three dominant open/freemium static-analysis approaches.
  - CodeQL (GitHub): extracts code facts into a deductive database, queried with the QL logic language — closest analog to Strata's "analysis engines + declarative rules" ambition; requires buildable code.
  - Semgrep: source-only pattern matching + intra/inter-procedural dataflow for a subset of languages; no build needed; YAML rules.
  - Infer (Meta): separation-logic-based memory/reasoning engine for C/C++/Java/etc. Comparative studies confirm CodeQL strongest precision, Semgrep fastest/most approachable.
  - Relevant to `architecture/analysis-engines.md` prioritization and to testing strategy (differential testing oracles).

### difftastic
- Type: Documentation / source
- URLs: https://difftastic.wilfred.me.uk/, https://github.com/Wilfred/difftastic, https://www.wilfred.me.uk/blog/2022/09/06/difftastic-the-fantastic-diff/
- Date accessed: 2026-12-06
- Key findings: Structural diff tool parsing 30+ languages with tree-sitter, converting trees to uniform s-expressions, and diffing via the autochrome shortest-path algorithm on a DAG of node pairs.
  - Direct prior art for Strata's `core::diff` semantic diff — but difftastic is *syntactic* (ignores semantics beyond parse trees) whereas Strata's snapshot model includes symbols/build targets/classifications.
  - Known weaknesses: poor scaling on large change sets, memory usage, fallback to line diff on parse errors.
  - Version 0.73.0 current.

### Zoekt, OpenGrok, Hound (code search)
- Type: Documentation / repositories
- URLs: https://github.com/sourcegraph/zoekt, https://sourcegraph.com/docs/admin/migration/opengrok, https://revisit.tech/blog/self-hosted-code-search-in-2026-revisit-zoekt-opengrok-and-hound-before-you-clone-another-fifty-repos-to-find-one-function/
- Date accessed: 2026-12-06
- Key findings: Zoekt (Go, BSD): trigram-indexed substring/regex search across repos — the engine behind Sourcegraph search; extremely fast, low resource use, no semantic navigation.
  - OpenGrok (Java, CDDL): Lucene full-text + Universal Ctags cross-references; dated UI, slow indexing.
  - Hound (Go, MIT): lightweight trigram regex search.
  - Relevant to Strata's planned "search index for identifiers and symbol lookup" storage component and to the repository scanner.

### github/stack-graphs
- Type: Source / crates.io
- URLs: https://github.com/github/stack-graphs, https://docs.rs/stack-graphs, https://github.github.io/stack-graph-docs/
- Date accessed: 2026-12-06
- Key findings: Rust library for incremental, language-agnostic name resolution based on scope-graphs formalism (TU Delft); designed to resolve names without build-system integration. **Archived/unmaintained** since ~2024 (last crate 0.14.1, Dec 2024) — GitHub no longer supports it.
  - Conceptually relevant to Strata's Tier-2 name resolution; cautionary example that a general name-resolution framework is hard to sustain.

### Language-server and compiler fact-export ecosystems
- Type: Documentation / repositories (assessed collectively)
- URLs: https://pkg.go.dev/golang.org/x/tools/go/analysis, https://clang.llvm.org/docs/LibTooling.html, https://github.com/microsoft/pyright, https://github.com/rust-lang/rust/blob/master/src/doc/rustdoc-json-types/README.md (rustdoc JSON), https://devblogs.microsoft.com/typescript/announcing-typescript-7-0/
- Date accessed: 2026-12-06
- Key findings: The realistic Tier-3+ backends per language: Go — `go/types`, `go/analysis`, gopls; C/C++ — libclang/libTooling, clangd indexer (powers scip-clang); Python — `ast`/`symtable`, pyright, `ty`; Rust — rust-analyzer itself, rustdoc JSON output, rustc internals; JavaScript/TS — TypeScript compiler API (in flux during the 7.x Go-native rewrite; stable API promised in 7.1), ts-morph, ESLint scope analysis; Java — javac plugins/`com.sun.source`, JavaParser, Eclipse JDT, Roslyn (C#).
  - These define what "compiler integration" concretely means per frontend.

### SemanticDB (Scala ecosystem)
- Type: Specification
- URL: https://scalameta.org/docs/semanticdb/ (referenced via SCIP design lineage)
- Date accessed: 2026-12-06
- Key findings: Text-document-attached semantic facts format pioneered in Scala; influenced SCIP's design. Minor relevance — evidence that attaching semantics to source text (rather than only build-time extraction) is a proven pattern, relevant to Strata's provenance/source-range model.

## Conclusion

### Milestone map: prior art → Strata roadmap

| Strata capability/phase | Closest prior art | What to take from it |
|---|---|---|
| Incremental analysis / scheduler (2.3, 2.7) | rust-analyzer + salsa | Query-graph memoization, early cutoff, durability tiers; salsa is a candidate dependency or design template |
| Fact store + provenance + queries (1.5 done, 2.3) | Glean | Typed schema-defined immutable facts, dedup, Datalog-style derived queries (Angle); SCIP/LSIF as interchange schemas |
| Semantic diff (`core::diff`, done) | difftastic | Tree-sitter → uniform tree → shortest-path matching; Strata can go further by diffing semantic snapshots, not just syntax |
| Tier-2 name resolution per language | stack-graphs (archived), gopls/go/types, rust-analyzer name resolution | stack-graphs shows the ambition and the maintenance risk; per-language compiler resolution is more tractable |
| Tier-3+ compiler integration | clang/libTooling, go/types, javac, tsc API, rust-analyzer/rustdoc JSON, Roslyn | Concrete extraction backends per language — the "compiler integrations" in frontend-model.md have real APIs to target |
| Analysis engines (2.2) | CodeQL (QL/deductive DB), Joern (CPG + DSL + taint), Semgrep (rules + intra-procedural dataflow), Infer (separation logic) | CodeQL/Glean validate "facts + declarative queries"; Joern validates normalized-graph + DSL but conflicts with no-universal-IR; Semgrep shows value of build-free analysis; Infer shows depth achievable in narrow domains |
| Code search / symbol index (proposed storage) | Zoekt (trigram index), OpenGrok (Lucene+ctags), SCIP indexers | Trigram indexing is cheap and proven for text; ctags-style symbol extraction is the baseline navigation tier |
| Cross-language semantic model (2.7) | SCIP, Glean schemas, Joern CPG, SemanticDB | Multiple working "language-agnostic fact" schemas exist — Strata's canonical semantic model should be compared against SCIP/Glean schemas before finalizing |
| Plugin/extension model (2.5) | Joern query DSL, Semgrep rule format, Glean custom schemas | All successful systems expose *declarative* extension surfaces (queries/rules/schemas), not arbitrary code plugins — informs Strata's sandboxing requirements |

### Key strategic observations

1. **Glean is the closest living relative.** Meta's system shares Strata's core bet: typed, provenance-carrying, schema-defined facts over source code, queried declaratively, at monorepo scale.
   - Strata's differentiators: multi-representation semantic fabric (not just a code graph), evidence/explanation as first-class output, concept inference, and semantic diffing.
   - Glean's Angle/Datalog approach and RocksDB fact storage are directly relevant to `storage-and-query.md`'s open questions.

2. **SCIP is becoming a standard.** With independent governance (CSC incl. Uber/Meta) and ~10 language indexers, SCIP is the de-facto interchange format for "resolved symbol" facts. Strata frontends emitting or ingesting SCIP-shaped data could interoperate with Sourcegraph, Glean, rust-analyzer, and Mozilla Searchfox ecosystems.

3. **The "facts + declarative queries" pattern keeps winning.** CodeQL (QL over extracted DB), Glean (Angle/Datalog over facts), Joern (Scala DSL over CPG), Semgrep (YAML rules) all converge on: extract facts once, query declaratively, iterate cheaply. This validates Strata's fact-store + analysis-engine split.

4. **Build-coupled vs. build-free is a real fork.** Kythe and CodeQL require instrumented builds (accurate, but high setup cost); Semgrep, Joern, tree-sitter, and difftastic work source-only (approximate, universal). Strata's build-model-first design sits between: parse build files to *inform* analysis without requiring builds to succeed.

5. **Universal IR remains contested.** Joern's CPG proves a normalized graph can power cross-language queries; Strata's `no-universal-ir` decision deliberately differs, keeping language-native facts primary and sharing only concepts. Both approaches have working precedents — Strata's choice trades Joern's query uniformity for fidelity.

6. **Maintenance burden is the dominant risk.** Kythe (near-dormant after layoffs), stack-graphs (archived), difftastic (chronic crashes/perf issues) show that language frontends and analyzers decay quickly. Strata's tiered model (degrade gracefully to lower tiers) and documented-subset approach are the right mitigations.

7. **Incrementality is table stakes for the ambitious version.** rust-analyzer/salsa demonstrate that interactive-scale analysis requires query-graph incremental computation with early cutoff; Strata's current batch pipeline will need this for the "incremental analysis" goal.

## Caveats and limitations

- Activity/maturity assessments are based on public signals (release dates, commit activity, governance announcements) as of 2026-12-06; several projects (Kythe, stack-graphs, Sourcegraph core) are in flux.
- Sourcegraph's main product repo is no longer publicly developed; SCIP persists under independent governance.
- Glean's "billion facts" scale claims are vendor statements; independent benchmarks are scarce.
- Joern is partially commercial-adjacent (Qwiet AI); community vs. commercial feature split may affect what open-source users get.
- This survey is breadth-first; each project deserves a deeper dive before Strata commits to interoperation (e.g., SCIP schema mapping, Glean Angle semantics).
- Language-server/compiler APIs change rapidly (notably the TypeScript 7.x rewrite); per-language extraction details will need re-verification at implementation time.

## Assumptions

- Strata's roadmap phases (per `docs/development/implementation-roadmap.md`) remain the frame for "milestones."
- Prior art is evaluated for architectural lessons and interop potential, not as dependencies (except possibly salsa/tree-sitter, already or potentially used).
- "Widely used" is judged by ecosystem presence, adoption signals, and longevity rather than raw user counts.

## Project consequence

- ** storage-and-query:** Glean (Angle/Datalog + immutable deduplicated fact DAG) and SCIP (interchange schema) are the primary references for the fact-store and query-service design; trigram indexing (Zoekt) for the search-index component.
- **analysis-engines:** CodeQL/Joern/Semgrep/Infer define the engine landscape; recommend evaluating a declarative rule/query layer early (Phase 2.2+) rather than only hardcoded analyses.
- **frontend-model:** compiler-integration section now has concrete backends per language (go/types, libTooling, javac, tsc API, rust-analyzer/rustdoc JSON, Roslyn); Kythe/stack-graphs are cautionary precedents for build-coupled and standalone name-resolution approaches.
- **semantic fabric (2.7):** compare the canonical semantic model against SCIP and Glean schemas before adding language #4, per roadmap guidance.
- **testing:** CodeQL/Semgrep/Infer outputs could serve as differential-testing oracles for specific languages/analyses.
- **diff:** difftastic is the reference for tree-based structural diffing; Strata's semantic-snapshot diff is a superset opportunity.

## Date

2026-12-06

## Related decisions

- [`decisions/no-universal-ir.md`](../decisions/no-universal-ir.md) — Joern/CPG is the main counterexample precedent
- [`decisions/evidence-first.md`](../decisions/evidence-first.md) — provenance model aligns with Glean/SCIP fact-attribution patterns
- [`decisions/canonical-semantic-model.md`](../decisions/canonical-semantic-model.md) — should be checked against SCIP/Glean schemas
- [`decisions/variant-dimension.md`](../decisions/variant-dimension.md) — compiler-version attachment mirrors SCIP/Kythe practice
- [`research/programming-language-landscape.md`](programming-language-landscape.md) — companion research on language versions/usage
- [`research/real-world-corpus-projects.md`](real-world-corpus-projects.md) — companion research on real-world projects for the testing corpus
