# Performance and Efficiency Plan

Forward-looking performance plan for Strata, written 2026-12-13 after the
roadmap 4.1 lossless batches (PRs #320/#321) and a fresh measurement pass
over the corpus checkouts. This document complements
[`../development/implementation-roadmap.md`](../development/implementation-roadmap.md) §4.1
and the M5 workstreams in
[`mid-term-phase-3-4.md`](mid-term-phase-3-4.md) (P1–P6); it does not replace
them. Every item below is intended to be **lossless**: no fact, classification,
diagnostic, or query result may change — only the cost of producing them.

## 1. Measured baseline

`strata corpus run corpus/manifest.toml --only ripgrep --with-callgraph
--with-dataflow --with-concepts` on the pinned checkout (202 entries scanned,
88 parseable files; run twice — cold then warm semantic cache):

| Stage | Cold | Warm cache | What it does |
|---|---|---|---|
| scan | 0.1s | 0.1s | file discovery |
| entities | 4.2s | 0.3s | semantic lowering per file (cacheable) |
| callgraph | 32.8s | 32.8s | ≤8 seeds/language → project loaders re-parse crate trees |
| dataflow | 11.3s | 11.3s | parse + CFG lower + 12 analyses per file (uncached) |
| concepts | 55.1s | 55.1s | profiles + call evidence + entity variants (uncached) |
| **total** | **104s** | **99.6s** | |

Prior session measurements (`docs/reports/handoff-2026-12-13-kickoff-perf-batches.md`):
`strata analyze --with-dataflow --with-callgraph` on ripgrep went
29m13s → 183s; `strata concepts` ~240s → 56.6s, byte-identical output.

Two facts dominate the remaining cost:

1. **The same file is parsed ~5–8 times per run.** Each phase owns an
   independent parse: `entities` parses twice per file (once for
   `SemanticFile`, once via `VariantFile::parse` for variants —
   `cli/src/entities.rs:96,141`), `dataflow` parses again for CFG
   lowering, `concepts` parses again in `build_profiles`
   (`semantic_file_for`, which bypasses the `ContentCache` entirely —
   `cli/src/concepts.rs:831,1025`), `entity_variants` parses every
   Go/Rust/C/Cpp file again (`cli/src/concepts.rs:1275`), and the
   call-graph project loaders (`RustProject::load`, `GoProject::load`,
   `ModuleProject::load`, …) re-parse every file in every seeded
   project — and `concepts`' per-language `*_call_evidence` functions
   build *additional* project graphs over every `lib.rs`/`main.rs` and
   every directory, uncapped.
2. **Caching exists but is opt-in, partial, and bypassed.** The
   `ContentCache` already has working `semantic`, `graphs` (CFG), and
   `calls` (call graph via `tree_key`) artifact kinds, but: `analyze`
   and `concepts` expose no `--cache` flag; `corpus run` uses a cache
   only for the entities stage (`dataflow`'s `cfg_graphs` and
   `collect_callgraph` ignore it); `build_profiles` calls the uncached
   `semantic_file_for`; `entity_variants` has no cacheable product at
   all; and cache hit/miss metrics are only recorded for `semantic`.

Everything else — scan, build-model discovery, fact insertion (post
#320), classification itself — is already minor on this corpus. The
plan below therefore concentrates on **parse/product reuse**, then
store write/read paths, then parallelism, then incremental reruns.

## 2. Design principles

- **Lossless verification is the gate.** Every batch A/Bs fact stores
  and CLI output on at least two corpus checkouts (one Rust-heavy,
  one non-Rust) before merge, per the benchmark-before-optimize rule in
  `mid-term-phase-3-4.md` M5/P5.
- **Cache correctness contract already exists:** keys cover content +
  `CACHE_FORMAT_VERSION` + crate version (+ seed/config inputs folded
  in by callers, e.g. `compile_commands_fingerprint`). New artifact
  kinds must honor the same contract — a stale variant or CFG is a
  correctness bug, not a perf bug.
- **Determinism is a feature.** Fact row order, edge order, and
  serialized payloads must stay stable so A/B diffs and cache entries
  are meaningful. §6.1 fixes the known `reaching`-array nondeterminism
  first because it currently makes "identical output" unverifiable.
- **Single-writer store.** `FactStore` is `!Sync` by design; parallelism
  happens in parse/lower/analyze, with ordered collect-then-write.
  Do not add a second connection or relax `transact`'s nesting rule.

## 3. Workstreams

Ordered roughly by measured value. Each is independently landable;
§7 sequences them into batches.

### 3.1 Shared per-run analysis session (the big one)

**Problem.** `analyze`, `corpus run`, `eval`, and `findings --base`
each orchestrate the same phases, and every phase re-derives the same
per-file products. There is no place that says "this file was already
parsed/lowered in this run."

**Proposal.** Introduce an in-process `AnalysisSession` (working name;
fits the P2 scheduler direction in M5):

- Holds the `Repository` scan result once (today `scan_repository*` runs
  up to 3× per `analyze`: entities, build-model, dataflow/callgraph).
- Owns a `HashMap<PathBuf, Arc<ParsedFile>>` populated lazily: the
  first consumer to need a file's frontend object parses it; later
  consumers borrow it. `ParsedFile` is a per-language enum
  (`RustFile`, `PythonFile`, …) exposing the products phases need:
  `semantic_model()`, `diagnostics()`, `cfg_graphs*()`,
  `entity_variants()`, `symbols()`, `call_sites()`.
- Project loaders (`RustProject::load`, `ModuleProject::load`, …)
  optionally accept a session so crate/module trees share parses —
  overlapping projects (e.g. a workspace where two seeds reach the
  same file, or `concepts` evidence + `calls` seeds) stop double-parsing.
- Disk `ContentCache` remains the cross-run layer; the session is the
  intra-run layer. Session hits are free; disk hits skip parse entirely.

**Why this shape.** Serializing `tree_sitter::Tree` is not practical,
so the cacheable unit is *products* (SemanticFile, CFGs, variants,
call graphs) — which is exactly what `ContentCache` already stores.
The session caches the *parsed file* for the duration of one run,
which no disk format can do cheaply.

**Estimated effect.** Collapses ~5–8 parse equivalents to ~1–2 per
run. On ripgrep that should take `corpus run` from ~100s toward the
sum of genuinely distinct work (call-graph resolution + analyses +
store writes), plausibly 3–5×; `analyze` similarly. This is the single
highest-leverage item and it is a prerequisite for making the smaller
caches worthwhile (a cache hit still costs a JSON decode per file per
product).

**Risks.** `ParsedFile` enum touches every frontend's public surface —
keep it in `cli`/`core` as a thin adapter, not a new frontend trait,
to avoid churn. Laziness must be deterministic (first-requester wins;
products are pure functions of content so order doesn't matter).
Memory: holding all parsed files of a large repo at once could be
significant — mitigate with `Arc` + per-language product memoization
and an option to bound the map (parse-on-demand per phase is already
the fallback). Measure peak RSS on the vscode/postgres checkouts
before/after.

### 3.2 Complete and default the disk cache

Independent of §3.1 and valuable on its own for **repeat runs**:

- `dataflow::run_many`/`prepare`: thread `cache_dir` through (the
  plumbing exists — `DataflowOptions.cache_dir`, `graphs_key`,
  `get_graphs`/`put_graphs`); `analyze`'s `run_dataflow` currently
  hardcodes `cache_dir: None` (`cli/src/analyze.rs:361`).
- `corpus::collect_dataflow`: use the shared `ContentCache` (it
  already receives `cache` for entities) instead of `cfg_graphs`
  parsing directly.
- New `variants` artifact kind: per-file `BTreeMap<entity_id, Variant>`
  (+ file-level variant) keyed by `file_content_key`, covering
  `entity_variants` and the `VariantFile` second parse in
  `entities::extract_entities`. For C/Cpp fold the compile-command
  defines fingerprint into the key (same pattern as
  `call_graph_cache_key`).
- `concepts::build_profiles`: switch `semantic_file_for` →
  `semantic_file_and_diagnostics_cached` (one-line class change; the
  cache entry already stores `SemanticFile`).
- `corpus::collect_callgraph` and `concepts::*_call_evidence`: route
  project loads through `calls::cached_call_graph` where seed sets
  coincide; where they differ (evidence uses *all* crate roots vs.
  corpus's ≤8 seeds), still benefit on reruns because keys are
  per-entry-path.
- **Cache location:** today each command takes an explicit `--cache
  <dir>` and `corpus` invents `.strata-corpus-cache` under
  `target/`. Propose a shared default — `<repo>/target/.strata-cache`
  (gitignored, per-repo) with `--cache`/env override — so `analyze`,
  `entities`, `dataflow`, `calls`, `concepts`, `corpus`, `diff`, and
  `findings --base` all hit the same store without user flags.
  Decision-record candidate (§8).
- Extend corpus metrics: record hit/miss per artifact kind
  (`semantic`, `graphs`, `calls`, `variants`), not just `semantic`,
  so regressions are visible in baselines.

**Estimated effect.** Warm `corpus run` should drop entities+dataflow+
concepts-variant costs to near zero; the residual is call-graph
resolution and analyses on cached CFGs. Combined with §3.1, first run
≈ session-shared parses, every rerun ≈ cache lookups + writes.

### 3.3 Call-graph and evidence memoization

Even with shared parses, `frontends/src/callgraph.rs` has algorithmic
hot spots the handoff already flagged:

- `file_functions(file)` recomputes `symbols()` + impl matching every
  call — invoked per file per loop *and* inside `import_glob`,
  `function_entity`, and `entity_variant` per resolution →
  O(edges × files × symbols). Memoize per file once per `call_graph()`.
- `imports.get(path).cloned()` deep-clones the import map per file —
  borrow instead.
- `RustProject::module_of` linear-scans `modules` (path→module) per
  `use` resolution — build a `HashMap<PathBuf, String>` reverse index
  at load.
- `entity_variant`/`function_entity` recompute `file_functions` per
  edge — same memo fixes it.
- `concepts` `*_call_evidence`: `RustProject::load` per `lib.rs`/
  `main.rs` is correct (each crate is a distinct module tree) but
  consider caching `SemanticFile`-level inputs; the project loaders
  themselves should consume §3.1 session artifacts when available.

All are local, test-covered (`frontends` has call-graph tests), and
independently measurable via `strata calls`/`concepts` timings.

### 3.4 Fact-store write path

Post-#320 the store is no longer the bottleneck on ripgrep, but fact
volume grows with repo size × analyses × variants, so cheap wins now
compound later:

- **Single JSON parse per insert.** `insert_with_variant` serializes
  the payload once, then `call_edge_columns`, `function_column`, and
  `index_columns` each `serde_json::from_str` it — 2–3 extra parses
  per fact (~400k parses on the 137k-fact ripgrep store). Extract the
  index columns from the typed `Fact` before serialization (the match
  already destructures every variant) or parse the `Value` once and
  reuse. Verify identical stored columns via the existing fact-store
  tests + an A/B DB diff.
- **Verify `delete_for_source` index usage.** The predicate is
  `producer = ? AND (source = ? OR source LIKE 'prefix/%' ESCAPE '\')`.
  SQLite cannot use an index for `LIKE` unless
  `PRAGMA case_sensitive_like=ON` (paths are case-sensitive anyway —
  enabling it globally is behavior-preserving for path prefixes but
  must be checked against any case-insensitive LIKE uses), or rewrite
  as a range predicate `(source >= ? AND source < ?)`. Run
  `EXPLAIN QUERY PLAN` on a large store; if it scans the producer
  partition per file, rerun cost is O(files × facts) — a real
  "second run" problem on big repos. Fix losslessly with the range
  form.
- **Pragmas.** `journal_mode=WAL`, `synchronous=NORMAL`,
  `cache_size`/`mmap_size` are candidate cheap wins — but
  `synchronous` changes crash-durability semantics, so treat as a
  decision record, not a silent change. WAL is likely safe for a
  derived-facts store; confirm no consumer depends on rollback-journal
  behavior.
- `reaching_definition` payload size: facts embed full reaching sets;
  on large functions this dominates store size and `export_facts`/
  `import_facts`/`eval` costs. Not a correctness issue — consider it
  under §3.7 read paths before changing the payload (payload shape is
  a schema decision).

### 3.5 Read/query paths (future-burden items)

Fact count grows with every new analysis and frontend; interactive
commands currently deserialize whole partitions:

- `findings`/`explain` apply `--function`/`--subject` filters in Rust
  *after* `query_by_type*` loads and deserializes every row of each
  finding type. The `function` column + `idx_function` already exist —
  push the filter into SQL. Same for `facts --function` if it
  post-filters (verify).
- `load_dataflow_evidence` issues 6 ×
  `query_by_type_for_configuration`, each scanning + deserializing a
  whole fact-type partition and parsing variant strings per row. One
  `fact_type IN (...)` query (or a variant-prefiltered SQL pass before
  deserialization) cuts this ~6×.
- `query_by_type_for_configuration` deserializes every row to test
  `variant.allows` — prefilter `variant IS NULL OR variant = ?`-style
  candidates in SQL where the canonical form permits, keeping the
  exact `allows` check in Rust for correctness.
- `dossier`/`clusters`/`explain` call `query_by_type*` per type over
  potentially 100k+ rows; acceptable interactively today, will not be
  on vscode/postgres-scale stores. The `name`/`concept`/`module`/
  `function` columns already support targeted queries — prefer them.
- `strata eval`: per file it opens a fresh `FactStore` (full migration
  run), runs analyses, then `export_facts()` **deserializes every fact**
  to substring-match `contains`. Push `fact_type = ? AND data LIKE
  '%...%'` into SQL (escape `%`/`_`), and consider one store for the
  whole manifest (replace-on-rerun already scopes families per
  producer/source; verify no cross-file contamination before
  switching).

### 3.6 Parallelism

Roadmap 4.1's untouched bullet. Everything CPU-bound is embarrassingly
parallel per file; the only serial resource is the SQLite connection.

- **Shape:** `rayon` `par_iter` over files for parse/lower/analyze;
  per-(file, analysis) parallelism inside `run_many`; call-graph seeds
  in parallel (each builds its own project — with §3.1 they share the
  session artifact map behind a lock or sharded map). Collect results
  into index-ordered vectors, then write facts serially in the
  existing `transact` blocks → byte-identical stores.
- **Determinism contract:** parallelism must not reorder facts, edges,
  or profiles. Everything downstream keys on `BTreeMap`/sorted order
  today; keep it that way — collect by file index, never by
  completion order.
- **New dependency:** `rayon` is the obvious choice (work-stealing,
  `par_iter`, no runtime). Requires a decision record per repo rules
  (new dep + threading model). Alternatives: `std::thread` scoped
  threads with a manual chunking — more code, no new dep; probably not
  worth it given rayon's fit.
- **Memory:** N-way parallel parses multiply peak RSS by ~worker
  count; bound with `rayon::ThreadPoolBuilder` (e.g. `num_cpus`) and
  measure on the largest corpus entries.
- **Expected effect:** near-linear on the parse/lower/analyze
  phases — the dominant cost — i.e. the largest single remaining win
  after §3.1/§3.2, at the cost of the determinism engineering above.

### 3.7 Incremental reruns (the "multiple times" lever)

After §3.2, a warm rerun still pays: scan + cache-key hashing (reads
every source file) + fact delete/insert for every file + analyses on
cached graphs. The next step is skipping unchanged work entirely:

- **Content-digest skip (P4 first slice).** Record a per-file digest
  fact (or fold into `semantic_entity` provenance assumptions —
  schema-visible either way) covering: content bytes hash, language,
  producer/crate version, compile-command defines, and the
  config/variant inputs that affect facts. On rerun, files whose
  digest matches keep their existing facts untouched (no
  delete+rewrite); changed files take the normal replace path.
  Lossless iff the digest covers every input — this needs a careful
  audit per fact family and is the riskiest item here; land it only
  after the caches prove warm-run parity.
  **Landed (tenth batch, dataflow slice):** `analyze
  --with-dataflow` skips unchanged files via the `input_digests`
  fact-store table — see §7's tenth-batch entry for the covered
  input set and measurements. The per-fact-family audit for the
  remaining `analyze` passes is still open.
- **Cheaper intermediate:** even without digest facts, the disk cache
  makes recompute cheap; the residual is fact rewriting. If profiling
  shows rewriting dominates warm runs, digest-skip targets exactly
  that.
- **`tree_key` cost:** `call_graph_cache_key` → `tree_key` reads and
  hashes every loader-relevant file per seed — O(seeds × repo bytes).
  **Landed (sixth batch):** `tree_key` is now a `ContentCache` method
  whose per-file content digests are memoized for the cache's
  lifetime (shared across clones), so overlapping roots read each
  file once per run instead of once per seed. Measured on the
  postgres checkout's C seeds: 1.44M file reads / ~31 GB per run →
  ~10.8k reads / ~230 MB (simulated exact walk). Digest-folded keys
  carry a `tree-digest-v1` scheme marker, so pre-change `calls`-kind
  entries are never reused (file-kind keys unchanged). FNV-1a is
  byte-at-a-time — fine at current sizes, revisit (xxhash/sha) only if
  hashing shows up in stage timings.

### 3.8 Determinism and measurement hygiene

- **Fix `reaching` array order.** `reaching_definition` payloads
  serialize reaching sets in hash order (pre-existing; the only diff
  in last session's A/B). Sort before serialize — small, principled,
  and it makes "byte-identical" claims actually verifiable, which the
  whole lossless program depends on. Audit other `HashMap`/`HashSet` →
  `Vec` serializations the same way (`BTree*` everywhere else already).
- **Stage timings for `analyze`.** `corpus run` reports `stages_ms`;
  `analyze` doesn't. Add the same per-pass timers (entities,
  versions+deps, build-model, dataflow, concepts, callgraph) to its
  result envelope/`--json` — cheap, and it turns every future perf
  claim into a measurement instead of a guess.
- **Second-checkout validation.** Re-run the A/B on `caddy` (Go) and
  `pytest` (Python) — the handoff flags that the 9.6× may not
  generalize; the session/cache design is language-agnostic but the
  project loaders differ per language.
- **Cache hit-rate metrics** per kind (§3.2) so `corpus/baselines`
  deltas catch cache regressions.

## 4. Algorithmic micro-fixes (independent, low risk)

- `stage_evidence` (`cli/src/concepts.rs:968`): for every file it
  iterates all build targets, expanding prerequisites + recipes into a
  search string — O(files × targets × recipe text). Hoist the per-target
  text computation out of the file loop (compute once per target, then
  match all files) — identical output, big win on Makefile/CMake-heavy
  repos.
- `semantic_model()` performs ~5 separate full tree walks
  (`symbols`, `comments`, `imports`, `call_sites`, `diagnostics`). A
  fused single-pass lowering could cut lowering cost meaningfully;
  medium effort, needs care to keep outputs identical. Lower priority
  than sharing parses across phases.
- `entity_variants` → covered by §3.2 `variants` artifact; also note it
  duplicates work `entities`' `VariantFile` pass already does — one
  shared per-file variant product serves both.
- `compile_commands::find_for_file`: bounded ancestor walk probing two
  paths per level per file — fine, but it runs per C/Cpp file in
  `entities`, `entity_variants`, `calls`, and `dataflow` prepare;
  session/dedup or a per-directory memo removes the repetition.
- `versions::detect_versions`/`deps::detect_dependencies`: manifest
  scans are cheap today; keep an eye as build-system coverage grows
  (9 manifest kinds already lowered in `buildmodel::discover`, which
  `analyze` runs *in addition* to concepts' own `load_context` →
  `discover` — dedupe via session context).

## 5. Future-burden analysis (why this order)

The roadmap keeps adding frontends (9 languages today), analyses
(17 in `ANALYSES`, growing), fact families, passes (`analyze` already
composes 6+), corpus flags, and eventually editor/daemon usage (M3).
Every one of those multiplies the per-file parse count and the fact
volume:

- **New frontend** → +1 parse per phase per file of that language
  unless §3.1 exists. The session makes the marginal cost of a new
  frontend ~one parse per run, not ~6.
- **New analysis** → `run_many` already shares parse/CFG; cost is one
  CFG walk + fact writes per file. Fine until fact volume makes §3.5
  read paths and §3.4 write paths matter — hence doing those before
  the analysis catalog grows further.
- **New pass in `analyze`** → today each pass re-scans and re-parses;
  with a session, marginal cost ≈ the pass's own logic. This is also
  the concrete form of M5/P2's "dependency-aware scheduler": the
  session *is* the scheduler's shared-state layer; adding dependency
  ordering/progress later slots in without re-plumbing.
- **Corpus `--with-*` flags** → same multiplication; `corpus run`
  should adopt the session so flag combinations don't multiply parses.
- **Editor/daemon (M3)** → needs exactly this: low-latency partial
  results ⇒ per-file artifacts + invalidation ⇒ §3.1 + §3.7 are the
  foundation, not optional prep.
- **Plugins/`--export`** → `export_entities`/`build_profiles` reuse the
  same profile pipeline; session artifacts make plugin-facing exports
  cheap too.

## 6. Risks and open questions

- **§3.1 memory.** Holding parsed files repo-wide may exceed benefits
  on very large repos; the design must allow per-phase eviction or a
  bounded map. Validate peak RSS on `postgres`/`vscode` checkouts.
- **§3.7 digest correctness.** A missed input (e.g. a `strata.toml`
  knob that changes facts but isn't in the digest) silently serves
  stale facts — the opposite of lossless. Requires per-fact-family
  input audit; likely lands last.
- **`synchronous`/`journal_mode` pragmas** change durability, not
  results — decision record required (§8).
- **Rayon dependency** — decision record; also confirm all frontend
  types used across threads are `Send` (tree-sitter `Tree`/`Node` are
  `Send`; `Node` borrows the tree so products must be extracted before
  crossing threads — the session's product types already are).
- **`entity_variants`/`variants` cache for C/Cpp** must fold
  compile-command defines into the key — easy to get subtly wrong;
  copy `call_graph_cache_key`'s fingerprint approach.
- **Unverified:** whether `delete_for_source`'s LIKE actually misses
  the index on large stores (needs `EXPLAIN QUERY PLAN` on a real DB);
  whether warm-run fact rewriting or cache lookups dominate after
  §3.2; whether the 9.6× analyze speedup holds on non-Rust checkouts.

## 7. Suggested batch sequence

| Batch | Contents | Why first/later |
|---|---|---|
| B1 | §3.8 determinism fix + `analyze` stage timings + second-checkout A/B | cheap, makes all later claims verifiable |
| B2 | §3.2 cache completion (dataflow/corpus/concepts wiring, `variants` kind, shared default dir) | biggest repeat-run win, moderate size |
| B3 | §3.3 callgraph/evidence memoization | local, already flagged, quick |
| B4 | §3.4 store write path (single-parse columns, delete index check, pragma decision) | compounds as facts grow |
| B5 | §3.5 read-path SQL pushdown | future-burden, low risk |
| B6 | §3.1 analysis session | largest refactor; do after caches prove the product set is right |
| B7 | §3.6 parallelism | after session (shares artifacts); needs decision record |
| B8 | §3.7 digest-skip incremental | last; riskiest correctness surface |

B2–B5 can land in any order after B1; B6 should follow B2 so the
session can be validated against warm-cache parity; B7 after B6;
B8 after everything else is measured.

### Landed status (2026-12-13, eleventh batch)

- **B8 digest-skip extension done — entities, concepts, callgraph** —
  the remaining `analyze` passes now skip on warm runs:
  - `entities`: per-file input digests (`entities` scope in
    `input_digests`) skip re-extraction when file content,
    compile-command provenance, project-config provenance, and
    semantic-model cache inputs are unchanged; files in languages
    without a semantic model are excluded from digest inputs (they
    can never produce entity facts — this also lands the recorded
    unsupported-language cache-key skip for this pass).
  - `concepts`: whole-pass input digest (`concepts` scope) over the
    scanned file set+contents, concept definition files, dataflow
    evidence, constants provenance, and `compile_commands.json`
    ancestors; the fact store and its SQLite `-wal`/`-shm`/
    `-journal` sidecars are excluded as pass outputs.
  - `callgraph`: whole-pass input digest (`callgraph.analyze` scope,
    keyed by canonical root) over scanned file fingerprints plus
    per-seed loader-scope files the scan does not cover
    (gitignored/generated sources loaders reach via `mod`
    declarations, package trees, quoted includes), seed list,
    C/C++ compile-command fingerprints, variant, and config
    provenance; `store_call_edges` invalidates the row on every
    store-backed rewrite so `strata calls --db` cannot leave a stale
    skip justification.
  - semantic-model cache keys skip reading files whose language has
    no semantic model (`language_has_semantic_model`).
  - New summary fields `entities_skipped`/`concepts_skipped`/
    `callgraph_skipped` surface the skips in text and `--json`.
- **Verified lossless + measured** — ripgrep `analyze
  --with-dataflow --with-callgraph`: warm total 18.1s → **0.93s**
  (debug build): entities 105 files skipped, concepts whole-pass
  skipped, callgraph 8 seeds skipped, dataflow 1785 file×analysis
  runs skipped; a one-line `build.rs` change invalidated exactly the
  affected passes (per-file entities digest + both whole-pass
  digests) and rebuilt identically. Integration tests cover rerun
  skip + invalidation for all three passes.
- **Still open:** B6 (re-scoped — only if a measured consumer needs
  it). Every `analyze` pass now has digest-skip coverage; remaining
  warm-run cost is the scan + digest hashing itself (~0.5s on
  ripgrep) plus store reads for evidence.

### Landed status (2026-12-13, tenth batch)

- **B8 digest-skip incremental done (dataflow slice)** —
  `analyze --with-dataflow` computes each file's dataflow input
  digest in `par_iter` (`cli::dataflow::file_digest` +
  `DigestContext`) and skips files whose digest matches the new
  `input_digests` fact-store table — no parse, analysis, delete, or
  insert for them. The digest folds every input the compute can
  observe: content bytes, extension (frontend + CFG assumptions),
  compile-command defines and database path (C/C++ graph variants +
  provenance), effective project-config provenance (engine gates +
  assumption strings, via `ProjectConfig::provenance_assumption` —
  path + content fingerprints of project and user-global configs),
  variant, profile, entity-id base, cache dir, the ordered analysis
  set, and the crate version. Digests are recorded only after a
  fully successful per-file emit; every store-backed
  `emit_file_computation` invalidates the row, so `strata
  dataflow`/`eval` rewrites can never leave a stale skip
  justification. The key is `(scope, source)` — no variant column —
  because fact replacement is variant-agnostic; the variant is
  folded into the digest value instead.
- **Verified lossless + measured** — ripgrep `analyze
  --with-dataflow`: warm dataflow stage 30.06s → 0.003s (1785
  file×analysis runs → 1785 skipped, 0 failures); fact-store set
  identical to a fresh cold run (112,666 unique rows excl.
  `id`/`created_at`, 0 diffs); a `strata dataflow --db` rewrite of
  one file invalidated exactly that file's digest (17 runs / 1768
  skipped on the next analyze). Total analyze 45.3s → 18.1s warm —
  `entities` (~11s) and `concepts` (~6.9s) now dominate.
- **Still open:** B6 (re-scoped — only if a measured consumer needs
  it), possible unsupported-language cache-key skip, and extending
  digest-skip to the other `analyze` passes (entities/concepts/
  callgraph/versions/deps) — the dataflow slice was the dominant
  warm-run cost and the riskiest correctness surface called out in
  §6.

### Landed status (2026-12-13, ninth batch)

- **B7 dataflow compute/store split done** — `cli::dataflow` now
  splits into `compute_file`/`compute_prepared` (parse + CFG + all
  analyses → `FileComputation` of rendered output plus
  `(fact, variant)` pairs, no `FactStore`) and
  `emit_file_computation` (serial replace-on-rerun deletes,
  ordered inserts, rendered output). `run_analysis_inner` writes
  through a `FactDestination` (`Collect`/`Sink`); the analyses
  within a file run under `par_iter` with ordered collect, and
  `analyze --with-dataflow` computes files in `par_iter` chunks of
  128 with a serial `transact` emit per file. `strata dataflow`
  and `strata eval` route through the same compute→emit pipeline.
- **Verified lossless** — ripgrep `analyze --with-dataflow` fact
  store identical excluding `created_at` (114,581 rows, 0 diffs);
  pytest 246,674 rows identical except two `use-def-chains` rows
  that differ run-to-run on the baseline binary too (pre-existing
  nondeterminism, not this change); text/`--json`/`--db` outputs on
  fixtures identical. Warm ripgrep dataflow stage 34.55s → 30.19s
  (debug, 6 cores): the serial emit (~72k inserts + ~1.8k scoped
  deletes) is now co-dominant with compute.
- **Still open:** B6 (re-scoped — only if a measured consumer needs
  it), possible unsupported-language cache-key skip, B8
  digest-skip.

### Landed status (2026-12-13, eighth batch)

- **B7 continuation — corpus dataflow metric compute parallel** —
  `cli::corpus::collect_dataflow` now runs `cached_cfg_graphs` + all
  twelve analysis counts per file via `par_iter`
  (`collect_file_dataflow`) and merges per-analysis counts serially in
  scan order. Verified lossless on ripgrep: metrics identical
  excluding runtime/memory (71492 dataflow facts / 3341 graphs); warm
  `corpus run --with-callgraph --with-dataflow --with-concepts` dataflow
  stage 7.66s → 4.37s, total 18.24s → 15.19s.
- **Still open:** the `strata analyze --with-dataflow` fact-store
  compute/store split in `cli::dataflow::run_analysis_inner` (the
  sixteen fact-producing branches still compute+insert serially per
  file), B6 (re-scoped), possible unsupported-language cache-key skip,
  B8 digest-skip.

### Landed status (2026-12-13, seventh batch)

- **B7 continuation — callgraph/concepts stage parallelism done** —
  `rayon` (`par_iter` + ordered `collect`, serial merge/store per the
  [`../decisions/rayon-parallelism.md`](../decisions/rayon-parallelism.md)
  contract) now covers: call-graph seed project loads in
  `cli::analyze::run_callgraph` and `cli::corpus::collect_callgraph`
  (graphs build in parallel; fact writes / metric merges stay serial
  in seed order), concepts per-file profile construction
  (`compute_file_profiles`), and `entity_variants` per-file variant
  extraction (`file_entity_variants`) with serial variant attach/merge.
- **Verified lossless** — ripgrep `corpus run --with-callgraph
  --with-dataflow --with-concepts` metrics identical excluding
  runtime/memory (7966 edges / 71492 dataflow facts / 3251
  classifications / 3767 profiles); `tests/fixtures/c-sample`
  `concepts --export` byte-identical; fmt warm `--with-concepts`
  concepts stage 3.23s → 2.70s. Warm ripgrep corpus was only
  18.75s → 18.26s: dataflow remains the dominant stage and the
  checkout's generated `.strata/facts.db` is a single-file concepts
  outlier (Unknown-language files still get read + content-hashed for
  cache keys before the frontend returns `None`).
- **Still open:** B6 (re-scoped — only if a measured consumer needs
  it), B7 dataflow compute/store split in
  `cli::dataflow::run_analysis_inner`, possible unsupported-language
  cache-key skip for large non-source files, B8 digest-skip.

### Landed status (2026-12-13, sixth batch)

- **§3.7 `tree_key` memoization done** — `ContentCache::tree_key` is
  now an instance method memoizing per-file content digests across
  calls (clones share the memo). Call-graph cache keys
  (`call_graph_cache_key`, `concept_call_graph_cache_key`) take the
  cache and fold digests instead of raw bytes under a
  `tree-digest-v1` marker. A/B on pytest `analyze` was neutral (6.6 MB
  of seed-walk reads — not its bottleneck); the win is on repos with
  many overlapping project roots — postgres C seeds re-read ~31 GB
  per warm run before this change.
- **Still open:** B6 (re-scoped — only if a measured consumer needs
  it), B7 continuation (dataflow compute/store split; concepts/
  callgraph stage parallelism), B8 digest-skip.

### Landed status (2026-12-13, fifth batch)

- **B5 done** — `load_dataflow_evidence` now uses
  `FactStore::query_index_rows_for_types`, a `fact_type IN (...)`
  projection of `fact_type`/`function`/`source`/`variant` that skips
  all `data` payload transfer/deserialization (the loader only ever
  needed those columns).
- **B7 partial** — `rayon` added
  ([`../decisions/rayon-parallelism.md`](../decisions/rayon-parallelism.md));
  `entities::extract_entities` computes per-file products in parallel
  (ordered collect) with serial store writes — analyze `entities`
  stage 26.4s → 15.2s on ripgrep. **Measurement finding:** warm
  `analyze --with-dataflow --with-callgraph` is now dominated by fact
  writes + analysis compute, not parsing (dataflow ~70s, concepts
  ~11s, callgraph ~7s, scans ~0.1s) — the §3.1 `ParsedFile` session's
  marginal value dropped sharply post-cache; **B6 is re-scoped to
  "only if a measured consumer still needs it"** and B7's
  compute/store split in `cli::dataflow::run_analysis_inner` is the
  next high-value batch.
- **B8 not started** — digest-skip incremental.

### Landed status (2026-12-13, fourth batch)

- **B2 remainder done** — shared default cache dir
  `<root>/target/.strata-cache` for `analyze`/`concepts`/`entities`
  with `--cache` override, `--no-cache`/`STRATA_NO_CACHE` opt-out, and
  `STRATA_CACHE_DIR` env override
  ([`../decisions/default-analysis-cache.md`](../decisions/default-analysis-cache.md));
  `ContentCache` records per-kind hit/miss counters surfaced as
  `cache_kinds` in `corpus run` metrics; `strata analyze` reports
  per-pass `stages_ms`.
- **B4 remainder done** — `journal_mode=WAL` + `synchronous=NORMAL`
  applied best-effort in `FactStore::open`
  ([`../decisions/fact-store-pragmas.md`](../decisions/fact-store-pragmas.md)).

### Landed status (2026-12-13, third batch)

- **B1 done** — `reaching_definitions` sorts reaching sets by source
  position; `reaching` array nondeterminism fixed.
- **B2 mostly done** — `variants` artifact kind added; corpus
  dataflow/callgraph/concepts consume the shared corpus cache;
  concepts call evidence + semantic models + entity variants cache
  through `ProjectContext::set_cache`; `strata analyze`/`concepts`
  accept `--cache <dir>` sharing one cache across phases. **Still
  open:** shared *default* cache dir (decision-record candidate) and
  per-kind cache metrics (hits are only counted for the `semantic`
  kind today).
- **B3 done** — callgraph `funcs_map`/imports memoization,
  `module_of` reverse index, `entity_variant` dedup (prior batch)
  plus this batch's per-seed cached project graphs for concepts
  evidence.
- **B4 partially done** — single-parse index columns + parse-free
  fact types landed; `delete_for_source` verified already covered by
  `idx_producer_source`. **Still open:** SQLite pragma decision.
- **B5 partially done** — `--function` pushdown (findings/explain)
  and `eval` `instr` pushdown landed. **Still open:**
  `load_dataflow_evidence` (needs variant-constraint pushdown — not
  expressible in SQL cheaply) and `query_by_type*` projection work.
- **B6 partial** — analyze's dataflow+callgraph passes share one
  plain scan; the full analysis session (§3.1) remains the big
  refactor.
- **B7/B8 not started** — parallelism and digest-skip incremental.

Measured on the ripgrep corpus checkout (`corpus run
--with-callgraph --with-dataflow --with-concepts`, debug build):
~104s → ~39.9s cold-ish / ~5.9s fully warm, with byte-identical
metrics (7966 call edges / 1105 resolved, 71492 dataflow facts,
3250 classifications / 3766 profiles).

## 8. Decision-record candidates

- ~~Shared default cache location~~ — decided:
  [`../decisions/default-analysis-cache.md`](../decisions/default-analysis-cache.md)
  (`<root>/target/.strata-cache` default, `--cache`/`STRATA_CACHE_DIR`
  override, `--no-cache`/`STRATA_NO_CACHE` opt-out).
- `rayon` dependency + parallelism/determinism contract.
- ~~SQLite pragmas~~ — decided:
  [`../decisions/fact-store-pragmas.md`](../decisions/fact-store-pragmas.md)
  (WAL + `synchronous=NORMAL`, best-effort).
- Digest-skip semantics for incremental reruns (what counts as an
  input per fact family).
- Whether `AnalysisSession` lives in `core` (reusable by plugins/tests)
  or `cli` (orchestration-only).

## Evidence basis

- Measurements: `strata corpus run` on `target/corpus-checkouts/ripgrep`
  (this session, warm+cold); prior A/B numbers from
  `docs/reports/handoff-2026-12-13-kickoff-perf-batches.md`.
- Code reading: `cli/src/{analyze,entities,concepts,calls,dataflow,
  corpus,eval,findings,explain}.rs`, `core/src/{fact_store,cache,
  scan,semantic_model,dataflow}.rs`, `frontends/src/{callgraph,
  project,rust/cfg}.rs`.
- Planning context: roadmap §4.1, `mid-term-phase-3-4.md` M4/M5,
  `docs/research/frontend-and-search-substrate-options.md` (storage
  substrate boundaries — no new engine proposed here, consistent with
  P6's "no graph DB/search service without a documented bottleneck").

## Last updated

2026-12-13
