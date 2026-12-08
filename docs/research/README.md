# Research Notes

This directory contains durable research notes for Strata. Research notes record investigations into external facts that inform decisions or implementations.

## Overview

Research notes are for external facts that could change, not for project-specific observations. Project-specific information belongs in documentation (project-status, repository-map, etc.).

## When to create a research note

Create a research note when:

1. **A decision depends on external facts:** e.g., choosing between storage technologies
2. **Implementation requires understanding external systems:** e.g., compiler APIs, library behavior
3. **A design choice has trade-offs that need investigation:** e.g., performance characteristics
4. **Prior work exists that should be understood:** e.g., similar systems, academic papers
5. **Compatibility or standards need verification:** e.g., language specifications, protocol standards

Do not create research notes for:
- Information readily available in existing documentation
- Questions that can be answered by inspecting the codebase
- Project-specific observations (those go in other docs)

## Research note format

Each research note should include:

- **Title:** Concise title describing the question
- **Question:** The exact question being researched
- **Context:** What decision or implementation depends on this research
- **Sources:** List each source with type, URL/reference, date, version, and key findings
- **Conclusion:** What you learned
- **Caveats and limitations:** What is uncertain or incomplete
- **Assumptions:** What assumptions you're making
- **Project consequence:** How this affects the project
- **Date:** When the research was conducted
- **Related decisions:** Links to decision records this research informs

See [`../development/research-protocol.md`](../development/research-protocol.md) for details and an example.

## Research notes index

| Title | Question | Date | Related Decisions |
|-------|----------|------|-------------------|
| Git and GitHub Integration | How should Strata integrate git, GitHub CLI (gh), CI/CD, and release workflows? | 2026-12-06 | [`branching-strategy.md`](../decisions/branching-strategy.md) |
| Programming Language Landscape | Which languages matter for Strata (implementation + frontend targets), what versions are common, and what do typical projects look like? | 2026-12-06 | [`core-platform-language.md`](../decisions/core-platform-language.md), [`variant-dimension.md`](../decisions/variant-dimension.md), [`canonical-semantic-model.md`](../decisions/canonical-semantic-model.md) |
| Prior-Art Open-Source Projects | Which mature open-source systems (rust-analyzer, Glean, SCIP, Kythe, Joern, CodeQL/Semgrep/Infer, difftastic, Zoekt, stack-graphs, language-server ecosystems) map to Strata's milestones, and what should Strata learn or interoperate with? | 2026-12-06 | [`no-universal-ir.md`](../decisions/no-universal-ir.md), [`evidence-first.md`](../decisions/evidence-first.md), [`canonical-semantic-model.md`](../decisions/canonical-semantic-model.md), [`variant-dimension.md`](../decisions/variant-dimension.md) |
| Real-World Corpus Projects | Which large open-source projects (Linux, Firefox/Thunderbird, Kubernetes, VS Code, Proton repos, etc.) should serve as Strata's real-world corpus/benchmark targets? | 2026-12-06 | [`sample-project.md`](../decisions/sample-project.md), [`variant-dimension.md`](../decisions/variant-dimension.md) |
| Per-Project Config Files | Should Strata define a project-local config file (like `.gitignore`/`sonar-project.properties`/`.clangd`) for directives that can't be inferred — file selection, analysis selection, semantic hints — and what format/discovery/precedence should it use? | 2026-12-06 | [`evidence-first.md`](../decisions/evidence-first.md), [`variant-dimension.md`](../decisions/variant-dimension.md), [`no-universal-ir.md`](../decisions/no-universal-ir.md) |

## Creating a research note

1. **Check for existing research:** Search this directory for similar research
2. **Use the format:** Follow the format in the research protocol
3. **Be specific:** Focus on a clear question
4. **Prefer primary sources:** Official docs, specs, source code
5. **Record dates and versions:** Sources change over time
6. **Link to decisions:** If research informs a decision, link to it

## Reusing research

Before conducting new research:

1. Check this directory for existing research notes
2. Verify the source information is still current (check dates, versions)
3. If the research is still valid, reuse it
4. If outdated, update the existing note rather than creating a new one

## Linking research to decisions

When a decision is made based on research:

1. Create or update the decision record
2. Link from the decision record to the research note
3. Update the research note's "Related decisions" section
4. Summarize the research conclusion in the decision record

## Research vs. documentation

- **Research:** External facts (e.g., "How does Tree-sitter work?")
- **Documentation:** Project-specific information (e.g., "We use Tree-sitter for Python parsing")

Keep these distinct. Research notes go here. Project observations go in documentation.

## Open questions

- **Research tooling:** Should we use a dedicated tool for managing research notes?
- **Source archiving:** Should we archive copies of sources in case they disappear?
- **Review process:** Should research notes be reviewed like code?

## Related documentation

- [`../development/research-protocol.md`](../development/research-protocol.md) — Research protocol

## Evidence basis

Research notes exist for git/GitHub integration and the programming language landscape; the repository itself contains no analysis implementation beyond the documented workspace.

## Last updated

2026-12-08
