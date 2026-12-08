# Decision: CMake Conditional Evaluation Subset

**Status:** Accepted
**Date:** 2026-12-08

## Context and forces

`core::cmake` previously treated `if()`/`else()`/`endif()` as transparent:
all branches' commands were applied unconditionally, which over-approximates
the build model (targets defined only under false conditions still appear).
Real CMake evaluates conditions at configure time against a rich expression
language (generator expressions, toolchain introspection, cache variables,
`if()` operator semantics where `AND`/`OR` share precedence and evaluate
left-to-right without short-circuit).

Strata cannot fully evaluate CMake conditions — it does not run a CMake
configure step, has no generator or toolchain state, and cache variables set
by the project itself or the command line are unknowable statically.

## Decision

Evaluate a documented subset of `if()` conditions with three-valued logic:

- **True/false:** the branch is included/excluded and only its commands are
  processed.
- **Unknown:** every branch of the conditional is processed (the previous
  over-approximation), preserving correctness for conditions Strata cannot
  decide.

Supported evaluable forms: variable truthiness (`if(VAR)`, `if(NOT VAR)`),
`DEFINED`, numeric comparisons (`EQUAL`, `LESS`, `LESS_EQUAL`, `GREATER`,
`GREATER_EQUAL`), string comparisons (`STREQUAL`, `STRLESS`, `STRGREATER`),
`MATCHES`, `IS_DIRECTORY`/`IS_ABSOLUTE`/`IS_NEWER_THAN`-family tests that can
be resolved against the filesystem, and `NOT`/`AND`/`OR` combinators matching
CMake's equal-precedence, left-to-right, non-short-circuit semantics.

Unsupported forms (generator expressions `$<...>`, `COMMAND`, `EXISTS` on
non-modeled paths, `IN_LIST`, `STREQUAL` on unset-vs-empty edge cases beyond
the documented rules, etc.) yield **unknown**, never a guessed branch.

Related scope decisions in the same increment:

- `option()` declares a normal variable when unset (cache semantics
  approximated; `CACHE`/`FORCE` documented as best-effort).
- `add_subdirectory()` gives the child directory its own variable scope
  seeded from the parent; child `set()` does not leak back, and
  `set(... PARENT_SCOPE)` writes propagate to the parent — matching CMake's
  directory-scope model closely enough for build-graph extraction.
- `return()` stops processing the remainder of the current directory scope.

## Consequences

- Build models become strictly more precise for evaluable conditionals while
  remaining sound (over-approximate) for the rest.
- Condition evaluation never reads the filesystem except for the documented
  `IS_*` tests; `parse_cmake_str` stays pure for tests.
- Extending the evaluable subset is additive: new forms default to unknown.
