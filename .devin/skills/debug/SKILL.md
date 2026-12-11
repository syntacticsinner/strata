---
name: debug
description: Diagnose bugs, test failures, and unexpected behavior systematically — reproduce, find root cause, fix, regression-test. Use when encountering any bug, failing test, build failure, or performance regression.
argument-hint: "<symptom or failing test>"
allowed-tools:
  - read
  - grep
  - glob
  - exec
permissions:
  allow:
    - Exec(cargo test)
    - Exec(cargo build)
    - Exec(cargo run)
    - Exec(git diff)
    - Exec(git log)
    - Exec(git show)
---

Debug the reported issue using a disciplined root-cause process. Do not
propose or apply a fix until the root cause is identified.

Phases — complete each before moving on:

1. **Reproduce.** Get a reliable trigger: the failing test, command, fixture,
   or input. If you cannot reproduce, gather more evidence (logs, versions,
   config) — do not guess.
2. **Read the evidence.** Read error messages and stack traces completely —
   line numbers and error codes often contain the answer. Check `git diff`
   and recent `git log` for what changed. In multi-component paths
   (scan → frontend → CFG → analysis → CLI), add targeted logging or a
   minimal reproduction rather than reasoning across the whole pipeline.
3. **Hypothesize.** State the suspected root cause explicitly before
   editing. If multiple hypotheses exist, pick the cheapest discriminating
   test for each.
4. **Fix minimally.** Change the smallest thing that addresses the root
   cause — not the symptom. No drive-by refactors.
5. **Regression-test.** Add a failing-then-passing test covering the bug
   (see `docs/development/testing.md`: co-located `#[cfg(test)]` modules,
   `tests/fixtures/` for end-to-end cases). If the bug is in a frontend,
   check whether the fixture set needs a new case.
6. **Verify.** Run the affected tests plus `cargo fmt --check` on touched
   files; run `/verify` before considering the fix done.

Rules:

- If a fix attempt fails, return to phase 2 with the new evidence — do not
  stack speculative patches.
- For tree-sitter/frontend bugs, check `frontends/<lang>/` error-recovery
  and node-kind assumptions first; parse diagnostics are recorded as
  `diagnostic` facts and may already explain the symptom.
- Report: root cause (with file:line evidence), the fix, the regression
  test added, and verification results.
