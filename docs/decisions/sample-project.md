# Decision: Sample Project for the Vertical Slice

**Status:** Accepted
**Date:** 2026-12-06

## Context and forces

Roadmap Phase 1 requires a vertical slice through one complex project with:

- At least two programming languages
- A build system with configuration
- Generated code or schemas
- A nontrivial workflow spanning components

The sample project choice is an open unknown in
[`../risks-and-unknowns.md`](../risks-and-unknowns.md) and must be resolved
before roadmap items 1.1–1.10 can proceed.

## Decision

Use a **synthetic fixture project** vendored in this repository at
`tests/fixtures/vertical-slice/`, containing:

- A small **Rust** component (Cargo package with a library and binary)
- A small **Python** component (a script that processes data produced by the
  Rust component)
- A **Makefile** at the fixture root orchestrating the build, including a
  code-generation step that produces a generated Rust source file from a
  checked-in template/input
- A simple "request handler"-style workflow: input data → Rust transform →
  generated code → Python reporting, giving the concept engine (item 1.8) a
  concrete cross-language workflow to classify

The fixture is deliberately small (tens of files), fully controlled, and
versioned in-repo so semantic-diff tests (item 1.10) can pin two revisions.

## Alternatives considered

### Alternative 1: Use a real open-source project

**Pros:**
- Exercises the analyzer on realistic, messy code
- No risk of the fixture being "too clean" to surface real issues

**Cons:**
- External dependency: upstream changes can break tests unpredictably
- Larger size makes iteration slower and debugging harder
- Licensing/attribution overhead for vendored copies
- Harder to guarantee the required properties (two languages, codegen,
  nontrivial workflow) exist in one small project

### Alternative 2: Synthetic fixture (chosen)

**Pros:**
- Full control over size, languages, build system, and generated artifacts
- Deterministic, hermetic tests; no network access needed
- Can embed edge cases (ambiguous constructs, generated-code mappings)
  deliberately for positive/negative/ambiguous test suites
- Two revisions can be pinned exactly for semantic diffing

**Cons:**
- Risk of being unrealistically clean; may miss problems real projects expose
- We must design the fixture to be representative ourselves

### Alternative 3: Hybrid — fixture first, real project later

**Pros:**
- Gets the vertical slice moving immediately
- Real-project corpus evaluation is already planned for Phase 4.2

**Cons:**
- Same as Alternative 2 initially; the real project is deferred, not avoided

## Consequences and trade-offs

### Positive consequences

- Unblocks all of Phase 1 without external dependencies
- Hermetic CI: fixture builds offline and deterministically
- The fixture doubles as the test corpus for items 1.5–1.11

### Negative consequences

- The vertical slice may validate the architecture against an easier target
  than reality; Phase 4.2 corpus evaluation remains essential
- Someone must maintain the fixture as features are added

### Trade-offs

- Accepted reduced realism in exchange for determinism and speed of iteration.
  The mitigation is the planned real-project corpus in Phase 4.2.

## Evidence or research links

- [`../development/implementation-roadmap.md`](../development/implementation-roadmap.md) — Phase 1 requirements
- [`../risks-and-unknowns.md`](../risks-and-unknowns.md) — "Sample project choice" unknown

## Assumptions and conditions

### Assumptions

- A small, well-understood fixture is sufficient to exercise the proposed
  architecture end-to-end
- The fixture's Makefile-based build is representative enough to validate
  the build-model design before adding CMake/Meson/etc. in Phase 2.4

### Conditions for revisiting

- If the fixture proves unable to exercise a needed capability (e.g., a real
  code generator's mapping fidelity), supplement it with a pinned real
  project
- If Phase 4.2 corpus evaluation reveals the architecture only works on
  synthetic inputs, revisit this decision

## Related decisions

- [`core-platform-language.md`](core-platform-language.md) — Rust core platform
- [`no-universal-ir.md`](no-universal-ir.md) — multiple representations
- [`evidence-first.md`](evidence-first.md) — provenance requirements the
  fixture's generated-code mappings must exercise

## Implementation notes

- Create `tests/fixtures/vertical-slice/` with the layout described above
- ~~Pin a second fixture revision~~ Done: `tests/fixtures/vertical-slice-r2/`
  is a pinned revision for semantic-diff tests (roadmap 1.10)
- Keep the fixture buildable with plain `make` so humans can inspect it

## Evidence basis

This decision is based on the roadmap's Phase 1 requirements and the open
unknown in `risks-and-unknowns.md`. Implemented as `tests/fixtures/vertical-slice/`
with the pinned second revision `tests/fixtures/vertical-slice-r2/`.

## Last updated

2026-12-08
