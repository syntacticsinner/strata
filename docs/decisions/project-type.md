# Decision: Library + CLI Workspace, Commit Cargo.lock

**Status:** Accepted
**Date:** 2026-12-06

## Context and forces

Strata's core platform (orchestration, storage, query services) is proposed to be
implemented in Rust. The system will also need a command-line interface for
indexing, analysis, and baseline comparisons. The pre-implementation brainstorm
(`docs/reports/pre-implementation-brainstorm.md`) flagged project type as an open
decision affecting `.gitignore`, release process, and packaging.

## Decision

Structure the project as a **Cargo workspace containing both library crates and
CLI binaries**:

- Core functionality lives in library crates (e.g., `core`, `storage`, `analysis`)
- User-facing tools are thin binary crates (e.g., `strata` CLI)
- `Cargo.lock` is committed to the repository

## Alternatives considered

- **Library only:** simpler, but leaves no standalone entry point; every consumer
  must write their own driver. Rejected — the roadmap calls for a CLI early.
- **Binary only:** simpler packaging, but the platform components can't be reused
  as libraries by other tools or the planned plugin/SDK surface. Rejected.
- **Ignore `Cargo.lock`:** conventional for pure libraries, but binaries and
  applications should commit it for reproducible builds. Rejected.

## Consequences and trade-offs

- **Positive:** Reusable crates plus a usable CLI from day one; reproducible
  builds via committed `Cargo.lock`; matches patterns used by ripgrep, bat, etc.
- **Negative:** Workspace adds slight setup complexity; library consumers get a
  committed lockfile they don't strictly need (harmless).
- **Trade-offs:** Publishing individual crates to crates.io is possible later but
  not required for the vertical slice.

## Related documentation

- [`docs/reports/pre-implementation-brainstorm.md`](../reports/pre-implementation-brainstorm.md)
- [`core-platform-language.md`](core-platform-language.md)
- [`../development/implementation-roadmap.md`](../development/implementation-roadmap.md)

## Evidence basis

Decision made during pre-implementation review on 2026-12-06 and implemented as the Cargo workspace containing `strata-core`, `strata-frontends`, and `strata-cli`.

## Last updated

2026-12-08
