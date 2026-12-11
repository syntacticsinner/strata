---
name: tdd
description: Test-driven development with a red-green-refactor loop for Strata features and bugfixes. Use when implementing a feature or fixing a bug, before writing implementation code.
argument-hint: "<feature or bug>"
allowed-tools:
  - read
  - grep
  - glob
  - edit
  - exec
permissions:
  allow:
    - Exec(cargo test)
    - Exec(cargo build)
    - Exec(cargo fmt)
    - Exec(git diff)
    - Exec(git log)
---

Implement the requested change test-first, one vertical slice at a time.

The iron law: **no production code without a failing test first.** If you
wrote code before the test, delete it and start over — do not keep it as
"reference". Exceptions (prototypes, generated code, config): ask first.

Cycle per slice:

1. **RED** — write the smallest test that captures the behavior
   (`docs/development/testing.md`):
   - Unit tests: co-located `#[cfg(test)]` module in the same file
   - Integration/CLI behavior: `cli/tests/integration.rs` style or a new
     fixture under `tests/fixtures/<lang>-sample/`
   - Run it: `cargo test -p <crate> <test_name>` — confirm it fails for the
     *right* reason (not a compile error in the test itself).
2. **GREEN** — write the minimal implementation to pass. No extra features.
3. **REFACTOR** — clean up while tests stay green; run
   `cargo fmt` on touched files.
4. Repeat for the next slice.

Rules:

- For frontend work, a fixture-based test (parse → symbols/calls/dataflow
  assertions) often covers more than a unit test — check how neighboring
  frontends test (`tests/fixtures/`, `cli/tests/integration.rs`).
- Docs-coupled behavior (new CLI flags, JSON envelope fields) needs a test
  asserting the output shape, not just "it runs".
- When done: run the affected test target plus `cargo clippy -p <crate>
  --all-targets -- -D warnings` on touched crates.
- If the change genuinely cannot be tested (e.g., docs-only), say so and
  skip — don't manufacture a vacuous test.
