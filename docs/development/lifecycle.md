# Development Lifecycle

This document describes the development lifecycle for working on Strata. It is process guidance; implementation state is tracked in `project-status.md`.

## Overview

The development lifecycle guides how future work should be researched, planned, implemented, tested, reviewed, and documented. The goal is to make changes predictable, verifiable, and well-documented.

## Task framing

Before starting implementation:

1. **Understand the task:** What is being asked for? What are the acceptance criteria?
2. **Identify the task type:** Implementation, research, documentation, or audit?
3. **Check the current state:** What exists today? What is proposed? See [`project-status.md`](../project-status.md)
4. **Identify dependencies:** What other work must be done first?
5. **Estimate scope:** Is this a small change or a multi-step effort?

For multi-step tasks, use the `todo_write` tool to create a task list. Keep tasks specific and actionable.

## Repository reconnaissance

Before making changes:

1. **Read relevant documentation:** Architecture docs, decision records, prior work
2. **Inspect the code:** Find relevant files, understand existing patterns
3. **Check dependencies:** What does this code depend on? What depends on it?
4. **Look for tests:** Are there existing tests for this area?
5. **Check configuration:** Are there relevant config files, build settings?

**Do not guess about implementation.** Base your understanding on inspected files and evidence.

## Research and source quality

When research is needed:

1. **Define the question:** What specific decision or implementation depends on this research?
2. **Use the research protocol:** See [`research-protocol.md`](research-protocol.md)
3. **Prefer primary sources:** Official documentation, specifications, source code
4. **Record findings:** Create a research note in [`../research/`](../research/)
5. **Link to decisions:** If research informs a decision, link from the decision record

When inspecting source code:
- Verify claims by reading the actual implementation
- Check version control history for context
- Look for related issues or discussions
- Check test coverage for the area you're modifying

## Architectural alternatives and decision records

For significant architectural choices:

1. **Identify alternatives:** What are the reasonable options?
2. **Evaluate trade-offs:** Pros, cons, risks, and unknowns
3. **Check existing decisions:** Has this been decided before? See [`../decisions/`](../decisions/)
4. **Create a decision record:** If no record exists, create one following the format in [`../decisions/README.md`](../decisions/README.md)
5. **Get alignment:** For major decisions, ensure alignment with the technical direction

Do not silently make architectural changes that deviate from the proposed direction without creating a decision record.

## Implementation planning

Before coding:

1. **Break down the work:** Identify the smallest useful increment
2. **Identify risks:** What could go wrong? What are the unknowns?
3. **Plan verification:** How will you test this? What commands will you run?
4. **Identify documentation updates:** What docs need to change?
5. **Check dependencies:** Are there blocking issues or prerequisites?

See [`implementation-planning.md`](implementation-planning.md) for a detailed template.

## Implementation

When implementing:

1. **Follow existing patterns:** Match the code style and conventions in the repository
2. **Keep changes focused:** One task at a time; avoid scope creep
3. **Write tests as you go:** Don't leave testing for the end
4. **Handle errors explicitly:** Don't silently swallow errors
5. **Document non-obvious code:** Why, not just what

**Do not add or remove comments unless asked.** Follow the existing code style.

## Testing and verification

After implementing:

1. **Run the project's tests:** Ensure all tests pass
2. **Run the project's build:** Ensure the project builds successfully
3. **Run linters and type checkers:** If the project has them
4. **Test the specific change:** Verify the new behavior works as intended
5. **Check for regressions:** Ensure existing functionality isn't broken

If you cannot find verification commands, ask the user and suggest saving them to project configuration.

See [`testing.md`](testing.md) for detailed testing expectations.

## Handling failures and unsupported cases

When encountering failures:

1. **Understand the failure:** What is the error? What is the root cause?
2. **Check for known issues:** Is this documented in [`risks-and-unknowns.md`](../risks-and-unknowns.md)?
3. **Search for similar issues:** Has this been encountered before?
4. **Propose a solution:** What would fix it? What are the trade-offs?
5. **Ask for help if needed:** Don't spin indefinitely on a blocker

For unsupported cases (e.g., a language feature not yet handled):
- Represent the limitation explicitly in the model
- Document it as a known gap
- Don't silently pretend the feature doesn't exist

## Documentation updates

After implementation:

1. **Update project status:** If a subsystem was added or changed, update [`project-status.md`](../project-status.md)
2. **Update repository map:** If new directories or subsystems were added, update [`repository-map.md`](../repository-map.md)
3. **Update architecture docs:** If architectural decisions were made, update relevant architecture docs
4. **Update decision records:** If a decision was made or changed, update the decision record
5. **Check for stale references:** Ensure documentation links are still valid

**Keep one canonical location for each important fact.** Link rather than copy.

## Review and handoff

Before completing the task:

1. **Self-review:** Did you meet the acceptance criteria? Are there edge cases you missed?
2. **Check documentation:** Is the change documented? Will the next agent understand it?
3. **Prepare a handoff:** Summarize what you did, what remains, and where to look

See [`handoff-template.md`](handoff-template.md) for a handoff template.

## Permission boundaries

The following actions require explicit user authorization:

- Running arbitrary project commands or build scripts
- Executing code from the repository
- Installing dependencies
- Accessing external services or APIs
- Modifying security policies or compliance controls
- Destructive operations (deleting databases, force-pushing, rewriting history)
- Executing untrusted plugins or build evaluation

If you encounter a permission error that blocks necessary work, use the `request_scope` tool.

## Continuous improvement

After completing a task:

1. **Reflect on the process:** What went well? What could be improved?
2. **Update documentation:** If you discovered missing or unclear documentation, add it
3. **Suggest improvements:** If the process could be better, note it in the relevant docs
4. **Track learnings:** If you discovered something useful for future work, record it

## Related documentation

- [`implementation-planning.md`](implementation-planning.md) — Implementation planning template
- [`implementation-roadmap.md`](implementation-roadmap.md) — Suggested implementation sequence
- [`testing.md`](testing.md) — Testing expectations
- [`research-protocol.md`](research-protocol.md) — How to conduct research
- [`handoff-template.md`](handoff-template.md) — Handoff template

## Evidence basis

This document is based on software development best practices and the accompanying technical blueprint. It is process guidance; the repository now contains the Phase 1 vertical slice and early Phase 2 increments.

## Last updated

2026-12-06
