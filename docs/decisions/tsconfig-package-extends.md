# Decision: tsconfig `extends` Package Specifiers Resolve via Bounded `node_modules` Lookup

**Status:** Proposed — implemented 2026-12-12; awaiting acceptance
**Date:** 2026-12-12

## Context and forces

`core::build::tsconfig` parses `tsconfig.json`/`jsconfig.json` with
`extends` chain merging. Relative and absolute specifiers resolve on
disk, but package specifiers (`@tsconfig/node18/tsconfig.json`,
`tsconfig/bases`) were recorded unresolved with a "node_modules
resolution unmodeled" note — the scanner-wide `node_modules` skip had
been read as a boundary on all filesystem access, not just indexing.

That gap matters because `@tsconfig/*` bases are the idiomatic way real
projects share compiler settings; without resolution, effective
`compilerOptions` for those projects silently lose the base layer
(inherited `strict`, `lib`, `paths`, etc.), weakening `strata tsconfig`
output, `core::versions` detection, and any future module-resolution
consumer.

Forces:

- tsc resolves package `extends` specifiers through node module
  resolution: nearest `node_modules` ancestor wins, with
  `<spec>`, `<spec>.json`, and `<spec>/tsconfig.json` candidates.
- Strata's `node_modules` boundary exists to keep the *scanner* from
  indexing vendored dependencies — it was never meant to forbid reading
  a file the project explicitly references.
- Reads must stay bounded: no network, no package-manager invocation,
  no traversal outside the checkout's `.git` boundary.

## Decision

Non-relative `extends` specifiers resolve through a bounded
`node_modules` lookup in `core::build::tsconfig::resolve_package_extends`:

- Walk the config directory's ancestors (canonicalized), at most nine
  levels, probing `<anc>/node_modules/<spec>`, `<spec>.json`, and
  `<spec>/tsconfig.json` in order; the first file hit wins. The walk
  stops after the directory containing `.git`, matching
  `compile_commands::CompileCommandResolver` bounds.
- Specs containing `..` segments are rejected outright so a crafted
  specifier cannot escape `node_modules`.
- Only the resolved config file is read and merged; `node_modules`
  contents are never scanned, indexed, or treated as project source.
- Unresolvable specs keep the existing degrade-to-child behavior with
  an updated note (`"package specifier not found under node_modules"`).

## Alternatives considered

- **Keep package specifiers unresolved** — rejected: loses real
  inherited settings for the most common tsconfig sharing pattern;
  the "boundary" was an indexing policy, not a security boundary (the
  parser is JSONC + serde, no code execution).
- **Resolve via the package manager (`npm root`, `pnpm`)** — rejected:
  shells out to external tools, varies by package manager, and is
  unnecessary when ancestor `node_modules` lookup covers the installed
  layout.
- **Unbounded walk to filesystem root** — rejected: could read
  `~/node_modules` or other users' trees; the `.git` stop keeps reads
  inside the checkout, consistent with compile-command discovery.

## Consequences and trade-offs

- Positive: `@tsconfig/*` and package-hosted base configs now
  contribute their `compilerOptions`/lists to the effective model;
  `field_sources` provenance already points into the resolved file, so
  consumers resolve inherited relative paths correctly.
- Negative: `strata tsconfig` now reads inside `node_modules` when a
  specifier resolves there — a deliberate, documented exception to the
  scan-skip. A malicious or corrupt `node_modules` config can only
  influence parsed settings, never execute.
- Trade-off: resolution approximates tsc's node resolution — package
  `exports`/`package.json` indirection and `typeRoots`-style lookups
  are unmodeled; specs relying on them stay unresolved with a note.

## Evidence or research links

- Implementation: `core/src/build/tsconfig.rs`
  (`resolve_package_extends`), regression test
  `package_specifier_extends_resolves_via_node_modules`.
- Precedent for bounded ancestor walks: `core::build::compile_commands`
  (`CompileCommandResolver`, `.git` stop, eight-level bound).
- Prior state documented in `docs/planning/near-term-phase-2.md` §2C
  and the 2026-12-12 night handoff's "blocked on a decision record"
  note.

## Assumptions and conditions

- Assumes installed `node_modules` layouts match tsc's expectations;
  projects without installed dependencies simply record the specifier
  unresolved.
- Revisit if module-resolution evaluation for import edges lands —
  it should share this lookup rather than grow a second resolver.
- Revisit if a real need appears for `package.json`-driven extends
  targets (e.g., `"tsconfig"` field); the candidate list can grow then.
