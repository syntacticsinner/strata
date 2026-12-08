# Agent-facing semantic interfaces and AI-assisted code understanding for Strata

## Question

How should Strata expose its semantic fabric to coding agents, LLM assistants, MCP clients, and other AI tools without turning the model into the source of truth or leaking unsafe/unbounded context?

## Context

Strata's long-term product direction includes agent-facing APIs for impact analysis, evidence-backed refactoring, generated-code navigation, architecture drift reports, and semantic diff summaries. Existing planning already requires structured query contracts, stable entity references, provenance, variants, diagnostics, and plugin trust levels. The missing research question is what shape an agent-facing semantic interface should take: MCP server, query API, repo-map/context engine, plugin payloads, or a combination.

This note checks current agent/context protocols and code-intelligence products to identify reusable patterns and Strata-specific differentiators.

## Sources

### Model Context Protocol specification
- Type: Official protocol specification
- URL: https://modelcontextprotocol.io/specification/2025-11-25/index
- Date accessed: 2026-12-08; specification version 2025-11-25
- Key findings:
  - MCP standardizes communication between hosts (LLM applications), clients (connectors), and servers (context/capability providers) using JSON-RPC 2.0.
  - Servers can expose resources, prompts, and tools; clients can expose sampling, roots, and elicitation.
  - MCP is inspired by LSP but is broader: it covers context sharing, tool invocation, and agent workflows rather than only language-service navigation.
  - The security section requires user consent/control, data-privacy protections, cautious tool handling, and explicit approval for LLM sampling.
  - Tool annotations are hints and must be treated as untrusted unless they come from a trusted server.

### MCP tools specification
- Type: Official protocol specification
- URL: https://modelcontextprotocol.io/specification/2025-11-25/server/tools
- Date accessed: 2026-12-08; specification version 2025-11-25
- Key findings:
  - Tools are model-controlled functions with names, descriptions, JSON Schema inputs, optional output schemas, annotations, and execution metadata.
  - Tool results may contain unstructured content, resource links, embedded resources, and structured content.
  - Servers must validate inputs; clients should validate structured outputs when schemas are provided.
  - The spec recommends human-in-the-loop approval for tool invocations, especially for sensitive operations.
  - Pagination and list-changed notifications exist for large or dynamic tool catalogs.

### Aider repository map
- Type: Official documentation and project blog
- URLs:
  - https://aider.chat/docs/repomap.html
  - https://aider.chat/2023/10/22/repomap.html
- Date accessed: 2026-12-08
- Key findings:
  - Aider sends a concise repository map to the LLM containing important files, classes, functions, signatures, and critical definition lines.
  - Tree-sitter extracts symbol definitions and references; a graph-ranking algorithm selects the most relevant map content within a token budget.
  - The map gives the model repo-wide awareness without sending whole files, while still allowing the model to request specific files.
  - This is a practical example of budgeted semantic context: structure first, details on demand.

### Sourcegraph Cody code graph and agentic context
- Type: Official product documentation
- URLs:
  - https://sourcegraph.com/docs/cody/core-concepts/code-graph
  - https://sourcegraph.com/docs/cody/core-concepts/context
  - https://sourcegraph.com/docs/cody/capabilities/agentic-context-fetching
- Date accessed: 2026-12-08
- Key findings:
  - Cody treats code graph data as semantic elements such as definitions, references, symbols, and doc comments produced by an indexer.
  - Indexing can be automatic or CI-driven and varies by language/build system.
  - Agentic context fetching combines code search, file retrieval, terminal/web/MCP/OpenCtx tools, and context reflection before responding.
  - This validates a hybrid model: deterministic code graph plus agentic retrieval, not a single vector index.

### CodeGraphContext
- Type: Official project documentation
- URL: https://codegraphcontext.github.io/
- Date accessed: 2026-12-08; docs header identifies source build v0.6.14
- Key findings:
  - CodeGraphContext transforms repositories into queryable semantic property graphs using tree-sitter and optional SCIP indexing.
  - It exposes the graph through CLI, MCP tools, and an HTTP API gateway, with pluggable graph backends and incremental filesystem synchronization.
  - It supports portable graph bundles for offline sharing/registry integration.
  - Its operating notes emphasize verifying backend/version parity, bounded recursive traversals, memory limits, secrets/redaction review, and treating inferred links as evidence to verify.

### qRaptor Context Graph
- Type: Official product documentation
- URL: https://docs.qraptor.ai/agentic-workspace/tools/system-tools/context-graph
- Date accessed: 2026-12-08
- Key findings:
  - qRaptor precomputes a codebase map plus semantic search during ingest and exposes bounded agent tools such as `context_graph_apps`, `context_graph_overview`, and `context_graph_search`.
  - Graph versions are pinned to the commits they were built from; those tools do not see uncommitted work or newer commits unless a new ingest/version exists.
  - Search results return code with `repo/path:start-end` citations and optional surrounding graph hops.
  - This is a useful precedent for separating pinned snapshot context from live working-copy context.

### Cursor codebase indexing and semantic search
- Type: Official product documentation/blog
- URLs:
  - https://cursor.com/help/customization/indexing.md
  - https://cursor.com/blog/semsearch
  - https://cursor.com/blog/secure-codebase-indexing
- Date accessed: 2026-12-08; secure-indexing post dated 2026-01-27
- Key findings:
  - Cursor builds a searchable codebase index for agent context; semantic search complements exact grep-style search.
  - Cursor reports semantic search improves agent answer accuracy and change retention, especially on larger codebases.
  - Instant Grep is local and does not upload paths/code solely to build the search index; semantic indexing is a separate cloud/indexing path.
  - Secure indexing uses Merkle-tree-style change detection to reuse teammate indexes safely, showing that index identity/incremental sync is a first-class systems problem.

### OpenAI Codex CLI workflow conventions
- Type: Official documentation/cookbook
- URLs:
  - https://learn.chatgpt.com/docs/codex/cli
  - https://developers.openai.com/cookbook/examples/codex/iterating-development-workflows-with-codex
- Date accessed: 2026-12-08
- Key findings:
  - Codex operates against local repositories, can inspect/edit/run tools, supports skills/plugins/subagents, and emphasizes human-visible diffs/commands.
  - `AGENTS.md`, `PLANS.md`, and phase/context files are optional conventions for durable agent guidance and audit trails.
  - This supports Strata generating or consuming project-level agent context files, but Strata should not depend on LLM-specific conventions as its canonical model.

## Conclusion

### Recommended agent-facing shape

Strata should expose agent context through **versioned, bounded, evidence-linked query/tool surfaces**, with MCP as an optional transport rather than the canonical model.

The interface should have three layers:

1. **Context resources**
   - repository/project overview
   - budgeted repository map/entity cards
   - symbol/entity detail with evidence
   - concept classifications and counterevidence
   - variant/configuration coverage
   - diagnostics and known unknowns
   - semantic diff/change-impact summaries

2. **Agent tools/queries**
   - `explain_entity`
   - `entity_impact`
   - `callers/callees/neighbors`
   - `concept_evidence`
   - `coverage_report`
   - `semantic_diff`
   - `history_query` once entity matching exists
   - `generated_code_trace`
   - `external_dependency_context`

3. **Workflow prompts/templates**
   - pre-change impact review
   - refactor planning with evidence
   - generated-code navigation
   - architecture drift explanation
   - corpus/benchmark interpretation

These should be transport-independent first. MCP is a strong candidate transport because it standardizes resources/tools/prompts for LLM hosts, but Strata's payload schemas, entity references, provenance, and trust rules must remain authoritative.

### Snapshot versus live context

Agent APIs need an explicit context mode:

- **Pinned snapshot mode:** repository root + revision/content hash + variant/configuration + fact-store/schema versions. Best for reproducible evidence, CI, audits, and agent citations.
- **Live workspace mode:** current files, unsaved buffers where supported, and freshest available facts. Best for interactive editing, but results must be marked stale/approximate when analysis has not caught up.
- **Hybrid mode:** pinned baseline plus live delta where both are available and clearly labeled.

qRaptor's pinned-ingest model and Aider/Cursor's live-index model are both useful precedents; Strata should support both rather than forcing one.

### Budgeted context, not context dumps

Aider's repo map and CGC/qRaptor's bounded graph tools show that agents need ranked, token-budgeted context. Strata should provide:

- entity cards with signature, kind, location, tier, confidence, and evidence links
- repo maps ranked by structural centrality, recent-change relevance, query relevance, and concept membership
- bounded graph neighborhoods with explicit depth/node/edge limits
- "request more detail" paths rather than dumping entire files by default
- citations that resolve back to entity keys, source ranges, facts, and provenance

### Evidence remains authoritative

LLMs should interpret Strata results, not generate them. Agent-facing payloads must preserve:

- certainty/precision labels
- provenance and producer versions
- variants/configuration applicability
- assumptions and known unknowns
- unresolved/external symbol states
- stale/snapshot/live context mode
- truncation and ranking metadata

Natural-language summaries may be generated by an agent or plugin, but the canonical answer should remain structured and inspectable.

### Security and trust

MCP's own guidance reinforces Strata's existing trust model:

- read-only query/context tools should be the default
- mutating or destructive tools require separate capability and user approval
- tool annotations are untrusted hints, not enforcement
- secrets and source text need explicit redaction/export controls
- plugin-produced or imported-index facts must retain lower-trust provenance
- remote MCP servers/plugins fall under `sandbox-required` or `remote-untrusted` trust tiers

Strata should not expose ambient filesystem, shell, network, or write access through semantic query tools. Agent actions that modify code should go through the host editor/agent's normal approval flow, not through Strata facts.

## Caveats and limitations

- MCP is evolving; the 2025-11-25 spec is current as accessed, but draft/spec changes may alter details.
- Product docs describe behavior at a high level; internal ranking algorithms and exact graph schemas are not fully public.
- CodeGraphContext and qRaptor are younger products; their operating notes are useful cautions but not proof of production maturity.
- Cursor's reported accuracy gains are vendor-reported and task-specific; they support the value of semantic context but are not controlled benchmarks for Strata.
- Aider's repo map is optimized for token-limited chat context, not for durable provenance or multi-revision history.
- LLM agents can misuse even accurate context; Strata can improve grounding but cannot guarantee correct agent behavior.

## Assumptions

- Coding agents will increasingly consume structured project context through tool protocols rather than pasted text.
- Strata's differentiator is evidence-backed cross-language semantics, not generic embeddings or chat UX.
- A local-first, versioned query API is preferable to a hosted-only agent service.
- Agent-facing features should remain optional and trust-gated.

## Project consequence

- Update `long-term-vision.md` LT9 with this research and concrete agent-facing spikes.
- Update `integration-contracts.md` query/API surfaces with agent context modes, budgeted context, citations, and MCP-as-transport guidance.
- Add agent-context payload candidates to the plugin/query payload catalog planning.
- Add research-backlog entries for agent-context evaluation and MCP transport decisions.
- Keep semantic answers structured first; natural-language rendering belongs to hosts/plugins, not the canonical model.
- Treat pinned snapshot context and live workspace context as separate, labeled modes.

## Date

2026-12-08

## Related decisions

- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)
- [`../decisions/no-universal-ir.md`](../decisions/no-universal-ir.md)
- [`../decisions/canonical-semantic-model.md`](../decisions/canonical-semantic-model.md)
- [`../decisions/variant-dimension.md`](../decisions/variant-dimension.md)
- [`../decisions/plugin-runtime.md`](../decisions/plugin-runtime.md)

## Related planning documents

- [`../planning/long-term-vision.md`](../planning/long-term-vision.md)
- [`../planning/mid-term-phase-3-4.md`](../planning/mid-term-phase-3-4.md)
- [`../planning/integration-contracts.md`](../planning/integration-contracts.md)
- [`../planning/research-backlog.md`](../planning/research-backlog.md)
- [`lsp-and-editor-integration.md`](lsp-and-editor-integration.md)
- [`plugin-and-build-sandboxing.md`](plugin-and-build-sandboxing.md)
- [`code-intelligence-interchange-schemas.md`](code-intelligence-interchange-schemas.md)
