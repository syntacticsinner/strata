# Decision: Canonical Language Semantic Model Schema in `core`

**Status:** Accepted
**Date:** 2026-12-06

## Context and forces

`no-universal-ir` mandates a semantic fabric with a "language semantic model"
representation, but until now each frontend (`rust`, `python`, `go`) exposed
its own shapes: `PyImport`/`GoImport` types, per-language doc-comment handling
in the CLI, and `EntityProfile` assembly from frontend-specific APIs. The
2026-12-06 scaling audit (finding F2) identified this convergence debt: every
added language and every new consumer would re-pay the same adaptation cost.

## Decision

Define the canonical schema in `strata_core::semantic_model` and require every
frontend to lower into it:

- `SemanticFile`: the per-file aggregate — `language`, `symbols`, `imports`,
  `calls`, `comments`, plus derived documentation (`file_doc`,
  `symbol_docs`).
- Shared vocabulary moved from `frontends::model` (re-exported there for
  compatibility): `Symbol`, `SymbolKind`, `TextRange`, `Comment`, `Callee`,
  `CallSite`, `FunctionCalls`, `Position`.
- New canonical `Import`/`ImportedName` normalize import declarations across
  languages: module path, member names, relative-import level (Python
  leading dots), wildcard, whole-path alias, and source range. Rust `use`
  trees expand to single paths lowered as `from <prefix> import <last
  segment>`; Python `import`/`from` and Go import specs map directly.
- Documentation is derived through shared helpers (`attached_docs`,
  `file_doc_text`) with per-language doc predicates and Python's
  module-docstring heuristic kept in the frontend — consumers never
  reimplement comment syntax.
- Per-language extras stay in project-resolution layers
  (`python_project`, `go_project`), consistent with the fabric decision.

Consumers (`strata concepts` profiles, `strata diff` snapshots) build
exclusively from `SemanticFile`.

## Alternatives considered

### Alternative 1: Keep per-frontend shapes, adapt at each consumer

**Pros:** No refactor; each consumer handles what it needs.

**Cons:** O(N) duplicated extraction per language and per consumer — the
exact convergence debt the audit flagged. Rejected.

### Alternative 2: One universal IR

**Pros:** Single shape for everything.

**Cons:** Already rejected by `no-universal-ir`. This schema is the canonical
record *within* the language semantic model representation, not a merged IR.

### Alternative 3: Schema in the `frontends` crate

**Pros:** Closer to the tree-sitter types that produce it.

**Cons:** `core` is the fabric's home and `frontends` already depends on
`core`; canonical types must live in `core`. Rejected.

## Consequences and trade-offs

### Positive consequences

- Adding language N costs one `semantic_model()` lowering instead of N
  consumer adaptations.
- Cross-language consumers (concepts, diff, fact store, future analyses)
  see one shape.
- Documentation derivation is tested once in core instead of per consumer.

### Negative consequences

- `Import` is intentionally lossy (Rust use-tree grouping, Python
  binding rules); resolution layers keep language-specific detail.
- `TextRange::of` could not move to `core` (no tree-sitter dependency), so
  it lives on as `frontends::model::range_of`.

## Evidence or research links

- [`2026-12-06-scaling-architecture-review.md`](../audits/2026-12-06-scaling-architecture-review.md) — finding F2
- [`no-universal-ir.md`](no-universal-ir.md) — the fabric decision this implements
- [`../architecture/representations.md`](../architecture/representations.md) — language semantic model row

## Implementation notes

- `SemanticFile::empty(language)` covers files a frontend cannot parse.
- `symbol_docs` attaches the contiguous comment block above each symbol;
  `file_doc` collects all doc comments (Python prepends the module
  docstring).
- `strata diff` snapshots now include Go symbols alongside Rust and Python.

## Evidence basis

Implemented 2026-12-06 on `feature/semantic-model`: `core::semantic_model`,
`semantic_model()` on `RustFile`/`PythonFile`/`GoFile`, canonical `Import`
replacing `PyImport`/`GoImport`, and `SemanticFile`-based profile/snapshot
construction in the CLI.

## Last updated

2026-12-06
