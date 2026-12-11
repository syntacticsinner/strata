---
name: ci-status
description: Check GitHub CI status for the current branch or PR and summarize failures with actionable causes. Use when asked about CI, failing checks, build status, or PR check results.
argument-hint: "[run-id|pr-number]"
allowed-tools:
  - read
  - exec
permissions:
  allow:
    - Exec(gh run list)
    - Exec(gh run view)
    - Exec(gh pr checks)
    - Exec(gh pr view)
    - Exec(git branch)
    - Exec(git log)
---

Report CI status for the Strata repository.

Steps:

1. If an argument was given: a run ID → `gh run view <id> --log-failed` (or
   `gh run view <id>`); a PR number → `gh pr checks <n>`.
2. Otherwise: `gh pr checks` for the current branch's PR, falling back to
   `gh run list --branch $(git branch --show-current) --limit 5`.
3. For failures, fetch the failing job's log (`gh run view --log-failed` or
   `gh run view --job <job-id> --log`) and extract the first actionable error
   per failing job — do not paste entire logs.
4. Summarize: which checks pass/fail/pending, the likely cause of each
   failure, and the specific file/line or command to fix.

Rules:

- Read-only: never retry, cancel, or re-run workflows from this skill.
- If CI passes, say so concisely — one line plus run URL.
- Conventional-commit title check failures mean the PR/commit title is
  malformed; say exactly that.
