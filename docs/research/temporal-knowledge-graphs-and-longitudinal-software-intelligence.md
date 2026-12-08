# Temporal knowledge graphs and longitudinal software intelligence for Strata

## Question

How should Strata model time, history, and longitudinal software intelligence without conflating source revisions, fact validity, inference time, and inferred entity continuity?

## Context

Strata already plans longitudinal history through semantic snapshots, semantic diff, and confidence-scored `entity_match`/`entity_uid` facts. LT6 covers rename/move tracking and historical queries; LT13 covers storage/indexing at scale. This note checks temporal knowledge-graph and software-mining precedents to refine the history contract before implementation.

The key design problem is that "history" has several distinct clocks:

- **Source time:** when a commit/change occurred or was authored.
- **Valid time:** when a fact was true in the modeled world.
- **System/recorded time:** when Strata observed, stored, corrected, or superseded the fact.
- **Inference time:** when a matcher or analyzer produced a historical link.

## Sources

### XTDB — Time in XTDB
- Type: Official documentation
- URL: https://docs.xtdb.com/about/time-in-xtdb.html
- Date accessed: 2026-12-08
- Key findings:
  - XTDB distinguishes system time from valid time and calls the combination bitemporal.
  - Valid time tracks when a fact is considered true in the real world; system time tracks when the database learned it.
  - Valid time supports backdating corrections, retrospective fixes, and future-dated facts.
  - This is directly relevant to Strata facts that may be corrected, backfilled, or produced from older snapshots.

### Semantica — Temporal Intelligence
- Type: Official documentation
- URL: https://docs.getsemantica.ai/reference/temporal/
- Date accessed: 2026-12-08
- Key findings:
  - Semantica's bi-temporal model uses `valid_from`/`valid_until` for real-world validity and `recorded_at`/`superseded_at` for system knowledge.
  - Facts can remain open-ended or be superseded by later records.
  - This provides a compact field vocabulary for temporal facts: validity interval plus recording/supersession metadata.

### CoordiNode — Temporal Edges (Bitemporal)
- Type: Official documentation
- URL: https://docs.coordinode.com/cypher/temporal-edges
- Date accessed: 2026-12-08
- Key findings:
  - Temporal edges store multiple versions of the same relationship, each with a validity interval.
  - Reads normally return currently valid versions; point-in-time and window queries can inspect history.
  - The system combines valid-time predicates with MVCC/transaction-time snapshots, showing that temporal edges and temporal database state compose.
  - Relevant to Strata if call/reference/concept relationships become temporal or revision-scoped.

### Software Heritage
- Type: Official project documentation
- URLs:
  - https://www.softwareheritage.org/software-heritage-features/
  - https://www.softwareheritage.org/how-to-archive-reference-code/
  - https://www.softwareheritage.org/software-heritage-faq/
- Date accessed: 2026-12-08
- Key findings:
  - Software Heritage archives publicly available source code and development history as a Merkle DAG.
  - It provides persistent SWHIDs, browsing/search, API access, vault downloads, and citations.
  - It is a preservation/evidence source, not a semantic code-intelligence index; useful as an external provenance/archive boundary for Strata.

### GH Archive
- Type: Official project documentation/repository
- URLs:
  - https://www.gharchive.org/
  - https://github.com/igrigorik/gharchive.org
  - https://github.com/GoogleCloudPlatform/githubarchive
- Date accessed: 2026-12-08
- Key findings:
  - GH Archive records public GitHub events in hourly JSON archives and a BigQuery dataset updated hourly.
  - It covers the public GitHub event stream from 2011 onward.
  - It is event/metadata evidence, not full semantic source history; useful for ecosystem timelines, not canonical code facts.

### PyDriller
- Type: Official documentation
- URLs:
  - https://pydriller.readthedocs.io/en/latest/intro.html
  - https://pydriller.readthedocs.io/en/latest/repository.html
  - https://pydriller.readthedocs.io/en/latest/tutorial.html
- Date accessed: 2026-12-08
- Key findings:
  - PyDriller is a Python framework for mining Git repositories: commits, developers, modified files, diffs, churn, and related process metrics.
  - It supports local/remote repositories, commit ranges, branches, dates, and configurable filtering.
  - It demonstrates the practical shape of longitudinal software analysis: iterate revisions, extract deltas, and derive process/structural metrics.

### World of Code
- Type: Official project documentation/catalog
- URLs:
  - https://worldofcode.org/docs/
  - https://www.worldofcode.org/catalog
  - https://zenodo.org/communities/woc/about
- Date accessed: 2026-12-08
- Key findings:
  - World of Code connects public Git repositories into a cross-project dataset of commits, trees, blobs, projects, authors, files, and dependencies.
  - It performs deforking, author aliasing, blob/commit cross-references, and dependency extraction across many languages.
  - It illustrates ecosystem-scale longitudinal linking, but its scale and curation pipeline are far beyond Strata's near-term scope.

### SZZ algorithm and evaluations
- Type: Research papers/documentation
- URLs:
  - https://dl.acm.org/doi/10.1109/ASE.2006.23
  - https://doi.org/10.1145/3340482.3342742
  - https://dl.acm.org/doi/10.1145/3387904.3389295
  - https://dl.acm.org/doi/10.1109/TSE.2016.2616306
- Date accessed: 2026-12-08
- Key findings:
  - SZZ-style algorithms identify bug-introducing changes from bug-fix commits and repository history.
  - They are heuristic: evaluations report false positives/negatives and sensitivity to non-semantic changes, merge practices, and implementation choices.
  - SZZ output should be treated as evidence with confidence, not as authoritative causal history.

## Conclusion

### Strata should be bitemporal at the fact layer, not just revision-aware

Long-term history should distinguish:

- `source_revision` / commit or snapshot identity
- `valid_from` / `valid_to` when the modeled fact was true
- `recorded_at` / `superseded_at` when Strata learned or replaced the fact
- `produced_at` / analyzer or matcher version when inference happened

For most static facts, source revision and valid time coincide. But corrections, backfills, imported external evidence, future scheduled analyses, and matcher updates need system time. A fact store that only stores "current" rows will lose auditability and make it impossible to answer "what did Strata believe when?"

### Entity continuity remains inferred, not temporal identity

Temporal storage does not solve entity identity. A `entity_uid` may link entities across revisions, but it must remain a confidence-scored inference produced by a versioned matcher. History queries should therefore expose:

- observed snapshot differences
- inferred continuity links
- match confidence/evidence/counterevidence
- ambiguity, split, and merge candidates
- matcher version and invalidation inputs

Do not let a temporal graph silently treat `entity_uid` as a primary key across all time.

### Prefer append-only/provenance-preserving history

Longitudinal storage should favor append-only facts with supersession over destructive updates. Current/latest views can be materialized for performance, but they should be rebuildable projections over immutable or content-addressed evidence.

Useful history primitives:

- snapshot registry: revision/content hash/config/variant/schema versions
- fact timelines: validity and system-time intervals
- entity-match timeline: revision-pair match facts with confidence
- derived timeline queries: bounded by entity kind, revision range, variant, confidence, and fact family
- external evidence links: archive IDs, event IDs, issue/PR references, package versions

### External history sources are evidence, not canonical truth

Software Heritage, GH Archive, World of Code, PyDriller-style mining, and SZZ-like analyses are valuable external evidence classes. Strata should ingest them only as provenance-tagged evidence with confidence and license/privacy constraints. They should not silently become canonical semantic facts.

Examples:

- Software Heritage/SWHID can anchor source snapshots.
- GH Archive can provide ecosystem event timelines.
- World of Code-style maps can inspire cross-project identity/dependency research.
- PyDriller-style mining can inform change-process metrics.
- SZZ-like analyses can produce low-confidence bug-introduction hypotheses.

### Longitudinal queries need strict bounds and uncertainty labels

Useful queries include:

- "when did this contract first appear?"
- "what changed around this entity between releases?"
- "which inferred continuations are ambiguous?"
- "what evidence links this bug fix to earlier changes?"
- "how has this dependency or concept evolved?"

Each result should state whether it is observed, inferred, approximate, stale, or external. Historical claims should cite snapshots, match facts, and producer versions.

## Caveats and limitations

- Bitemporal systems differ in semantics; Strata should adopt the concepts, not a specific database model.
- Git timestamps can be misleading due to rebases, amended commits, clock skew, and imported histories.
- Entity matching across long histories remains approximate; confidence must be visible.
- External archives/events may have licensing, privacy, retention, and coverage gaps.
- World of Code/GH Archive are ecosystem-scale resources; they are inspiration/evidence sources, not near-term dependencies.
- SZZ and similar causal mining are heuristic and should never be presented as proof.

## Assumptions

- Long-term Strata will store multiple semantic snapshots and derived facts over time.
- Users will value auditability and explainable history more than a single mutable current graph.
- External history sources will remain optional evidence, not required infrastructure.
- Storage costs require bounded retention, projection, and sampling policies.

## Project consequence

- Update LT6 to require bitemporal fact metadata and explicit observed-vs-inferred history labels.
- Update LT13 to treat temporal indexes/projections as rebuildable views over append-only evidence.
- Extend the history contract in `integration-contracts.md` with valid/system time, matcher provenance, and bounded temporal query rules.
- Add research-backlog questions for the fact-level temporal schema, history query API, and external archive/event ingestion policy.
- Keep `entity_uid` inference separate from temporal storage; time does not create identity.

## Date

2026-12-08

## Related decisions

- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)
- [`../decisions/no-universal-ir.md`](../decisions/no-universal-ir.md)
- [`../decisions/canonical-semantic-model.md`](../decisions/canonical-semantic-model.md)
- [`../decisions/variant-dimension.md`](../decisions/variant-dimension.md)

## Related planning documents

- [`../planning/long-term-vision.md`](../planning/long-term-vision.md)
- [`../planning/mid-term-phase-3-4.md`](../planning/mid-term-phase-3-4.md)
- [`../planning/integration-contracts.md`](../planning/integration-contracts.md)
- [`../planning/research-backlog.md`](../planning/research-backlog.md)
- [`historical-entity-identity.md`](historical-entity-identity.md)
- [`code-intelligence-interchange-schemas.md`](code-intelligence-interchange-schemas.md)
