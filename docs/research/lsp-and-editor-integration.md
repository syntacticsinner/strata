# LSP and editor-integration architecture for Strata

## Question

How should Strata expose editor functionality in Phase 3 without duplicating mature per-language language servers or coupling editor UX to CLI output?

## Context

Phase 3 proposes LSP navigation, diagnostics, and queries plus a graph explorer/web UI. Strata already has cross-language facts, variants, concepts, provenance, and plugin payloads, but no structured query API or editor protocol. The key decision is whether Strata should become a full language server, a project-aware semantic service exposed through LSP, or a complement to existing language servers.

## Sources

### Language Server Protocol specification
- Type: Official specification
- URL: https://microsoft.github.io/language-server-protocol/specifications/lsp/3.19/specification/
- Date accessed: 2026-12-08
- Key findings:
  - LSP uses JSON-RPC messages with `Content-Length` headers and supports requests, responses, and notifications.
  - Client support for `textDocument/didOpen`, `textDocument/didChange`, and `textDocument/didClose` is mandatory; a server must implement all three or none.
  - Document synchronization supports full and incremental modes; clients must synchronize document state before requests that depend on current content.
  - Capability negotiation during initialization controls optional features and dynamic registration.

### rust-analyzer architecture
- Type: Official project documentation
- URL: https://rust-analyzer.github.io/book/contributing/architecture.html
- Date accessed: 2026-12-08
- Key findings:
  - rust-analyzer separates input/ground state (source files plus project structure such as `CrateGraph`) from derived semantic state.
  - It keeps input data in memory, performs no I/O inside the analyzer core, and computes semantic results lazily/on demand.
  - Salsa provides incremental recomputation with early cutoff and laziness.
  - `AnalysisHost`/`Analysis` expose editor-oriented APIs while lower layers handle parsing, names, types, and macros.
  - Syntax trees are deliberately independent of semantic/salsa state so syntax-only tooling remains useful on malformed or partial input.

### Prior Strata research
- Type: Repository research note
- URL: [`prior-art-open-source-projects.md`](prior-art-open-source-projects.md)
- Date accessed: 2026-12-08
- Key findings:
  - rust-analyzer, gopls, clangd, tsserver, pyright, and JDTLS already provide mature per-language editor navigation and diagnostics.
  - Strata's differentiator is cross-language facts, variants, provenance, concepts, and explainable analysis rather than replacing every language server feature.

## Conclusion

### Recommended direction

Build **`strata-lsp` as a project-aware semantic server**, not as a replacement for all language servers.

Initial scope:

- Implement mandatory LSP lifecycle: `initialize`, `initialized`, `shutdown`, `exit`, `textDocument/didOpen`, `textDocument/didChange`, `textDocument/didClose`.
- Support incremental document sync where practical; fall back to full sync if incremental ranges are unreliable.
- Expose a small set of standard LSP features backed by Strata facts:
  - `textDocument/definition` for resolved Strata references where available
  - `textDocument/references` for call/reference facts where available
  - `textDocument/documentSymbol` and `workspaceSymbol` for semantic entities
  - `textDocument/hover` for entity profiles, variants, provenance summaries, and evidence links
  - `textDocument/diagnostic` or pull diagnostics for Strata analysis findings and unsupported constructs
- Add Strata-specific custom requests/notifications for capabilities LSP does not model well:
  - concept classifications and evidence
  - variant/configuration context
  - derivation/provenance chains
  - bounded graph traversal results
  - semantic diff/change impact queries

Defer or avoid initially:

- completions, signature help, formatting, rename, code actions, and refactoring — these are mature language-server features and should remain with per-language servers unless Strata has a unique cross-language advantage.
- deep semantic resolution that requires compiler backends — expose tier/precision explicitly rather than pretending syntax-only results are complete.

### Architecture lessons to adopt

1. **Separate ground state from derived state.**
   Strata's editor server should treat source snapshots, file inventories, build models, and configuration as inputs; semantic facts, classifications, and graph projections are derived.

2. **Compute lazily and incrementally.**
   Editor queries need low latency. Use demand-driven queries and invalidation scopes; do not recompute whole-project analyses for every keystroke.

3. **Keep syntax independent from semantics.**
   A file with syntax errors should still produce symbols, partial navigation, diagnostics, and search results. Semantic resolution can degrade gracefully with explicit uncertainty.

4. **Use LSP as a protocol boundary, not the data model.**
   LSP payloads should project from Strata's structured query/fact model. Do not make LSP response shapes the canonical schema.

5. **Coexist with language servers.**
   Editors can run rust-analyzer/tsserver/etc. for language-native features and Strata for project-wide semantic/concept/variant queries. Strata should document which features it owns and which it delegates.

## Caveats and limitations

- LSP is editor-oriented and document-centric; it is not a complete fit for corpus-wide or cross-repository analysis.
- Incremental synchronization adds complexity; correctness requires careful version/range handling.
- Strata facts may be stale relative to unsaved editor buffers unless document sync invalidates affected analyses.
- Custom LSP extensions are not universally supported; standard features should carry the core experience.
- Multi-root/workspace behavior and build-variant selection need explicit UX and protocol design.
- Strata cannot match rust-analyzer/clangd/tsserver completeness in the near term; positioning must emphasize cross-language evidence and concepts.

## Assumptions

- Phase 3 will have a structured query/fact API before or alongside LSP.
- Editor latency targets will be defined from corpus baselines before UI polish.
- Strata can run alongside existing language servers rather than replacing them.
- Unknown/approximate results are acceptable if clearly labeled.

## Project consequence

- Add an LSP/query-service design task to `mid-term-phase-3-4.md`.
- Require structured query payloads before implementing editor features.
- Define Strata-owned versus delegated editor capabilities.
- Add document-sync invalidation rules to integration contracts.
- Defer completions/signature help/refactoring until a concrete cross-language advantage is proven.

## Date

2026-12-08

## Related decisions

- [`../decisions/no-universal-ir.md`](../decisions/no-universal-ir.md)
- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)
- [`../decisions/canonical-semantic-model.md`](../decisions/canonical-semantic-model.md)

## Related planning documents

- [`../planning/mid-term-phase-3-4.md`](../planning/mid-term-phase-3-4.md)
- [`../planning/integration-contracts.md`](../planning/integration-contracts.md)
- [`../planning/research-backlog.md`](../planning/research-backlog.md)
- [`prior-art-open-source-projects.md`](prior-art-open-source-projects.md)
