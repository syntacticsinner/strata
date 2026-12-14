# Decision: Corpus manifest format and pilot corpus selection

**Status:** Accepted — format implemented in `core::corpus` + `strata corpus`,
runner implemented in `cli::corpus` (`strata corpus run`, 2026-12-10);
first pilot baselines recorded under `corpus/baselines/`
**Date:** 2026-12-09

## Context and forces

Roadmap 2H and mid-term M4/C1 require a canonical corpus manifest and pilot
projects before Phase 3 UI work ("Gate 3: before UI work — corpus baseline
exists for at least medium projects"). `integration-contracts.md` §13 lists
the required record fields. `research/real-world-corpus-projects.md`
provides candidate projects sized and classified by ecosystem.

Constraints:

- Do not commit large repositories; pin external revisions and record
  hashes/manifests.
- Metrics must distinguish hand-written vs generated vs vendored code
  (corpus research notes Kubernetes is ~40% test code and heavy codegen).
- Pilots should be small-to-medium first — flagship Linux/Firefox scale
  comes later once baselines exist.
- Each pilot should exercise build systems Strata actually parses.

## Decision (proposed)

### 1. Manifest format

A single versioned TOML manifest at `corpus/manifest.toml` (repo-relative),
consistent with `strata.toml`/concept-file conventions. Implemented as
`core::corpus` (`CorpusManifest`/`CorpusEntry`/`CorpusBaseline`,
`MANIFEST_VERSION = 1`) and exercised by `corpus/manifest.toml`:

```toml
version = 1

[[entries]]
project     = "ripgrep"
repo        = "https://github.com/BurntSushi/ripgrep"   # or path = "../local/checkout"
revision    = "<pinned commit sha>"                     # required for enabled repo entries
license     = "MIT OR Unlicense"
languages   = ["rust"]
build_systems = ["cargo"]
subdir      = "src/vs"                # optional subset scope (monorepos)
exclusions  = ["vendor/", "tests/"]
expected_capabilities = ["entities", "callgraph.rust", "dataflow.*"]
known_limitations = ["macro-heavy crates under-resolved"]
enabled     = true                   # false marks a screening candidate

[entries.baseline]                    # optional; written by corpus runs
files = 0
symbols = 0
call_edges = 0
resolved_call_edges = 0
facts = 0
runtime_ms = 0
memory_bytes = 0
recorded_at = "2026-12-10"
```

Field rules (as implemented — `CorpusManifest::validate` reports problems
without failing the load):

- `version` is bumped on incompatible manifest changes; old manifests must
  keep parsing or fail loudly (`CorpusError::Version`).
- `repo` and `path` are mutually exclusive; one is required. `path` entries
  resolve relative to the manifest file's directory.
- `revision` is mandatory for *enabled* entries with `repo` — reproducibility
  is the point; disabled candidates may be declared before pinning.
- `license` is recorded for every entry; proprietary/redistribution-
  restricted projects are excluded from the corpus (e.g. Redis pinned at
  7.2.x, the last BSD-licensed line).
- `expected_capabilities` names `strata passes` entries or families
  (`callgraph.rust`, `dataflow.*`, `entities`, `deps`, ...); an empty list
  on a disabled candidate is tolerated.
- `known_limitations` is per-entry free text feeding honest coverage
  denominators.
- `baseline` fields are written by the corpus runner, not by hand;
  `runtime_ms`/`memory_bytes` are observations, not correctness signals.
- `strata corpus <manifest> [--json] [--strict]` validates the manifest,
  lists entries, and exits non-zero under `--strict` when problems exist.
- `strata corpus run` validates the manifest, fetches pinned
  revisions to a checkout dir (default `<repo>/target/corpus-checkouts`,
  outside the scanned tree), runs scan/semantic metrics plus optional
  call-graph and data-flow coverage, and writes per-project baseline
  JSON via `--baselines`. `--results-dir` additionally persists one
  atomic per-entry result JSON as each entry finishes, `--max-rss-mb`
  skips remaining entries once peak RSS exceeds the limit, text
  output streams each entry's line as it completes, and `--resume`
  (requires `--results-dir`) reuses a stored `ok` result only when
  its manifest revision and run-options fingerprint (analysis flags
  plus `CACHE_FORMAT_VERSION`, so cross-upgrade results are never
  reused) still match — `error`/`skipped` entries and changed
  pins/options rerun; `path` entries carry no revision pin and
  `repo` entries without a `revision` pin float on the remote
  default branch, so for both their freshness is manifest+options
  only (delete the results dir to force a rerun).

### 2. Pilot corpus (first slice: 6 projects, one per language family)

Chosen to be small-to-medium, permissively licensed, and to exercise
*implemented* parsers/frontends:

| Project | Lang(s) | Build system exercised | Rationale |
|---|---|---|---|
| **ripgrep** (BurntSushi/ripgrep) | Rust | Cargo (+ workspace) | Canonical well-structured Rust; workspace/member coverage; moderate size |
| **Redis** (redis/redis) | C | Makefile | Exercises the Makefile parser + C frontend + `c::preproc` variants on real macro-heavy C; single-domain, ~200k LOC |
| **caddy** (caddyserver/caddy) | Go | go.mod | Medium Go service; modules, generics, interfaces — realistic `go::build`/`go.mod` coverage |
| **pytest** (pytest-dev/pytest) | Python | pyproject/setuptools | Real-world Python packaging variety; decorators/dynamic patterns stress documented CFG limits |
| **VS Code subset** (microsoft/vscode) | TypeScript | npm workspaces + gulp/esbuild | TS flagship at manageable scope via `scope.include`/`exclude`; exercises `package.json`/`workspaces`/`exports` |
| **PostgreSQL subset** (postgresql/postgres) | C | meson (+ autotools fallback noted) | Database-grade C; heavy preprocessor use stress-tests `c::preproc` honesty; scope to `src/backend/utils/` or similar subset |

Alternates if a pilot fails screening (build evidence unavailable, license,
size): `fd`/`bat` (Rust), `curl`/`Envoy` (C/C++), `go-gitea/gitea` or a
Kubernetes `staging/` subset (Go), `httpx`/`flask` (Python), a smaller TS
app such as a Vite/React template repo or `typescript-eslint` subset (TS).

A real polyglot project is deliberately deferred until the per-language
pilots produce baselines; the vertical-slice fixtures already cover
cross-language workflows synthetically.

### 3. Baseline metrics (first version)

Per `near-term-phase-2.md` 2H/H3 and M4/C3: scan coverage, parse
success/error-recovery counts, semantic coverage (symbols/imports per
file), call-graph resolution rate, data-flow fact counts, `diagnostic`
fact counts by kind, fact-store size, wall time, peak memory, cache hit
rate, and concept-classification distribution. All reported with the
analysis profile used.

## Alternatives considered

### Alternative 1: Per-project manifest files (`corpus/<name>/manifest.toml`)

**Pros:** scales to many projects; per-project READMEs.
**Cons:** harder to diff/validate as a set; premature directory structure
before the runner exists.

### Alternative 2: JSON manifest

**Pros:** matches fact export format.
**Cons:** TOML matches `strata.toml`/concept definitions and is friendlier
for hand-editing expectations/baselines.

### Alternative 3: Include flagship projects immediately (Linux, Firefox, Kubernetes)

**Pros:** maximum stress.
**Cons:** research and near-term plan both say medium pilots first;
flagships without baselines produce unactionable numbers and long runtimes.

## Consequences and trade-offs

### Positive consequences

- Phase 3 gate "corpus baseline exists" becomes concrete and checkable.
- `expectations.known_gaps` forces honest coverage denominators — feeds the
  dreaming-synthesis coverage/diagnostics direction.
- Pinned revisions + recorded hashes make runs comparable across Strata
  revisions.

### Negative consequences

- Fetching/building pilot checkouts needs a cache strategy outside the
  repo and network access at run time (documented, not implicit).
- `scope.include`/`exclude` subset pilots are approximations; record them
  as such in reports.
- Baseline fields will churn as analyses improve; version the baseline
  schema with `corpus_schema`.

### Trade-offs

- Single-file manifest trades per-project ergonomics for simplicity until
  the corpus outgrows it.

## Evidence or research links

- `docs/research/real-world-corpus-projects.md` — candidate sizing,
  build systems, generated-code density warnings.
- `docs/research/frontend-and-search-substrate-options.md` — storage/search
  expectations the baselines will test.
- `docs/planning/near-term-phase-2.md` §2H; `mid-term-phase-3-4.md` M4/C1–C4.
- `docs/planning/integration-contracts.md` §13.

## Assumptions and conditions

### Assumptions

- Pilot projects' licenses permit cloning/analysis for benchmarking.
- A future `strata corpus` runner can fetch pinned revisions; until then
  manifests are validated by hand.
- Subset scoping via `scope.include`/`exclude` is sufficient for VS Code
  and PostgreSQL pilots.

### Conditions for revisiting

- A pilot's build evidence is unavailable in practice (e.g. caddy's
  release builds need network) → swap to the named alternate.
- Manifest outgrows single-file ergonomics → split per-project.
- Corpus research upgrades a flagship to pilot status → add entries; the
  format already supports them.

## Related decisions

- [`sample-project.md`](sample-project.md)
- [`per-project-config-file.md`](per-project-config-file.md)
- [`variant-dimension.md`](variant-dimension.md)

## Evidence basis

Based on `docs/research/real-world-corpus-projects.md`, near-term/mid-term
planning docs, and the integration contracts as of 2026-12-09. The manifest
format (`core::corpus`, `strata corpus`, `corpus/manifest.toml` pilot
entries pinned 2026-12-10) and the runner (`strata corpus run`,
`corpus/baselines/` first measurements) are implemented as of 2026-12-10.

## Last updated

2026-12-14
