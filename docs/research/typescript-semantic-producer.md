# TypeScript semantic producer options for Strata

## Question

Should Strata's optional TypeScript semantic tier use the TypeScript 6
Compiler API/`tsserver`, the new TypeScript 7 native API, the LSP, or stay
tree-sitter-only — and if a producer is added, what adapter boundary should
host it?

## Context

The substrate research note
([`frontend-and-search-substrate-options.md`](frontend-and-search-substrate-options.md))
recommends a tiered TypeScript frontend: tree-sitter syntax coverage as the
default, `tsconfig.json`/package.json build-model evidence, and an optional
compiler-backed producer for resolved imports/exports, type-aware call
targets, and diagnostics. `next-frontend-depth.md` defers that producer and
states "Node tooling must not be a prerequisite." The
`research-backlog.md` row "Should TypeScript use tree-sitter-only, TypeScript
Compiler API, language service, or a hybrid?" is Partially answered; this note
resolves the remaining adapter-boundary question, which was time-sensitive:
TypeScript 7 (native Go port) shipped 2026-07-08 and its programmatic API
landed as a 7.1 release candidate on 2026-12-04, materially changing the
options landscape since the substrate note was written (2026-12-08).

## Sources

### TypeScript 7.0 announcement
- Type: Official blog post
- URL: https://devblogs.microsoft.com/typescript/announcing-typescript-7-0/
- Date accessed: 2026-12-11
- Key findings: TypeScript 7 is a native Go port, ~10x faster on full builds.
  `npm install typescript` now installs TS 7 with the `tsc` executable.
  Ships with "new support for the language server protocol (LSP)" in editors.
  TS 6 remains available for side-by-side use.

### TypeScript 7.1 API status and versioning plan
- Type: GitHub issue (official, maintainer comment)
- URL: https://github.com/microsoft/TypeScript/issues/64709
- Date accessed: 2026-12-11
- Updated: 2026-10-09
- Key findings: `/unstable` prefixes removed from API export paths ahead of
  7.1 beta; exposed APIs believed stable and forward-compatible with breaking
  changes possible before 7.1 stable. Watch/incremental/build-orchestrator
  APIs are not stable in 7.1. After 7.1 stable, all API changes are
  backward-compatible during 7.x **from the perspective of a TypeScript
  consumer using the provided API client**; the client/server protocol is an
  implementation detail that may change in minor releases; the content-mapper
  protocol will only change in backward-compatible ways during 7.x. Missing
  utility APIs are being triaged before stable.

### TypeScript compiler API client architecture (typescript-go)
- Type: Source code / DeepWiki documentation of microsoft/typescript-go
- URLs:
  - https://github.com/microsoft/typescript-go (repo archived Sept 2026;
    development moved back to microsoft/TypeScript)
  - https://deepwiki.com/microsoft/typescript-go/10.1-api-client-architecture
  - https://github.com/microsoft/typescript-go/blob/24fabe95/_packages/native-preview/src/api/async/api.ts
- Date accessed: 2026-12-11
- Key findings: Constructing an API client spawns a child process
  (`tsgo --api`) and communicates over stdio pipes using MessagePack
  (default) or JSON-RPC. The Go side implements a `Session` in
  `internal/api/proto.go`. JS-side objects are handle-based proxies; compiler
  state (programs, symbols, types) lives in the Go process while JS holds
  lightweight proxies with handle IDs. `updateSnapshot`/`createSnapshot`
  provide incremental snapshot semantics similar to tsserver project
  lifecycles.

### tsrs package documenting the 7.1 API surface
- Type: Third-party package docs (vendored copy of upstream SDK)
- URL: https://github.com/maschwenk/tsrs/blob/main/docs/NODE_API.md
- Date accessed: 2026-12-11
- Key findings: TypeScript 7.1's programmatic API is exposed under
  `typescript/sync`, `typescript/async`, `typescript/ast`, `typescript/fs`,
  `typescript/proto`, `typescript/path`. `new API({ cwd })` spawns the native
  binary with `tsserverPath` override; `createSnapshot({ openProjects:
  [tsconfig.json] })` yields projects/programs with
  `getSemanticDiagnostics`, `program.emit`, symbol/type APIs. `userPreferences`
  and `prepareAutoImports` configure language-service behavior. The sync API
  uses MessagePack over stdio; async uses JSON-RPC.

### Standalone tsserver protocol (TS 6 line)
- Type: Official wiki
- URL: https://github.com/Microsoft/TypeScript/wiki/Standalone-Server-(tsserver)
- Date accessed: 2026-12-11
- Key findings: `tsserver` is a Node executable encapsulating the compiler and
  language services behind a JSON protocol on stdin/stdout (`Content-Length`
  framed messages; `open`, `quickinfo`, `semanticDiag`, `rename-full`,
  `getEditsForFileRename`, etc.). The protocol is defined in
  `ts.server.protocol`. Third-party tools (e.g., ts-mcp-server) wrap it 1:1.
  Requires a Node runtime.

### TypeScript 7 package contents
- Type: Third-party analysis blog (secondary; partially verified against
  primary sources above)
- URL: https://zubin.dev/blog/typescript-7-what-breaks/
- Date accessed: 2026-12-11
- Key findings: In TS 7, `require("typescript")` is a thin wrapper around a
  per-platform native binary (`@typescript/typescript-<platform>`); the old
  `createProgram`/language-service exports are gone; the package ships only
  `tsc` plus the unstable API entry points. Anything importing the classic API
  must stay on the TS 6 line or migrate to the new client.

## Conclusion

**Hybrid is confirmed as the right shape, and the adapter boundary should be
the plugin system, not a Rust-native binding.** Concretely:

1. **Tree-sitter remains the default and only prerequisite-free tier.** No
   option below removes the need for it: TS 7's API client itself is a
   JavaScript/TypeScript library that spawns the native binary; there is no
   Rust-FFI or WASM path to compiler semantics.

2. **Every compiler-backed option is a Node-or-binary subprocess.** The
   realistic producers are:
   - **TS 6 line:** `tsserver` (or `tsserverlibrary.js` in-process in a Node
     host) over its JSON protocol, or a Node script using the classic
     `typescript` Compiler API directly.
   - **TS 7 line (current):** the `typescript/unstable/{sync,async}` client
     spawning `tsgo --api`/`tsc --api` over stdio (MessagePack or JSON-RPC),
     or `typescript/lsp`-style connections to a running TS 7 language server.
   - Both lines produce semantic facts (resolved symbols, type-aware call
     targets, diagnostics) that must be translated into Strata's canonical
     model (`SemanticFile`/`strata-facts/1`/`strata-entities/1` payloads).

3. **The plugin boundary is the correct host.** Strata's `core::plugin`
   runtime already runs arbitrary out-of-process commands speaking JSON over
   stdio — exactly the transport shape both `tsserver` and the TS 7 API
   client use. A Node-based plugin can wrap either API and emit
   `strata-facts/1` output, which `plugin run --db` already retags with
   `plugin:<name>` provenance, `source_kind: plugin`, certainty reset, and
   `trust:` assumption tags. This satisfies the "Node tooling must not be a
   prerequisite" constraint: plugins are opt-in and capability-gated.

4. **Prefer the TS 7 API for new work, keep TS 6/tsserver as fallback.** TS 7
   is now the `typescript` package default (since 2026-07), ~10x faster, and
   its 7.1 API is stabilizing with an explicit backward-compatibility contract
   during 7.x for API *clients*. The client/server wire protocol is explicitly
   an implementation detail that may change in minor releases, so a producer
   should depend on the client library (`typescript/sync`), not the raw
   protocol. TS 6/tsserver remains relevant for projects pinned to TS ≤6 and
   for the stable-but-legacy `ts.server.protocol` surface; it should not be
   the primary target.

5. **LSP is not the right producer interface.** TypeScript's editor surface
   is LSP (TS 7) or tsserver (TS 6), but LSP/tsserver responses are
   editor-shaped (positions, hover text, completion items), not fact-shaped.
   Driving either protocol for bulk semantic extraction means re-deriving
   facts from UI responses — lossy and brittle. The programmatic API
   (`typescript/sync` in 7.x, Compiler API in 6.x) exposes programs, checkers,
   and symbols directly and is the better substrate for fact production.

## Caveats and limitations

- The 7.1 API is a release candidate (2026-12-04); stable expected ~2 weeks
  later. API surface may still change before stable; the compatibility
  contract only begins at 7.1 stable.
- The TS 7 API client requires Node.js (it is a JS library wrapping the
  native binary). Strata's plugin runtime can host it, but the Node
  toolchain remains an opt-in external dependency — consistent with the
  deferred-producer posture, not a violation of it.
- Watch/incremental/build-orchestrator APIs are not stable in 7.1; a
  one-shot batch producer (parse project → emit facts) fits the stable
  surface better than a long-lived incremental session.
- `prepareAutoImports` and language-service features may be needed for
  complete resolution in some projects; coverage of these APIs in the stable
  surface is still being triaged upstream.
- The claim that TS 7 ships no `tsserver` binary comes from a secondary
  source; the official announcement confirms LSP support but does not detail
  standalone-server packaging. Verify before relying on tsserver absence.

## Assumptions

- Strata will not embed a JS runtime; the producer runs as a plugin
  subprocess, so Node availability is a per-user opt-in.
- Fact production is batch-oriented (index a project snapshot, emit facts),
  matching `strata plugin run` semantics rather than interactive sessions.
- `tsconfig.json` project discovery can be delegated to the API client's
  `openProjects`/snapshot mechanism or approximated host-side.

## Project consequence

- The TypeScript backlog row can be marked **Answered**: hybrid tiering,
  compiler-backed producer via plugin boundary.
- Draft decision record
  [`../decisions/typescript-semantic-producer.md`](../decisions/typescript-semantic-producer.md)
  (Proposed) records the adapter boundary: Node-hosted producer plugin using
  the TS 7 API client (`typescript/sync`), emitting `strata-facts/1`, with
  TS 6/`tsserverlibrary` as the fallback target for TS ≤6 projects.
- The deferred "optional TypeScript-Compiler-API producer" in
  `next-frontend-depth.md` now has a concrete, evidence-backed shape; its
  implementation remains gated on corpus evidence of a semantic gap.
- Provenance: producer facts must record the TypeScript version and API
  line (6 vs 7) used — `plugin:<name>` producer naming plus manifest version
  already supports this.

## Date

2026-12-11

## Related decisions

- [`../decisions/typescript-semantic-producer.md`](../decisions/typescript-semantic-producer.md) (Proposed)
- [`../decisions/plugin-runtime.md`](../decisions/plugin-runtime.md)
- [`../decisions/plugin-payload-catalog.md`](../decisions/plugin-payload-catalog.md)
- [`../decisions/next-frontend-depth.md`](../decisions/next-frontend-depth.md)
- [`../decisions/canonical-semantic-model.md`](../decisions/canonical-semantic-model.md)
