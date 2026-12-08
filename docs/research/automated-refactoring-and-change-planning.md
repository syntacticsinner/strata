# Automated refactoring, codemods, and semantic change planning for Strata

## Question

How should Strata support automated refactoring and codemods without becoming an unsafe source-to-source rewriting engine or duplicating mature language-specific transformation tools?

## Context

Strata's product direction includes evidence-backed refactoring, architecture migration support, generated-code navigation, semantic diffs, and agent-facing change planning. Existing planning already treats semantic diff and impact analysis as core capabilities, but it does not yet define how Strata should relate to codemods, AST rewriters, compiler-aware refactorings, LSP assists, or agent-generated edits.

This note checks representative codemod/refactoring systems to determine where Strata should participate: discovery, planning, transformation, verification, or all four with strict boundaries.

## Sources

### jscodeshift
- Type: Official documentation
- URLs:
  - https://jscodeshift.com/overview/introduction
  - https://jscodeshift.com/build/api-reference/
  - https://jscodeshift.com/run/cli/
- Date accessed: 2026-12-08
- Key findings:
  - jscodeshift is a toolkit for building/running codemods over JavaScript and TypeScript files.
  - It parses code into an AST, applies transforms, and prints modified code while trying to preserve style through recast.
  - Codemods commonly split work into detection and transformation passes; detection can reduce the AST search space before precise filtering.
  - The CLI supports dry runs, parser selection, file extensions, parallelism, and running transforms from files or URLs.

### ast-grep
- Type: Official documentation
- URLs:
  - https://ast-grep.github.io/
  - https://ast-grep.github.io/guide/rewrite-code
  - https://ast-grep.github.io/guide/quick-start
- Date accessed: 2026-12-08
- Key findings:
  - ast-grep is a polyglot structural search/rewrite tool that matches AST structure rather than raw text.
  - Patterns can use metavariables; rewrites can be inline `--rewrite` strings or YAML `fix` rules.
  - Interactive mode and update-all modes show that codemod UX requires preview/approval or explicit automation choices.
  - Structural rules are powerful for syntactic migrations but are not automatically type-aware or cross-file semantic proofs.

### OpenRewrite
- Type: Official documentation
- URLs:
  - https://docs.openrewrite.org/
  - https://docs.openrewrite.org/concepts-and-explanations/recipes
  - https://docs.openrewrite.org/concepts-and-explanations/lossless-semantic-trees
  - https://docs.openrewrite.org/concepts-and-explanations/visitors
  - https://docs.openrewrite.org/running-recipes/getting-started
- Date accessed: 2026-12-08
- Key findings:
  - OpenRewrite is an automated refactoring ecosystem built around recipes and visitors applied to Lossless Semantic Trees.
  - LSTs preserve formatting while carrying type attribution, enabling more accurate matching than plain AST patterns.
  - Recipes can be composed for framework migrations and run through build-tool integrations such as Gradle/Maven plugins.
  - The model separates search/refactoring operations into managed recipes and visitors, with results reviewed as diffs before commit.

### ts-morph
- Type: Official documentation
- URLs:
  - https://ts-morph.com/
  - https://ts-morph.com/manipulation/
  - https://ts-morph.com/manipulation/renaming
  - https://ts-morph.com/details/source-files
- Date accessed: 2026-12-08
- Key findings:
  - ts-morph wraps the TypeScript compiler API for programmatic navigation and manipulation of TypeScript/JavaScript.
  - It supports compiler-aware renames across files, file/directory moves/copies/deletes, in-memory changes, and explicit save boundaries.
  - Rename behavior can control comments/strings and prefix/suffix text for imports/exports, showing that even "simple" renames have semantic edge cases.
  - This is a strong example of compiler-backed refactoring being more accurate but also more language/toolchain-specific.

### rust-analyzer assists
- Type: Official documentation/source documentation
- URLs:
  - https://rust-analyzer.github.io/book/assists.html
  - https://rust-lang.github.io/rust-analyzer/ide_assists/index.html
  - https://rust-analyzer.github.io/book/features.html
- Date accessed: 2026-12-08
- Key findings:
  - rust-analyzer assists are small local refactorings/code actions triggered by editor context.
  - Assist guidelines emphasize narrow applicability, preserving semantics where possible, and avoiding noisy always-on actions.
  - Assists include quick fixes, generation, refactoring, extract, inline, and rewrite categories.
  - This supports Strata exposing refactor suggestions as scoped, evidence-backed actions rather than global rewrites.

### LibCST
- Type: Official documentation
- URLs:
  - https://libcst.readthedocs.io/en/stable/
  - https://libcst.readthedocs.io/en/stable/codemods.html
  - https://libcst.readthedocs.io/en/stable/codemods_tutorial.html
  - https://libcst.readthedocs.io/en/latest/visitors.html
- Date accessed: 2026-12-08
- Key findings:
  - LibCST parses Python into a Concrete Syntax Tree that preserves formatting details such as comments and whitespace.
  - It provides visitor/transformer APIs and a codemod framework with metadata, multi-pass transforms, command-line execution, blacklisting, and formatter integration.
  - `transform_module()` returns success/failure/skip/exit results rather than raising for ordinary codemod outcomes.
  - This is another example of format-preserving, language-specific transformation infrastructure.

### codemod.com workflow example
- Type: Official documentation
- URL: https://docs.codemod.com/community/workflows/getting-started
- Date accessed: 2026-12-08
- Key findings:
  - A workflow can combine ast-grep rules, per-file callbacks, shell commands, approval steps, and tests.
  - Dry-run mode executes steps without writing files and prints the diff that would be applied.
  - This illustrates a practical pattern: declarative rewrites plus procedural checks plus verification, not a single unsafe rewrite pass.

## Conclusion

### Strata should plan and verify changes more than it should rewrite code

The surveyed systems show that mature refactoring is language-specific, format-sensitive, and often requires type information, compiler APIs, or carefully preserved concrete syntax. Strata should not try to become a universal codemod engine. Its differentiator is the semantic evidence around a change:

- which entities are affected
- which references/callers/tests/configurations are impacted
- which variants apply
- what confidence/provenance supports the plan
- what could break or remain unknown
- how to verify the result

The recommended boundary is:

1. **Strata discovers and plans.** It identifies candidate refactorings, computes blast radius, gathers evidence, states preconditions, and produces a structured change plan.
2. **Specialized tools transform.** jscodeshift, ast-grep, OpenRewrite, ts-morph, LibCST, rust-analyzer assists, LSP code actions, or custom plugins perform the actual edits using their language-appropriate machinery.
3. **Strata verifies.** After a change, Strata can rerun relevant analyses, compare semantic snapshots, check affected entities/tests/build commands, and report residual risks.

### Refactoring should be modeled as a change plan, not a patch

A future `strata-change-plan/1` or equivalent payload should include:

- change intent and target entity/query
- selected variant/configuration/profile
- affected entities, references, files, concepts, and tests
- proposed operations as structured steps or references to external codemod/assist recipes
- preconditions and assumptions
- confidence/provenance for each impact claim
- known unknowns and unsupported constructs
- verification plan: tests, build commands, analyses, semantic diff checks
- dry-run/diff-preview requirements
- approval/risk level and rollback notes

This keeps Strata useful even when it cannot perform the edit itself.

### Use transformation tiers

Recommended tiers for change support:

1. **Structural/syntactic codemods** — ast-grep/jscodeshift/LibCST-style pattern rewrites for local, well-understood migrations.
2. **Compiler/language-service refactorings** — ts-morph, rust-analyzer assists, clangd/LSP code actions, Java/JDT tooling for rename/move/extract/inline operations.
3. **Semantic change planning** — Strata computes cross-file/cross-language impact and verification for changes that tools cannot safely infer alone.
4. **Verified multi-step migrations** — recipes/workflows compose transformations, tests, build checks, and semantic diff validation.

Strata should initially emphasize tiers 3 and the planning/verification side of tier 4, while interoperating with tiers 1 and 2.

### Safety and UX requirements

- Dry-run and diff preview should be the default for any automated change.
- Human approval should be required for broad, destructive, generated-code, or cross-module changes.
- Codemods should be scoped as narrowly as possible; noisy always-on suggestions reduce trust.
- Generated code, vendored code, and unsupported constructs must be explicitly excluded or marked.
- Semantic claims must distinguish observed references from inferred impact.
- Post-change verification should include semantic diff and affected-analysis reruns where feasible.
- Transformation tools remain responsible for syntax correctness; Strata remains responsible for semantic evidence and risk communication.

## Caveats and limitations

- Codemod ecosystems are language- and framework-specific; no surveyed tool provides a universal safe semantic refactoring model.
- Structural pattern rewrites can be fast and useful but are not proof of semantic safety.
- Compiler-backed refactorings are more accurate but require toolchains, dependencies, and language-specific integrations.
- OpenRewrite's type-attributed LSTs are Java-centric in practice; the pattern is useful, not directly portable.
- rust-analyzer assist guidelines are Rust/LSP-specific but illustrate broadly applicable UX constraints.
- Strata cannot verify every possible edit; verification coverage must be explicit and bounded.

## Assumptions

- Users want help planning and verifying changes at least as much as they want automatic edits.
- Coding agents will increasingly perform edits; Strata's role is to ground those edits in semantic evidence.
- Language-specific codemod tools will continue to evolve faster than Strata can support every transformation natively.
- A structured change-plan contract is more durable than a universal rewrite DSL.

## Project consequence

- Add a future `strata-change-plan/1` payload and change-planning queries to the plugin/query contract planning.
- Update LT9 agent-facing workflows to include pre-change impact review and post-change verification, not just context retrieval.
- Consider a new long-term workstream or expand LT4/LT9 for "assisted change planning and verified refactoring."
- Add research-backlog questions for change-plan schema, codemod interoperability, and verification semantics.
- Keep actual source rewriting out of core unless a later decision proves a narrow, high-value use case.

## Date

2026-12-08

## Related decisions

- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)
- [`../decisions/no-universal-ir.md`](../decisions/no-universal-ir.md)
- [`../decisions/canonical-semantic-model.md`](../decisions/canonical-semantic-model.md)
- [`../decisions/variant-dimension.md`](../decisions/variant-dimension.md)
- [`../decisions/plugin-runtime.md`](../decisions/plugin-runtime.md)

## Related planning documents

- [`../planning/long-term-vision.md`](../planning/long-term-vision.md)
- [`../planning/mid-term-phase-3-4.md`](../planning/mid-term-phase-3-4.md)
- [`../planning/integration-contracts.md`](../planning/integration-contracts.md)
- [`../planning/research-backlog.md`](../planning/research-backlog.md)
- [`agent-facing-semantic-interfaces.md`](agent-facing-semantic-interfaces.md)
- [`lsp-and-editor-integration.md`](lsp-and-editor-integration.md)
- [`plugin-and-build-sandboxing.md`](plugin-and-build-sandboxing.md)
