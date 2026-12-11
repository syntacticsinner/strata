# Decision: TypeScript semantic producer runs as a plugin subprocess on the TypeScript 7 API

**Status:** Proposed
**Date:** 2026-12-11

## Context and forces

Strata's TypeScript frontend is tree-sitter-only at Tier 1–3-lite; type-aware
resolution is a documented gap (`ts::cfg`/`ts_project` assume lists).
`next-frontend-depth.md` defers an "optional TypeScript-Compiler-API
producer" and requires that Node tooling never be a prerequisite.
[`research/typescript-semantic-producer.md`](../research/typescript-semantic-producer.md)
established:

- TypeScript 7 (native Go port) is the current `typescript` package default
  (since 2026-07-08); its 7.1 programmatic API (`typescript/sync`,
  `/async`, `/ast`, `/fs`) is a JS client library that spawns the native
  binary over stdio (MessagePack default, JSON-RPC optional). No Rust FFI
  or WASM path to compiler semantics exists.
- TS 6's `tsserver` JSON protocol and Compiler API remain the fallback for
  projects pinned to TS ≤6; the LSP/tsserver surfaces are editor-shaped and
  lossy for bulk fact extraction.
- Strata's plugin runtime (`core::plugin`, protocol v1) already runs
  out-of-process JSON-stdio commands with capability enforcement, timeout,
  and `strata-facts/1` ingestion with `plugin:<name>` provenance,
  `source_kind: plugin`, certainty reset, and `trust:` assumption tags.

## Decision (proposed)

1. **The optional TypeScript semantic producer is a plugin**, not a
   `frontends::` module or in-process dependency. A reference plugin
   (Node.js) wraps the TypeScript API client, opens the project's
   `tsconfig.json`(s) as snapshot projects, extracts resolved symbols,
   type-aware call targets, and diagnostics, and emits `strata-facts/1`.
   The tree-sitter `frontends::ts` remains the always-available baseline.

2. **Target the TypeScript 7 API first** (`typescript/sync` in the
   `typescript` ≥7.1 package), depending on the *client library* rather
   than the wire protocol, which upstream explicitly reserves the right to
   change in minor releases. The plugin records the TypeScript version in
   its manifest/provenance so facts are attributable to API line and
   version.

3. **TS 6/`tsserverlibrary` support is a separate, later adapter** inside
   the same plugin boundary (different command or manifest variant), only
   if corpus evidence shows TS ≤6 projects need the producer. Do not build
   it speculatively.

4. **Facts produced this way are lower-certainty evidence.** They enter the
   store via the existing plugin provenance path (`possible` certainty,
   `trust:` tag) and must not overwrite or contradict tree-sitter-derived
   facts silently; disagreements surface as separate provenance-tagged
   facts, consistent with `evidence-first.md`.

5. **LSP/tsserver is rejected as the producer interface** — responses are
   editor-shaped; the programmatic API exposes programs/checkers/symbols
   directly.

## Alternatives considered

### Alternative 1: In-process Rust binding to the TS compiler

**Pros:** no subprocess, tighter integration.
**Cons:** none exists — TS 7 is a Go binary behind a JS client; TS 6's API
is JavaScript. Would require embedding a JS engine (deno_core/V8), a large
new dependency violating the dependency-free baseline, or reimplementing
type checking. Rejected.

### Alternative 2: Drive `tsserver`/LSP directly from Rust

**Pros:** stable-ish JSON protocol, long history.
**Cons:** editor-shaped responses require lossy re-derivation of facts;
per-entity queries are slow for bulk extraction; TS 7 does not ship a
standalone `tsserver` binary (its editor surface is LSP). Rejected as the
primary path; remains available implicitly inside the Node plugin if ever
needed.

### Alternative 3: WASM build of TypeScript

**Pros:** sandboxable in-process.
**Cons:** no official WASM distribution of the compiler API; TS 7's native
binary is Go, not WASM; community WASM ports lag and lack the API surface.
Rejected for now; revisit only if a WASM toolchain story emerges.

### Alternative 4: Do nothing — tree-sitter only

**Pros:** zero new dependencies, honest documented limits.
**Cons:** type-aware call resolution, overloads, and package-exports
resolution stay permanently approximate; the deferred producer in
`next-frontend-depth.md` never lands. Retained as the default until corpus
evidence justifies the spike — this decision governs *how* the producer
would be built, not *when*.

## Consequences and trade-offs

### Positive consequences

- Reuses shipped infrastructure end-to-end: plugin manifests, JSON-stdio
  protocol, capability/timeout enforcement, `strata-facts/1` ingestion,
  plugin provenance tagging.
- Node stays an opt-in plugin dependency — satisfies the
  "Node tooling must not be a prerequisite" constraint.
- API-line attribution (TS 6 vs 7) is explicit in provenance, so semantic
  differences between compiler versions are auditable.
- The same boundary pattern generalizes to other language-tool producers
  (JavaParser/JDT for Java, rust-analyzer for Rust) without new host
  machinery.

### Negative consequences

- Fact quality depends on an external, version-churning API; the 7.1
  stability contract only covers API *clients*, and the surface is still
  RC-stage.
- Plugin plugins add operational surface (Node install, version pinning)
  that tree-sitter-only users never see.
- Two semantic sources (tree-sitter + compiler) can disagree; the
  evidence-first model tolerates this but consumers must handle
  provenance-tagged conflicts.

### Trade-offs

- Fidelity vs. dependency-freedom: accepted — the producer is opt-in and
  gated on measured semantic gaps, per `next-frontend-depth.md`.

## Evidence or research links

- [`../research/typescript-semantic-producer.md`](../research/typescript-semantic-producer.md)
- [`../research/frontend-and-search-substrate-options.md`](../research/frontend-and-search-substrate-options.md)
- [`../research/compiler-backed-semantic-extraction.md`](../research/compiler-backed-semantic-extraction.md)
- microsoft/TypeScript#64709 — 7.1 API status and versioning plan
- https://devblogs.microsoft.com/typescript/announcing-typescript-7-0/
- https://github.com/microsoft/TypeScript/wiki/Standalone-Server-(tsserver)

## Assumptions and conditions

### Assumptions

- Corpus evidence will eventually show a semantic gap (type-aware calls,
  overloads, package-exports resolution) that justifies building the
  producer; until then this decision is inert.
- The `typescript` npm package ≥7.1 stable will expose `typescript/sync`
  with the documented snapshot/program API.

### Conditions for revisiting

- TS 7.1 stable changes the API surface incompatibly → re-evaluate target.
- A WASM or native-FFI path to TS semantics emerges → reconsider
  Alternative 3.
- Corpus pilots show JS/TS projects dominate user value → pull the
  producer forward per `next-frontend-depth.md` revisit conditions.
- Plugin protocol v2 (persistent/streaming) lands → the producer may move
  to a long-lived session for incremental updates.

## Related decisions

- [`plugin-runtime.md`](plugin-runtime.md)
- [`plugin-payload-catalog.md`](plugin-payload-catalog.md)
- [`next-frontend-depth.md`](next-frontend-depth.md)
- [`canonical-semantic-model.md`](canonical-semantic-model.md)
- [`evidence-first.md`](evidence-first.md)

## Evidence basis

Based on the research note above (primary sources: TypeScript 7.0
announcement, microsoft/TypeScript#64709, typescript-go API client
architecture, tsserver protocol wiki, TS 7.1 RC reporting) as of
2026-12-11. This record proposes the adapter boundary; no producer code
exists yet.

## Last updated

2026-12-11
