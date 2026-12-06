# Research Protocol

This document describes how to conduct and record research for Strata. It is process guidance; research notes record evidence for decisions.

## Overview

Research should only be done when it could affect a decision or implementation. The goal is to record durable, reusable knowledge rather than one-off investigations.

## When to conduct research

Conduct research when:

1. **A decision depends on external facts:** e.g., choosing between storage technologies
2. **Implementation requires understanding external systems:** e.g., compiler APIs, library behavior
3. **A design choice has trade-offs that need investigation:** e.g., performance characteristics of an approach
4. **Prior work exists that should be understood:** e.g., similar systems, academic papers
5. **Compatibility or standards need verification:** e.g., language specifications, protocol standards

Do not conduct research for:
- Curiosity without a decision context
- Information that is readily available in existing documentation
- Questions that can be answered by inspecting the codebase

## Research process

### 1. Define the question

Be specific about what you're trying to learn:

**Bad:** "How does Rust work?"
**Good:** "How does Rust's borrow checker represent lifetimes in its MIR, and can we extract that information for semantic analysis?"

Record:
- The exact question
- What decision or implementation depends on the answer
- The urgency (is this blocking something?)

### 2. Identify sources

Prefer primary sources in this order:

1. **Official documentation:** Language specs, API docs, official tutorials
2. **Source code:** The actual implementation of the system you're researching
3. **Specifications:** RFCs, standards, protocol definitions
4. **Academic papers:** For algorithms, theoretical foundations
5. **Blog posts and articles:** Only when primary sources are unavailable

Avoid:
- Uncited claims on forums
- Outdated documentation (check dates)
- Marketing materials that lack technical detail

### 3. Conduct the investigation

- Take notes as you go
- Record exact quotes or code snippets when relevant
- Note the date you checked each source (sources can change)
- Capture URLs or references for reproducibility
- Note version information (e.g., "Rust 1.75.0 documentation")

### 4. Evaluate the evidence

- Is the source authoritative?
- Is the information current?
- Are there conflicting sources?
- Is there missing information?
- What are the caveats or limitations?

### 5. Draw a conclusion

State clearly:
- What you learned
- What remains unknown
- What assumptions you're making
- What would invalidate your conclusion

### 6. Record the research

Create a research note in [`../research/`](../research/) with the information below.

## Research note format

Each research note should include:

### Title

Concise title describing the question.

### Question

The exact question being researched.

### Context

What decision or implementation depends on this research?

### Sources

List each source with:
- Source type (documentation, source code, paper, etc.)
- URL or reference
- Date accessed
- Version (if applicable)
- Key findings from this source

### Conclusion

What you learned from the investigation.

### Caveats and limitations

What is uncertain, incomplete, or could change?

### Assumptions

What assumptions are you making?

### Project consequence

How this research affects the project (decision, implementation, design).

### Date

When the research was conducted.

### Related decisions

Link to any decision records this research informs.

## Example research note

```markdown
# Rust MIR lifetime representation

## Question
How does Rust's borrow checker represent lifetimes in its MIR, and can we extract that information for semantic analysis?

## Context
We need to decide whether to integrate with Rust's MIR for lifetime analysis or implement our own. This affects the design of the Rust frontend.

## Sources

### Rust Reference Documentation
- Type: Official documentation
- URL: https://doc.rust-lang.org/reference/mir.html
- Date accessed: 2026-12-06
- Version: Rust 1.75.0
- Key findings: MIR represents lifetimes as regions, but the documentation is sparse on exact representation details.

### Rust Compiler Source Code
- Type: Source code
- Repository: https://github.com/rust-lang/rust
- Date accessed: 2026-12-06
- Version: 1.75.0
- Key findings: Lifetimes are represented as `Region` types in the compiler. The MIR contains `Region` annotations on borrows and references. The representation is internal and not part of the stable API.

### Rust MIR docs
- Type: Blog post / unofficial docs
- URL: https://rust-lang.github.io/rustc-guide/mir/index.html
- Date accessed: 2026-12-06
- Key findings: Provides more detail on MIR structure, but lifetime representation is still not fully documented.

## Conclusion
Rust's MIR does represent lifetimes as regions, but the representation is internal to the compiler and not part of a stable API. Extracting this information would require:
1. Using internal compiler APIs (unstable, version-specific)
2. Parsing compiler debug output (fragile)
3. Inferring lifetimes from source (approximate)

## Caveats and limitations
- Internal compiler APIs may change between versions
- Documentation is incomplete
- No stable export format for MIR lifetime information

## Assumptions
- We need precise lifetime information for the use cases we're considering
- Approximate lifetime inference from source would not be sufficient

## Project consequence
This suggests that deep Rust lifetime analysis through MIR integration is high-risk due to instability. We should:
1. Start with approximate lifetime inference from source
2. Revisit MIR integration if Rust stabilizes export APIs
3. Consider contributing to Rust if we need stable APIs

## Date
2026-12-06

## Related decisions
- [ ] Create decision record: Rust frontend lifetime analysis approach
```

## Distinguishing external facts from project observations

When recording research:

- **External facts:** Information about the outside world (e.g., "PostgreSQL supports JSONB")
- **Project observations:** Things you discovered about this project (e.g., "The current implementation uses SQLite")

Keep these distinct. External facts go in research notes. Project observations go in documentation (project-status, repository-map, etc.).

## Handling conflicting or incomplete evidence

When sources conflict:

1. Note the conflict explicitly
2. Evaluate source authority (which is more trustworthy?)
3. Check dates (is one source outdated?)
4. If unresolved, state the uncertainty
5. Choose a reversible path where practical

When information is incomplete:

1. State what is known
2. State what is unknown
3. Identify what would resolve the uncertainty
4. Proceed with reasonable assumptions, documented as such

## Linking research to decisions

Research should inform decisions. When a decision is made based on research:

1. Create or update the decision record
2. Link from the decision record to the research note
3. Summarize the research conclusion in the decision record
4. Note the date the research was conducted

## Reusing research

Before conducting new research:

1. Check [`../research/`](../research/) for existing research notes
2. Verify the source information is still current (check dates, versions)
3. If the research is still valid, reuse it
4. If outdated, update the existing note rather than creating a new one

## Research vs. documentation

Research is for external facts that could change. Documentation is for project-specific information that should stay relatively stable.

- **Research:** "How does Tree-sitter's incremental parsing work?" (external fact)
- **Documentation:** "We use Tree-sitter for syntax parsing in the Python frontend" (project fact)

## Open questions

- **Research tooling:** Should we use a dedicated tool for managing research notes?
- **Source archiving:** Should we archive copies of sources (docs, papers) in case they disappear?
- **Review process:** Should research notes be reviewed like code?

## Related documentation

- [`lifecycle.md`](lifecycle.md) — Development lifecycle
- [`../research/README.md`](../research/README.md) — Research notes index

## Evidence basis

This document is based on knowledge management best practices. It is a research protocol; implementation state is tracked separately in `project-status.md`.

## Last updated

2026-12-06
