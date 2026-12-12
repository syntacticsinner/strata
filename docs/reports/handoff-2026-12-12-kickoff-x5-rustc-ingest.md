# Handoff — Kickoff work session (large): X5 rustc ingestion

**Date:** 2026-12-12
**Session type/effort:** work / large (autonomous kickoff loop)
**Resume point:** Round 4 complete and merged. Next kickoff selects the
Round 5 batch — do not re-survey; the queue below is current.

## What shipped this session

### Round 4 (merged, PR #295 → `dbccfad`) — capability X5 first slice

- `core::ingest::parse_rustc_json`: `rustc --error-format=json` JSONL →
  `Diagnostic`s. Primary-span location (else first span), spanless
  summaries skipped+counted, level error/warning/other →
  Error/Warning/Info, kind `AnalysisFinding`, producer `rustc`.
- `strata ingest rustc <file> [--db <facts.db>] [--json]`: stores
  `diagnostic` facts with `Certainty::Certain` (per-tool authority
  policy — rustc `Certain`, future linters `Likely`),
  `delete_for_source("rustc", <canonical input path>)` replace-on-rerun.
  Without `--db` prints a dry-run diagnostic listing.
- Verified end-to-end: ingest → `strata diagnostics` →
  `strata findings --sarif` (diagnostics appear as
  `diagnostic.analysis_finding` results).
- Decision record `docs/decisions/external-finding-ingestion.md`;
  X5 → Implemented (rustc slice) in capability-extensions; decisions
  README index; repository-map `core::ingest`/`cli::ingest` entries;
  project-status bullet + changelog.

## Verification

`cargo build`/`test --workspace`/`clippy -D warnings`/`fmt --check`
green locally and in CI (PR #295). 3 core parser tests + 2 CLI tests;
manual smoke with synthetic rustc JSONL confirmed store/replace/read/
SARIF flow.

## Completed vs remaining

Lifecycle cluster X3/X4/X5 first slices all landed. Remaining
deferrals:

- X5: ruff/eslint parsers (one module + certainty table entry each),
  rustc `children`/labels (needs diagnostics v2 `related`/`evidence`),
  char-vs-byte column drift on non-ASCII, dedup vs Strata diagnostics
  (X39 territory).
- X3: two-live-store diff, `analyze`/`corpus` gating flag.
- X4: diagnostics v2 `rule_id` supersedes derived diagnostic ruleIds;
  richer rule metadata.
- X2 project-level dead-code/orphan detection — needs entry-point
  model decision.
- Older queue: F2 remainder (ambiguous), D2 remainder (large), D6
  item-5 continuation (resource-lifecycle findings).

## Cadence state

- Decision records this session: `external-finding-ingestion.md`.
- Audit trigger: X1/X3/X4/X5 are capability-catalog items — the
  "3–5 completed roadmap items" trigger arguably hasn't fired on
  roadmap items proper; recorded judgment, revisit if a scoped audit
  is owed at next boundary.

## Where to look

- `core/src/ingest.rs` — rustc JSONL parser + tests
- `cli/src/ingest.rs` — command, store/replace, dry-run mode
- `cli/src/main.rs` `Some("ingest")` arm + usage
- `docs/decisions/external-finding-ingestion.md` — mapping/certainty policy
- `docs/planning/capability-extensions.md` — X-row status table
