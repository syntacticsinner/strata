# Historical entity identity and rename/move tracking for Strata

## Question

What historical identity model should Strata use so entities can be tracked across revisions, renames, moves, refactors, and configuration variants without silently merging unrelated symbols?

## Context

Strata's current entity identity is snapshot-local: files use `file:<path>` and functions use names such as `function:<path>::<name>`. `core::diff` compares semantic snapshots, but there is no durable entity UID or history service. Long-term goals include semantic diffs across many revisions, architectural drift detection, concept evolution, refactoring discovery, and agent-facing change planning. If identity is designed late, facts, concepts, UIs, plugins, and analyses will all inherit brittle path/name assumptions.

This note checks how mature code-intelligence and diff systems represent identity and how software-evolution research approaches entity matching.

## Sources

### Kythe schema
- Type: Official schema documentation
- URL: https://kythe.io/docs/schema/
- Date accessed: 2026-12-08
- Key findings:
  - Kythe nodes are identified by VNames with `language`, `corpus`, `root`, `path`, and `signature` fields.
  - `signature` should be deterministic for the same indexer input but does not need to be stable across versions of the input.
  - File nodes are used to link outputs of discrete indexer runs and may have greater stability than ordinary VNames.
  - Kythe models source locations as anchors and semantic entities as nodes with typed edges such as `defines`, `defines/binding`, `ref`, and `ref/call`.
  - The model separates concrete source regions from abstract semantic entities, which is directly relevant to Strata's evidence-first design.

### SCIP protocol
- Type: Official protocol schema/documentation
- URLs:
  - https://github.com/scip-code/scip/blob/main/scip.proto
  - https://github.com/scip-code/scip/blob/main/docs/scip.md
- Date accessed: 2026-12-08
- Key findings:
  - `Index` metadata records protocol version, tool info, project root, and text encoding.
  - `Symbol` is a structured package/descriptor identity with a canonical string form; descriptors can carry names, disambiguators, and suffix kinds such as namespace, type, term, method, parameter, meta, local, and macro.
  - Local symbols are explicitly document-scoped.
  - `external_symbols` represent referenced entities defined outside the indexed package.
  - SCIP provides strong snapshot identity for navigation, but it is not a longitudinal identity service.

### Git rename/copy detection
- Type: Official Git documentation
- URLs:
  - https://git-scm.com/docs/gitdiffcore.html
  - https://git-scm.com/docs/diff-options
- Date accessed: 2026-12-08; manual notes latest version 2.44.0 in fetched page, with newer versioned docs available
- Key findings:
  - Git's rename detection is file-pair based, not entity based.
  - It compares deleted/added or modified/original file contents using an extent-of-change similarity score.
  - Similarity thresholds are configurable (`-M`, `-C`, `-B`, `diff.renameLimit`).
  - Rename detection can use cheap subset detection followed by exhaustive comparison, so it is heuristic and scale-sensitive.
  - Git rename detection is useful evidence for file moves but should not be treated as semantic entity identity.

### Difftastic
- Type: Official project manual and issue tracker
- URLs:
  - https://difftastic.wilfred.me.uk/introduction
  - https://difftastic.wilfred.me.uk/diffing.html
  - https://github.com/Wilfred/difftastic/issues/974
- Date accessed: 2026-12-08; manual describes version 0.73.0
- Key findings:
  - Difftastic parses syntax trees and computes a lowest-cost route through a graph of tree positions, producing structural rather than line-oriented diffs.
  - It is designed for readable patch-style output, not patch generation or entity identity.
  - A reported issue shows struct renames can be shown as text changes rather than semantic renames, especially in complex multi-entity refactors.
  - This supports treating structural diff output as evidence for matching, not as durable identity.

### sem semantic diff
- Type: Project documentation/source
- URLs:
  - https://ataraxy-labs.github.io/sem/details.html
  - https://github.com/Ataraxy-Labs/sem/blob/11675d12/crates/sem-core/src/model/identity.rs
- Date accessed: 2026-12-08
- Key findings:
  - `sem` performs entity-level diffs over functions, classes, properties, config paths, and other entities.
  - Its documented matching has three phases: exact entity ID, structural/content hash for renames/moves, and fuzzy similarity above a threshold for probable renames.
  - Source shows classification into unchanged, modified, renamed, moved, added, and deleted-like outcomes based on ID, path, parent, content hash, and similarity.
  - It is a useful concrete example of phased entity matching, but it is a smaller project and should not be treated as authoritative for Strata's identity model.

### Software entity matching research
- Type: Academic papers
- URLs:
  - https://users.soe.ucsc.edu/~ejw/papers/kim-wcre2005.pdf
  - https://homepages.uc.edu/~niunn/papers/ASE23.pdf
  - https://arxiv.org/pdf/1704.01544v1.pdf
- Date accessed: 2026-12-08
- Key findings:
  - Software evolution research treats entity matching across revisions as a distinct problem from text diffing.
  - Function/entity rename detection uses multiple similarity factors rather than names alone.
  - ReMapper (ASE 2023) argues that qualified name, implementation, and references together distinguish entities, and uses iterative matching because reference similarity depends on entity mappings.
  - RefDiff detects refactorings using static-analysis models and similarity heuristics, reporting high precision but imperfect recall on Java benchmarks.
  - The literature supports confidence-scored, multi-signal matching with explicit false-positive/false-negative awareness.

### Glean schema evolution
- Type: Official documentation
- URL: https://glean.software/docs/schema/changing/
- Date accessed: 2026-12-08
- Key findings:
  - Glean schemas are versioned and compatibility is enforced for old/new clients and data.
  - Schema identity is a hash of schema contents; derived predicates can bridge old and new predicate shapes.
  - This is directly relevant to Strata's fact-family versioning, though it does not solve entity identity across source revisions.

## Conclusion

### Recommended identity model

Strata should keep the planned separation between:

1. **Entity key** — deterministic within one snapshot/configuration.
2. **Entity UID** — durable only when a history matcher has enough evidence to link entities across revisions.

The entity key should include kind, repo-relative path, qualified/symbol path, language, optional container/namespace, optional overload disambiguator, optional variant applicability, and optional declaration role. It should not pretend to be stable across moves or renames.

The entity UID should be treated as an **inferred historical link**, not a guaranteed identity. It should be created by a versioned matcher that records:

- matcher name/version
- candidate source and target entity keys
- match type: unchanged, modified, renamed, moved, split, merged, deleted, added, or ambiguous
- confidence/score
- feature evidence used
- counterevidence and ambiguity notes
- revision pair and configuration context
- provenance linking to the snapshots and matcher inputs

### Matching strategy

Use a phased, confidence-scored matcher rather than a single heuristic:

1. **Exact key match**
   - Same canonical entity key in adjacent snapshots is the strongest automatic link.
   - If content or signature changed, the link is still likely but should carry a modification/change record.

2. **File move + unchanged/near-unchanged entity**
   - Use file-level move evidence plus entity path/symbol path and content fingerprints.
   - File moves alone are weak evidence; a moved file can contain entirely different entities.

3. **Qualified-name and container continuity**
   - Symbol path, parent/container, language, kind, and signature help distinguish same-named entities.
   - Names alone are never sufficient.

4. **Content/structural fingerprints**
   - Use normalized content, AST/semantic structure, signature shape, and body fingerprints where available.
   - Formatting/comment-only changes should not break identity; semantic changes should be recorded as modifications.

5. **Reference/call/import neighborhood**
   - Callers, callees, imports, types, and contract edges can support matching.
   - Reference similarity can be circular because references depend on matched entities; use it iteratively or as a later confirmation signal.

6. **Git rename/copy detection**
   - Treat Git rename/copy output as weak file-level evidence, not semantic truth.
   - Useful for file moves and large refactors, but thresholds and heuristics must be exposed.

7. **Human confirmation/override**
   - Allow users to confirm, reject, or correct matches.
   - Human-confirmed links should have stronger provenance than inferred links but still remain revisable.

### Ambiguity and non-merge rules

- Never silently merge entities solely because names or content hashes match.
- Represent multiple candidate UIDs as ambiguity rather than choosing arbitrarily.
- Support splits and merges explicitly; one entity can become many, and many can become one.
- Local variables, parameters, macro expansions, and generated entities may remain snapshot-local unless there is a compelling reason and reliable evidence.
- External symbols need separate identity rules tied to package/version/symbol descriptors.
- Variant-specific entities should include applicability context so a symbol that exists only under one configuration is not treated as globally continuous.

### Storage implications

Long-term history should store:

- immutable semantic snapshots or references to content-addressed snapshots
- entity keys per snapshot
- inferred entity links/matches
- match evidence and confidence
- human confirmations/overrides
- concept/classification snapshots where useful
- query projections for history, not raw duplication of every fact by default

Match facts should be invalidatable when snapshots, matchers, or entity extraction versions change.

## Caveats and limitations

- Kythe and SCIP provide strong snapshot identity but not a complete longitudinal UID model.
- Git rename detection is file-level and heuristic; it cannot identify renamed functions inside unchanged files.
- Difftastic and sem show practical phased matching approaches, but neither is a complete historical identity system.
- Entity matching research is mostly Java/function-centric; cross-language, cross-configuration, and generated-code matching remain less studied.
- Reference-based matching can reinforce earlier mistakes if matches are wrong.
- Perfect identity across arbitrary refactors is impossible; the correct goal is explainable, confidence-scored continuity.

## Assumptions

- Strata will eventually store multiple revisions or accept externally supplied revision pairs.
- Semantic snapshots can be versioned and reproduced.
- Human confirmation is acceptable for ambiguous high-value matches.
- Long-term history is valuable enough to justify a separate matcher subsystem.

## Project consequence

- Keep `integration-contracts.md` §1 as the canonical contract, but refine it with the phased matcher model above.
- Update `long-term-vision.md` LT6 to require entity-match facts with confidence/evidence before longitudinal queries.
- Add a future `entity_match`/`entity_uid` fact family only after the entity-key schema is stable.
- Do not implement rename detection as part of ordinary `strata diff` until the match contract and confidence model exist.
- Treat Git rename detection, structural hashes, and fuzzy similarity as matcher inputs, not identity authorities.
- Add matcher versioning to cache keys and fact provenance.

## Date

2026-12-08

## Related decisions

- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)
- [`../decisions/no-universal-ir.md`](../decisions/no-universal-ir.md)
- [`../decisions/canonical-semantic-model.md`](../decisions/canonical-semantic-model.md)
- [`../decisions/variant-dimension.md`](../decisions/variant-dimension.md)

## Related planning documents

- [`../planning/integration-contracts.md`](../planning/integration-contracts.md)
- [`../planning/long-term-vision.md`](../planning/long-term-vision.md)
- [`../planning/research-backlog.md`](../planning/research-backlog.md)
- [`../research/code-intelligence-interchange-schemas.md`](code-intelligence-interchange-schemas.md)
- [`prior-art-open-source-projects.md`](prior-art-open-source-projects.md)
