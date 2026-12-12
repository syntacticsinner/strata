# Storage and Query Architecture

This document describes the storage and query architecture. A minimal SQLite-backed fact store is implemented; the broader storage layers and query APIs remain **proposed**.

## Overview

A single database technology is unlikely to be ideal for all needs. Strata uses a **logical fact store** with different physical indexes optimized for different access patterns.

## Storage shape

### Immutable, content-addressed artifacts

**Purpose:** Store parser outputs and analysis snapshots.

**Contents:**
- Parsed syntax trees
- Semantic snapshots
- Analysis intermediate results
- Build graphs
- Exported compiler data

**Characteristics:**
- Immutable once written
- Addressed by content hash
- Can be cached and reused
- Supports deduplication

**Use cases:**
- Incremental parsing and analysis
- Cache for expensive computations
- Reproducible snapshots
- Historical comparison

### Relational store

**Purpose:** Store normalized entities, configurations, diagnostics, and history.

**Contents:**
- Entities (symbols, files, targets, etc.)
- Relationships between entities
- Configurations and variants
- Diagnostics and findings
- Historical records
- Metadata and provenance

**Characteristics:**
- Schema-enforced structure
- Efficient for joins and aggregations
- Supports constraints and transactions
- Good for structured queries

**Use cases:**
- Entity lookups and navigation
- Configuration management
- Diagnostic storage and retrieval
- Historical queries

### Graph indexes

**Purpose:** Support reachability, dependency traversal, and relationship exploration.

**Contents:**
- Indexes over relational data for graph queries
- Adjacency lists for common traversals
- Precomputed reachability where beneficial
- Relationship type indexes

**Characteristics:**
- Optimized for graph traversals
- May be materialized views over relational data
- Supports recursive queries

**Use cases:**
- Dependency analysis
- Call graph traversal
- Impact analysis
- Concept exploration

### Columnar or analytics storage

**Purpose:** Aggregate metrics over large repositories or many projects.

**Contents:**
- Aggregate statistics
- Time-series data
- Cross-project metrics
- Performance data

**Characteristics:**
- Optimized for analytical queries
- Column-oriented for efficient scans
- Supports aggregations and rollups

**Use cases:**
- Repository statistics
- Trend analysis
- Cross-repository comparisons
- Performance monitoring

### Search index

**Purpose:** Fast identifier, comment, documentation, and symbol lookup.

**Contents:**
- Full-text index of identifiers
- Comment and documentation text
- Symbol names and signatures
- File paths

**Characteristics:**
- Text search capabilities
- Fuzzy matching
- Ranking and relevance

**Use cases:**
- Symbol search
- Documentation search
- Identifier lookup
- Quick navigation

### Object store

**Purpose:** Store large raw artifacts, intermediate dumps, and optional traces.

**Contents:**
- Raw source files
- Large intermediate results
- Traces and logs
- Exported data dumps

**Characteristics:**
- Scalable to large objects
- Cheap storage
- Simple API

**Use cases:**
- Source file archives
- Large analysis outputs
- Debugging traces
- Data exports

## Logical fact store

The user should see one coherent project model, not a collection of unrelated backends. The logical fact store provides:

- Unified query interface
- Transparent routing to appropriate physical storage
- Consistency guarantees across storage layers
- Schema management and evolution

**Current implementation (partial):** `core::fact_store::FactStore` provides a SQLite-backed store for typed facts with provenance and variant tags, plus insertion, type queries, structured `query_exported` filters (`strata facts`), exact/configuration-aware variant queries, `fact_types`, keyset/offset cursor pagination, lossless JSON export/import, scoped invalidation (`delete_for_source*` + replace-on-rerun), `PRAGMA user_version`-tracked schema migrations (2E/E1), normalized endpoint/lookup columns and indexes (caller/callee, function, name, concept, module, ecosystem, diag_kind, producer/configuration/created_at), an FTS5 `search_fts` index (`strata search`), and bounded reachability — recursive-CTE traversal over `call_edge` facts (`strata reach`) plus a SQL recursive-CTE walk over `build_edge` payload endpoints via `json_extract` (`strata reach --build`, both directions; `FactStore::reachable_build_page`, AUDIT-STORE-002). It does not yet provide the full logical-store routing, materialized graph projections, or content-addressed artifact store for large outputs described below.

## Query APIs

Expose multiple query modes for different use cases:

### SQL-like structured querying

**Purpose:** Precise, structured queries over entities and relationships.

**Use cases:**
- "Find all functions that return a specific type"
- "Count symbols by visibility"
- "List all targets that depend on this file"

**Characteristics:**
- Familiar to many developers
- Well-defined semantics
- Good for complex joins

### Datalog-like recursive analysis

**Purpose:** Express recursive relationships and rule composition.

**Use cases:**
- "Find all transitive dependencies"
- "Propagate a property over the call graph"
- "Compute reachability"

**Characteristics:**
- Natural for graph traversal
- Declarative rule specification
- Supports fixed-point computation

### Graph traversal

**Purpose:** Navigate relationships directly.

**Use cases:**
- "Walk the call graph from this function"
- "Find all callers of this function"
- "Trace data flow backward"

**Characteristics:**
- Intuitive for navigation
- Efficient for local queries
- Supports depth limits and filters

### Search

**Purpose:** Text-based lookup.

**Use cases:**
- "Find functions containing 'auth'"
- "Search for TODO comments"
- "Look up symbols by name"

**Characteristics:**
- Fast for fuzzy matching
- Text-focused
- Ranked results

### Typed API for tools

**Purpose:** Programmatic access for tools and plugins.

**Use cases:**
- Editor integration
- Custom analysis tools
- External services

**Characteristics:**
- Type-safe
- Language-specific bindings
- Well-documented contracts

### Natural-language-to-query (future optional layer)

**Purpose:** Conversational interface.

**Use cases:**
- "Show me all database queries"
- "What depends on this module?"

**Characteristics:**
- Translates natural language to structured queries
- Returns results based on inspectable data
- Explicit limitations

**Important:** The language used to ask the question should not be confused with the engine that verifies the answer. A conversational interface translates requests into structured queries, but results are still based on inspectable data.

## Schema evolution

The fact schema will evolve rapidly. Plan for:

- Schema versions
- Migrations
- Compatibility adapters
- Reprocessing policies
- Versioned analysis definitions
- Partial cache reuse
- Reproducible exports

Do not bake unstable concept categories into the lowest storage layer.

## Incrementality and caching

### Content-addressed cache keys

Cache keys should include every input that affects an analysis:
- Content hashes
- Frontend version
- Compiler version
- Flags and target
- Project configuration
- Analysis implementation version
- Relevant dependency facts

A cache hit with a mismatched compiler version or feature configuration is not a valid reuse.

### Dependency tracking

Each analysis result should declare what it depends on:
- Source file content
- Language version
- Compiler configuration
- Build graph
- Imported symbols
- Library models
- Analysis rule versions
- Other derived facts

### Invalidation scopes

Support different update scopes:
- Keystroke-level syntax updates
- File-level semantic updates
- Module-level dependency invalidation
- Configuration-level rebuilds
- Repository-wide re-indexing
- Historical comparison across revisions

## Open questions

- **Storage technology choices:** Specific databases or storage engines to use. Prior art surveyed in [`../research/prior-art-open-source-projects.md`](../research/prior-art-open-source-projects.md): Glean (immutable deduplicated fact DAG on RocksDB + Datalog-style Angle queries) and SCIP (protobuf interchange schema) are the primary references; Zoekt-style trigram indexing for the search-index component
- **Graph database vs. graph indexes:** Whether to use a dedicated graph database or build indexes over relational data
- **Schema versioning strategy:** How to manage schema evolution with minimal disruption
- **Cache granularity:** How fine-grained should caching be?
- **Cross-storage consistency:** How to maintain consistency across different storage layers

## Related documentation

- [`overview.md`](overview.md) — High-level architecture
- [`representations.md`](representations.md) — What is being stored
- [`analysis-engines.md`](analysis-engines.md) — How analyses use storage

## Evidence basis

This document is based on the accompanying technical blueprint plus the current `core::fact_store` implementation. The broader storage and query architecture remains proposed.

## Last updated

2026-12-12
