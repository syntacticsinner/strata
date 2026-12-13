# Decision: Comment Facts and Workaround Archaeology (Capability X18 first slice)

**Status:** Accepted
**Date:** 2026-12-12

## Context and forces

The capability catalog's X18 (dreaming item S4, "workaround
archaeology") asks for queries over `TODO`/`FIXME`/`allow`/`nolint`-style
markers. `SemanticFile.comments` already carries every comment with a
source range for all eight frontends, but comments were never persisted
— there was no fact family to query, and `strata entities` discarded
them after lowering.

Forces:

- The fact store is the query substrate: archaeology needs `strata
  facts`-style access, variant tags, provenance, and replace-on-rerun
  invalidation, so comments must become facts produced by
  `strata entities` (and therefore `strata analyze`).
- Marker classification is lexical and language-agnostic; per-language
  marker tables would multiply maintenance for little precision gain
  at this stage.
- "Which entity does this comment concern" is the useful attribution;
  doc comments precede their symbol rather than sitting inside its
  range, so pure containment misses them.
- Age/history ("how old is this TODO") needs LT6 temporal identity —
  explicitly out of scope for the first slice.

## Decision

- **New fact family `comment`** (`Fact::Comment`): `file_path`,
  `position {row, col}`, raw `text` (markers included), `entity`
  (qualified symbol name or `null`), standard provenance. Emitted by
  `entity_facts` in `cli::entities` per comment, variant-tagged like
  sibling entity facts, covered by per-file replace-on-rerun.
- **Entity attribution** (`cli::entities::attributed_comments`):
  contiguous same-column comment lines group into blocks (keeps
  trailing `# noqa`-style comments on code lines out of doc blocks);
  a block attributes to the innermost symbol whose range contains its
  first line, else to the nearest following non-`use` symbol within
  `COMMENT_ATTACH_GAP_ROWS` (2) — the doc-comment attachment case.
  `use`/import bindings are excluded as followers since doc comments
  attach to declarations, not imports.
- **Marker taxonomy lives query-side** (`core::workarounds`):
  `MarkerKind` (`todo`/`fixme`/`hack`/`xxx`/`suppression`) with a
  needle table matched case-insensitively on alphanumeric boundaries
  (`todo` hits `TODO:` but not `todoist`; `_` counts as a word char).
  Suppression needles cover the common comment-carried directives
  (`nolint`, `noqa`, `eslint-disable*`, `ts-ignore`/`ts-expect-error`/
  `ts-nocheck`, `SuppressWarnings`, `NOSONAR`, `noinspection`,
  `pylint: disable`, `checkstyle`, `clang-format off`, `prettier-ignore`,
  `biome-ignore`, `rustfmt::skip`, ...).
- **Surface:** `strata workarounds <db> [--kind KIND] [--entity SUBSTR]
  [--json]` — hits grouped by kind with `file:row:col [entity]`
  snippets; JSON via `strata-result/1`.

## Alternatives considered

- **Parse-time marker classification stored on the fact:** rejected —
  keeps raw text canonical and lets the taxonomy evolve without a
  fact-schema migration (`FACT_SCHEMA_VERSION` stays 1; new fact
  *types* need no version bump).
- **Attribute-level suppressions (`#[allow]`, `#[expect]`):**
  deferred — they are syntax, not comments; needs an attribute fact
  family per language. Recorded as a follow-up, not silently dropped.
- **Git-age enrichment now:** rejected — LT6 temporal identity is a
  prerequisite per the synthesis; the first slice reports locations
  and entities only.

## Consequences and trade-offs

- `strata entities --db` fact volume grows by the repo's comment
  count — modest next to symbol/reference facts, same replace-on-rerun
  cost.
- Attribution is heuristic: comments between items attach to the
  *following* declaration within the gap; genuinely file-level notes
  farther away stay unattributed (`<file>`). Documented limitation,
  tunable via `COMMENT_ATTACH_GAP_ROWS`.
- `#[allow]`-style attribute suppressions — a major Rust workaround
  class — remain invisible until attribute facts exist.
