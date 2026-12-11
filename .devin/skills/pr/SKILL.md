---
name: pr
description: Create a pull request for the current branch via gh following Strata conventions (conventional title, PR template, linked issues). Use when asked to open, create, or submit a PR.
argument-hint: "[base-branch]"
triggers:
  - user
  - model
allowed-tools:
  - read
  - exec
permissions:
  allow:
    - Exec(git status)
    - Exec(git diff)
    - Exec(git log)
    - Exec(git branch)
    - Exec(git push)
    - Exec(gh pr list)
    - Exec(gh pr view)
    - Exec(gh pr checks)
    - Exec(gh pr create)
    - Exec(gh issue list)
    - Exec(gh issue view)
---

Create a pull request for the current branch following Strata conventions.

Canonical docs:

- `AGENTS.md` — GitHub workflow, conventional commits, PR title rules
- `.github/PULL_REQUEST_TEMPLATE.md` — required PR body structure
- `docs/decisions/branching-strategy.md` — branching rules
- `docs/decisions/release-process.md` — release-plz constraints on titles

Steps:

1. Check state: `git status`, `git log main..HEAD` (or the base branch),
   `git diff main...HEAD --stat`. Confirm you're on a `feature/`/`fix/`/
   `docs/` branch — never open a PR from `main`.
2. Verify the branch is pushed (`git push -u origin HEAD` if needed).
3. Review ALL commits on the branch, not just the latest; the PR title must
   be a conventional commit (`type(scope): description`) because
   squash-merge messages feed release-plz and CI enforces the format.
4. Check for sensitive info in the diff (secrets, keys, dotenv values).
5. Create the PR: `gh pr create --title "<conventional title>" --base <base>
   --body-file <file>` using the PR template structure (Summary + test plan).
   Link related issues with `(#N)` where applicable.
6. Report the PR URL and CI status (`gh pr checks` once available).

Rules:

- Do NOT bump versions, tag releases, or edit CHANGELOG release sections —
  release-plz owns those.
- Do NOT merge the PR; merging is a separate decision (the autonomous
  kickoff prompt may authorize it, but this skill stops at creation + report).
- If the working tree has unrelated uncommitted changes, leave them alone.
