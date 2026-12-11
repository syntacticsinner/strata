# Agent Instructions for Strata

This document provides concise, high-priority instructions for AI agents working in this repository. Keep this file short enough to read at the start of each task. Detailed procedures are in linked documents.

## Before starting any task

1. **Read the current state:** [`docs/project-status.md`](docs/project-status.md) — know what exists today vs. what is proposed
2. **Understand the architecture:** [`docs/architecture/overview.md`](docs/architecture/overview.md) — grasp the intended technical direction
3. **Check for relevant decisions:** [`docs/decisions/`](docs/decisions/) — see if architectural decisions affect your task
4. **Identify the task type:** Is this implementation, research, documentation, or an audit?
5. **Check for a matching skill:** Repeated workflows may have a skill in `.devin/skills/` — see [`docs/development/agent-skills.md`](docs/development/agent-skills.md)
6. **Autonomous sessions:** If started via the `kickoff` skill (`/kickoff [type] [effort] [focus]`), follow [`docs/development/agent-session-types.md`](docs/development/agent-session-types.md) — types are `work` (implementation, canonical procedure in `agent-kickoff-prompt.md`), `research`, and `plan` — and apply the cadence rules in [`docs/development/agent-cadence.md`](docs/development/agent-cadence.md): audits, decisions, research, and reports are expected at their triggers or require a recorded deferral

## Task-specific guidance

### Implementation tasks

1. **Plan before coding:** Read [`docs/development/implementation-planning.md`](docs/development/implementation-planning.md)
2. **Choose the right scope:** Start with the smallest useful increment. See the implementation roadmap in [`docs/development/implementation-roadmap.md`](docs/development/implementation-roadmap.md)
3. **Follow the architecture:** The technical blueprint is in [`docs/architecture/`](docs/architecture/). Do not deviate from major architectural decisions without creating a decision record
4. **Write tests:** Every substantial feature needs tests. See [`docs/development/testing.md`](docs/development/testing.md) for expectations
5. **Update documentation:** When you complete work, update relevant docs (project-status, repository-map, architecture entries if applicable)

### Research tasks

1. **Define the question:** What specific decision or implementation depends on this research?
2. **Use the research protocol:** [`docs/development/research-protocol.md`](docs/development/research-protocol.md)
3. **Record findings:** Create a note in [`docs/research/`](docs/research/) or update an existing one
4. **Link to decisions:** If research informs a decision, link from the decision record to the research note

### Documentation tasks

1. **Check evidence:** Base descriptions on inspected files, not assumptions
2. **Mark uncertainty:** Distinguish "implemented" from "proposed" from "experimental"
3. **Update triggers:** Note when a document should be updated (e.g., "update when X subsystem changes")
4. **Keep canonical info in one place:** Link rather than copy
5. **Update dates:** When modifying documentation, update the "Last updated" date at the bottom of the file to the current date

### Audit tasks

1. **Choose the right scale:** See [`docs/audits/audit-scales.md`](docs/audits/audit-scales.md) for guidance
2. **Use the template:** See [`docs/audits/audit-template.md`](docs/audits/audit-template.md)
3. **Record findings:** Use the finding format in [`docs/audits/finding-format.md`](docs/audits/finding-format.md)
4. **Update the findings index:** [`docs/audits/findings-index.md`](docs/audits/findings-index.md)

### Reports

For major missions or milestones, create a report in [`docs/reports/`](docs/reports/). For routine tasks, use the handoff template instead. See [`docs/reports/README.md`](docs/reports/README.md) for guidance.

### GitHub workflow

Use GitHub CLI (`gh`) for GitHub operations:

**Creating issues:**
```bash
gh issue create --template bug_report.yml --title "Issue title" --body-file ./issue-details.md
```

**Creating PRs:**
```bash
gh pr create --title "feat: add feature" --body "Description" --base main
```

**Viewing CI status:**
```bash
gh run view --log
gh run list
```

**Linking commits to issues:**
Use conventional commits with issue references: `fix: handle edge case (#123)`

**Branching:**
- Use feature branches: `feature/description`, `fix/description`, `docs/description`
- Base all branches on `main`
- Merge via PR only

**Conventional commits:**
Use format: `type(scope): description`
Types: `feat`, `fix`, `docs`, `refactor`, `test`, `chore`, `ci`, `build`, `style`, `perf`, `revert`
Breaking changes: add `!` after type or `BREAKING CHANGE:` in footer
PR titles must follow the same convention (enforced by CI) because
squash-merge messages feed release-plz.

**Releases:**
release-plz opens a `chore(release): vX.Y.Z` PR after releasable
commits land on `main`; merging it tags `vX.Y.Z` and creates the GitHub
release. See [`docs/decisions/release-process.md`](docs/decisions/release-process.md).

See [research note](docs/research/git-github-integration.md) for details.

## Actions requiring permission

**Do not perform these actions without explicit user authorization:**

- Running arbitrary project commands or build scripts
- Executing code from the repository
- Installing dependencies
- Accessing external services or APIs
- Modifying security policies or compliance controls
- Destructive operations (deleting databases, force-pushing, rewriting history)
- Executing untrusted plugins or build evaluation

If you encounter a permission error that blocks necessary work, use the `request_scope` tool.

## Handoff to the next agent

When completing a task, provide:

1. **What you did:** Brief summary of changes
2. **What you inspected:** Files and areas examined
3. **What remains:** Unfinished work or follow-up tasks
4. **Where to look:** Relevant documentation and code paths
5. **Uncertainty:** Anything you couldn't verify or remains unknown

Do not expect the next agent to reread the entire repository. Give them enough context to continue efficiently.

## Verification

Before considering a task complete:

- Run relevant verification steps (lint, typecheck, build, tests) based on what you changed
- Check that documentation updates are consistent with code changes
- Verify that you haven't introduced security issues (no secrets, no unsafe input handling)
- If you cannot find verification commands, ask the user and suggest saving them to project configuration

## Common mistakes to avoid

- **Guessing about implementation:** Inspect before asserting
- **Confusing proposed with implemented:** The technical blueprint is a proposal, not evidence of existing code
- **Silent side effects:** Never run commands that modify files or access external services without authorization
- **Over-documenting:** Keep documentation navigable, not a substitute for reading code
- **Under-documenting:** Record uncertainty and evidence sources so others can verify

## If you're stuck

1. Check [`docs/risks-and-unknowns.md`](docs/risks-and-unknowns.md) for known blockers
2. Check [`docs/decisions/`](docs/decisions/) for relevant architectural guidance
3. Search the repository for similar patterns or prior implementations
4. Ask a focused question rather than stopping entirely

## Emergency stop

If you're about to perform a destructive operation and aren't sure it's authorized: **STOP**. Describe exactly what you're about to do and wait for confirmation.
