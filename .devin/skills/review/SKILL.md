---
name: review
description: Review the current diff or branch against Strata conventions and the originating spec before committing or opening a PR. Use when asked to review changes, self-review, or check a diff.
argument-hint: "[base-ref or scope]"
agent: reviewer
---

Review the changes in this repository before they are committed or PRed.

Determine the review scope:

- If a base ref was given (e.g. `main`, a commit, `HEAD~3`), diff against it.
- Otherwise review staged changes (`git diff --staged`); if nothing is staged,
  review `git diff` plus untracked files relevant to the task.
- For a branch review, use `git diff <base>...HEAD` and `git log <base>..HEAD`.

Review against two axes:

1. **Standards** — `CONTRIBUTING.md` coding standards, surrounding-code
   conventions, `docs/development/testing.md` test expectations, and
   security basics (no secrets, safe handling of untrusted parsed input).
2. **Spec** — does the change do what the task/roadmap item/commit messages
   claim? Check `docs/project-status.md` and
   `docs/development/implementation-roadmap.md` for the item's acceptance
   criteria. Flag doc drift: status/roadmap/repository-map claims that no
   longer match the code.

Verify before reporting: read the actual changed code (not just the diff
hunks), and run targeted checks where cheap (`cargo test -p <touched crate>`,
`cargo fmt --check` on touched files).

Report findings ordered by severity (blocker / should-fix / nit / question),
each with `path:line` evidence, then a verdict: approve /
approve-with-comments / request-changes.
