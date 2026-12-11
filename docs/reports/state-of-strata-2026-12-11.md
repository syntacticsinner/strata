# Strata State Report — What Exists and What Comes Next

**Date:** 2026-12-11
**Type:** State assessment / strategic research report (milestone report)
**Status:** Point-in-time snapshot; documentation is the source of truth and will drift

## Context

Strata is a Rust-based software-understanding platform: a read-only analyzer that extracts a canonical semantic model, configuration variants, build-model facts, call graphs, data-flow results, and explainable concept classifications from real repositories, storing everything as provenance-tagged facts. The project has moved very fast — Phase 1 (vertical slice) and the first half of Phase 2 are done, and a large forward-looking planning corpus now exists (`docs/planning/`).

This report answers three questions:

1. **What exists today?** — a verified inventory of implemented capability.
2. **What will exist in the near term?** — the remainder of Phase 2, reconciled against what has already landed.
3. **What will exist in the mid and long term?** — Phases 3–4 and the LT1–LT13 semantic-platform workstreams, plus the exploratory "dreaming" directions.

It also identifies the critical path, decision gates, and where the plan and the codebase currently diverge.

## Scope

- **Included:** everything in the workspace at `main` @ `57e6c14` (2026-12-11): `core/`, `frontends/`, `cli/`, `plugins/`, `corpus/`, `tests/fixtures/`, all of `docs/` (status, roadmap, planning, decisions, research, audits, reports).
- **Excluded:** no code was built or run for this report; test counts and corpus numbers are taken from committed baselines and handoff reports, not re-measured. Dreaming-report claims remain report-cited (the synthesis spot-checked only load-bearing external claims).

## Method

Full read of `docs/project-status.md`, `docs/development/implementation-roadmap.md`, all seven `docs/planning/` documents, `docs/decisions/README.md` + `product-direction.md`, `docs/risks-and-unknowns.md`, `docs/audits/findings-index.md`, `docs/reports/README.md` + the two most recent handoffs, `corpus/manifest.toml`, one corpus baseline (`ripgrep.json`), the workspace module tree, and the CLI dispatch table in `cli/src/main.rs`.

---

# Part 1 — What exists today (verified)

## 1.1 Platform and engineering state

| Area | State |
|---|---|
| Workspace | Cargo workspace, edition 2021, Apache-2.0: `core/` (library), `frontends/` (library), `cli/` (lib + `strata` binary). **819 tests pass** (verified `cargo test --workspace` 2026-12-11: 399 core + 352 frontends + 35 cli lib + 29 cli integration + 4 misc, 0 failures); `cargo check`/`clippy -D warnings` clean |
| CI | GitHub Actions: build, test, clippy `-D warnings`, fmt, conventional-commit PR-title check (protects release-plz), `cargo deny` (advisories/licenses/bans/sources), `cargo machete` |
| Releases | release-plz + `release-plz.yml`, unified `vX.Y.Z` version group, `git_only` mode, weekly `cargo audit`, Dependabot. **No release has been cut yet** |
| Docs discipline | Decision records, audits index, handoff template, planning docs with explicit status labels (Implemented/Planned/Proposed/Research needed/Speculative) |
| Audits | 3 audits on record (scaling/architecture, documentation, self-analysis/dogfooding); findings index: 0 open, 2 in progress (F1 variant coverage, F3 capability checks) |

## 1.2 Language frontends — 8 languages, all Tier 1–3-lite

Every frontend produces the canonical `SemanticFile` (`core::semantic_model`, schema-versioned, namespaced `extensions`, structured `diagnostics`) and, where applicable, a project-level call graph and CFG lowering feeding all shared data-flow analyses.

| Language | Frontend | Extensions | Call graph | CFG/data-flow | Variant derivation |
|---|---|---|---|---|---|
| Rust | `frontends::rust` (+`project`) | `.rs` | Yes (`rust-call-graph`) | Yes | `#[cfg]`/`#![cfg]` incl. `cfg_attr` gates |
| Python | `frontends::python` (+`python_project`) | `.py` | Yes (`python-call-graph`) | Yes | Agnostic by decision (`python-variant-agnostic`) |
| Go | `frontends::go` (+`go_project`) | `.go` | Yes (`go-call-graph`) | Yes | `//go:build`/`// +build` + filename constraints |
| C | `frontends::c` (+`c_project`) | `.c`/`.h` | Yes (`c-call-graph`) | Yes | `#if`/`#ifdef` chains via `c::preproc`, compile-command defines |
| C++ | `frontends::cpp` (+`cpp_project`) | `.cpp`/`.cc`/`.cxx`/`.hpp`/`.hh`/`.hxx` | Yes (`cpp-call-graph`) | Yes (shared `c::cfg` builder) | `c::preproc` + compile-command defines |
| JavaScript | `frontends::js` (+`js_project`) | `.js`/`.jsx`/`.mjs`/`.cjs` | Yes (`js-call-graph`) | Yes (`js::cfg`) | None (no conditional-compilation analog) |
| TypeScript | `frontends::ts` | `.ts`/`.tsx`/`.mts`/`.cts` | Yes (`ts-call-graph`, shared `ModuleProject`) | Yes (shared `js::cfg`) | None |
| Java | `frontends::java` (+`java_project`) | `.java` | Yes (`java-call-graph`) | Yes (`java::cfg`) | None |

Common capabilities across frontends: tree-sitter parsing with error recovery, symbol declarations with ranges and `::`-joined `Symbol::container` scopes + `qualified_name()`, imports/exports, per-function call sites with unresolved-site recording, `SemanticFile::references()` declaration-vs-reference view, parse-error diagnostics, entity identity via `core::entity::EntityKey` (snapshot-local canonical ids with disambiguators).

**Uniformly unmodeled:** type-aware resolution, macros/expansion (Rust macros, C preprocessor expansion), generics/templates semantics, dynamic dispatch precision, cgo, JNI-style edges. Call graphs are syntax-directed; unresolved edges record `call_candidate` same-name hints (never resolutions).

## 1.3 Analysis engines — 13 data-flow analyses

`core::dataflow` provides a shared `FunctionGraph`/CFG IR with `BranchGuard` edge annotations, consumed by all eight CFG lowerings. Analyses, all persisted as typed facts with provenance and variants:

| Analysis | Kind | Notes |
|---|---|---|
| reaching-definitions | forward may | per-block def sets |
| liveness | backward may | block + per-statement live sets |
| dead-stores | derived | stores dead on every path |
| use-def-chains | inversion | def→uses |
| available-variables | forward must | vars defined on every path |
| available-definitions | forward must | def-site counterpart of reaching defs |
| available-expressions | forward must | CSE candidates + per-use-site `expr_uses` (`ExprUseResult`) |
| constant-propagation | forward must | {const, overdefined} lattice over `DefValue` summaries |
| unused-variables | derived | incl. parameters; `_`/`self`/uppercase-pattern exemptions |
| unreachable-blocks | CFG reachability | non-empty blocks only |
| branch-pruning | value-dependent | `dead_branch` facts from constant/interval guard folding |
| interval-analysis | abstract interpretation | integer intervals, widening, per-edge guard strengthening → `interval_bound` |
| taint-analysis | documented subset | unmodeled `DefValue::None` sources → `tainted_use` facts with `call_context` sinks (Rust only) |

Also: interprocedural **constant summaries** (`core::summaries`, context-insensitive fixpoint over call graphs; Rust-populated `CallRecord`s only; `strata summaries`).

## 1.4 Build-model parsers — 8 systems

`core::build`: **Makefile** (subset incl. includes, conditionals, single-`%` patterns, order-only prereqs, target-specific vars), **Cargo.toml** (workspace inheritance, features, patches w/ semver compat, profiles), **CMakeLists.txt** (three-valued `if` eval, cache vars, subdirectory scopes, statically-decidable genexes), **CMakePresets.json**, **meson.build** (Python-like subset, `run_command`/`generator`/`custom_target`), **package.json** (exports/imports conditional maps, workspaces, spec-kind classification, script lifecycle sequences), **compile_commands.json** (entries → defines/includes/standards; feeds variant derivation and `#include` resolution for C/C++), **pom.xml** + **build.gradle[.kts]** (Maven coordinates/deps/profiles, Gradle DSL scanner). Plus **lockfile/toolchain version detection** (`core::deps` — 10 formats incl. go.sum; `core::versions` — 8 ecosystems) and a **language-capability KB** (`core::capabilities` → `language_capability` facts; conservative `Unknown` posture).

**Not yet:** the canonical `BuildProject` layer that all parsers lower into (decision `canonical-build-model` still Proposed; blocks the `strata-build-model/1` payload).

## 1.5 Concepts and semantic diff

- `core::concepts`: executable predicates, match/candidate/rejected verdicts with evidence, built-in `data-transformer` (v3), versioned TOML definition files via `--definitions`, per-concept TOML test suites (`tests/fixtures/concept-suites/`, `strata concepts suites`), `strata concepts --export` → `strata-entities/1` payload, and **human overrides**: top-level `strata confirm <db> <entity> <concept> --verdict V [--note]` writes `concept_override` facts (user-input provenance, `Certainty::Certain`) and `strata overrides <db>` lists them — stored separately from inferred classifications but **not consumed** by classification or query output (no dispute/reconciliation surface yet).
- `core::diff`: semantic snapshots (symbols incl. body fingerprints, build targets, generated artifacts, classifications, project-config fingerprint) → `strata diff` entity-level change reports.
- Entity coverage: file/function/module/class profiles; call-edge evidence from all eight languages' call graphs.

## 1.6 Fact store, queries, and CLI surface

SQLite fact store (`core::fact_store`) with provenance envelope (source/source_kind/producer/producer_version/configuration/variant/assumptions/certainty/revision/derived_from/schema_version), `PRAGMA user_version` migration registry, normalized index columns (caller/callee, function, name, concept, module, ecosystem, diag_kind), scoped invalidation (`delete_for_source[_and_variant]` + replace-on-rerun), lossless `strata export`/`import`, content-addressed caches (CFGs, call graphs, semantic files) salted with format+crate version.

Query surfaces: `strata facts` (structured filters + keyset cursors), `strata callers`/`callees` (paginated), `strata reach` (bounded recursive-CTE traversal, offset cursors), `strata search` (FTS5 bm25 + sanitized fallback, offset cursors), `strata diagnostics`, `strata entities`, `strata versions --capabilities`, `strata passes` (analysis-pass contract registry), `strata summaries`, `strata analyze` (umbrella: entities+versions+deps+concepts into one store, `--with-callgraph`/`--with-dataflow` opt-ins).

**Structured I/O:** every `--json`/`--format json` command emits the `strata-result/1` envelope (`core::result`: schema, request, snapshot identity incl. git revision + config fingerprint, status, limitations, coverage, pagination); failures emit `strata-error/1` on stderr.

**Full command surface (~30):** `scan`, `config`, `build`, `cargo`, `cmake`, `meson`, `maven`, `gradle`, `package`, `compile-commands`, `cmake-presets`, `versions`, `generated`, `symbols`, `entities`, `dataflow`, `calls`, `callers`, `callees`, `reach`, `search`, `facts`, `concepts`, `query`, `diff`, `diagnostics`, `summaries`, `export`, `import`, `passes`, `analyze`, `corpus` (validate/run), `plugin` (list/run), plus `strata.toml` config discovery (project + global + nested).

## 1.7 Plugin runtime — protocol v1

`core::plugin`: out-of-process JSON-stdio plugins (`plugin.toml` manifests, per-command JSON-Schema-subset validation, capability enforcement, timeout + bounded output). `PluginTrust` levels exist (`trusted-local` runs; `sandbox-required`/`remote-untrusted` refused). Payloads: `strata-entities/1`, `strata-facts/1`, `strata-semantic-file/1`, `strata-result/1`. `strata plugin run --db` writes plugin facts with provenance retagging (producer `plugin:<name>`, `source_kind: plugin`, certainty reset to `possible`, `trust:` assumption). Examples: `plugins/echo` (Python), `plugins/classify-report`.

## 1.8 Corpus program — 9 pilot projects, baselines recorded

`core::corpus` + `corpus/manifest.toml` (versioned TOML, pinned SHAs, exclusions, expected capabilities, known limitations). `strata corpus run` clones/checks out, scans, optionally runs call graphs + all data-flow analyses, collects metrics (files, symbols, imports, call sites, graph resolution rates, fact counts by analysis, stage timings, wall time, peak RSS) and persists baselines to `corpus/baselines/`.

Pilots cover every frontend family: **ripgrep** (Rust), **redis 7.2.9** (C), **caddy** (Go), **pytest** (Python), **vscode `src/vs`** (JS/TS), **postgres `src/backend/utils`** (C), **fmt 12.1.0** (C++), **axios** (JS), **gson** (Java). Disabled candidates: fd, httpx, curl. Example baseline (ripgrep): 88 Rust files → 4,385 symbols, 13,829 call sites, 7,966 call edges (1,105 resolved), 70,735 data-flow facts, ~130 s / ~36 MB.

## 1.9 What exists — honest limitations

- **Semantic depth:** syntax-directed resolution only; no type information, macro expansion, trait/interface dispatch, ADL, templates, generics semantics, or cgo/JNI.
- **Variants:** derived for Rust/Go/C/C++; JS/TS/Java/Python agnostic; build-configuration variants (CMake cache, cargo features→cfg) only partially derived (audit F1 in progress).
- **Concepts:** one builtin + file-defined; no relationships/hierarchy or discovery; human overrides are recordable (`strata confirm`/`overrides`) but not consumed by classification or query.
- **CFG identity:** function identity still display-name based in places; variable identity by name; no scoped `VariableId`/`StatementId` yet (contract §6 open).
- **References:** `reference` fact family and `external:` symbol identity are proposed, not implemented.
- **Interprocedural:** constant summaries only, Rust-only call records; no taint CallRecord population for other frontends; no effect/resource analyses.
- **Storage:** SQLite + FTS5 + recursive CTEs; no materialized graph projections, no entity table, no analytics storage.
- **Plugins:** trusted-local only; no persistent/streaming sessions; no WASM.
- **Corpus:** pilot-scale only; no flagship repos (Linux/Firefox/K8s); fmt shows 7,392 C++ parse-error diagnostics (known limitation).
- **No release cut yet; no LSP/UI/service; no scheduler** (in-process pass registry only); invalidation is file/producer-scoped, not dependency-aware.

---

# Part 2 — What will exist: near term (rest of Phase 2)

Phase 2 is organized as workstreams 2A–2H. Reconciliation against the codebase shows most structural contracts have landed; what remains is depth, coverage completion, and the last integration slices.

## 2A — Contract/schema hardening — ~85% landed

| Item | Status |
|---|---|
| A1 entity identity | `EntityKey` canonical snapshot-local ids done; **durable UIDs deferred by design** (product-direction: foundation now, matcher later) |
| A2 provenance/evidence envelope | Implemented in `FactStore::Provenance`; `provenance-evidence-envelope` + `evidence-first` decisions still **Proposed** (promotion pending) |
| A3 fact schema versioning | `FACT_SCHEMA_VERSION`, per-row `schema_version`, `user_version` migration registry done; **per-family payload migration rules + old-version fixtures remain** |
| A4 semantic model versioning/extensions | `SEMANTIC_SCHEMA_VERSION`, `extensions`, `Symbol.container`/`qualified_name()`, `diagnostics` done; references/external symbols partially (candidates only); `reference` fact family proposed-not-built |

**Remaining 2A work:** promote the two Proposed decisions, complete reference/external-symbol facts, finish semantic-model items 7–8 (import-resolution status, source ranges on references/diagnostics), per-family payload migrations.

## 2B — Build-model canonicalization — ~70% landed

All eight parsers exist; lockfile/toolchain versions are facts; compile_commands is first-class. **Remaining:** the `core::build::project` canonical `BuildProject` layer (the single biggest structural gap — it blocks the `strata-build-model/1` payload and gives concepts/UI a unified build view), deeper Cargo profile/patch application, CMake cache cross-directory semantics, npm semver resolution (likely stays out of scope — needs registry), build diagnostics tri-state (modeled/over-approximated/unsupported) rollout.

## 2C — Frontend depth — substantially landed, depth remains

TS + C++ + Java all shipped (the entire recommended order 1–3 is done at Tier 1–3-lite). **Remaining:** type information strategy execution (declared types → compiler-backed producers), C++ tiering decision + optional libclang evaluation, Java build-model depth, long-tail languages deferred until corpus demand.

## 2D — Analysis orchestration — ~60% landed

Pass contract (`core::passes`/`PASSES` registry) done; expr-use recording done; first interprocedural summaries done (Rust-only). **Remaining:** CFG stable ids (`FunctionId`/`VariableId`/`StatementId`), call-target-aware reaching definitions or taint summaries for non-Rust frontends, named analysis profiles (`fast`/`balanced`/`deep` → later `editor`/`cli`/`ci`/`corpus`), dependency-aware scheduler, then the prioritized new analyses: null/optional reasoning → resource/effect summaries → bounded symbolic execution.

## 2E — Storage/query/search — ~75% landed

Migration registry, entity/symbol/import facts, diagnostic facts, FTS5 search, bounded reachability, artifact cache all done. **Remaining:** materialized graph projections (awaiting corpus measurements — explicitly gated), finer invalidation scopes, corpus-scale search benchmarks (tokenizer choice open).

## 2F — Concept maturity — ~50% landed

Entity coverage (module/class), TOML definitions, test suites, `strata.toml` concept paths, classification variants all done. **Remaining:** predicate vocabulary v1 catalog/versioning, concept relationships (subconcept/mutual-exclusion/alternative), human confirmation/override facts, concept discovery, builtin override/disable, file-defined concepts in diff.

## 2G — Plugin/CLI stabilization — ~65% landed

`strata-result/1` + `strata-error/1` envelopes, `--format`, `analyze` umbrella, diagnostics/build-model payload schemas, plugin-fact provenance, pagination (facts/callers/callees/search/reach) all done. **Remaining:** `strata-build-model/1` producer (blocked on 2B), `strata-change-plan/1` (deferred by design), watch/incremental mode, persistent plugin sessions (v2), per-command payload normalization.

## 2H — Corpus — runner done, scale remains

Manifest + runner + 9 baselines done. **Remaining:** disabled candidates (fd/httpx/curl) unpinned, flagship-tier repos deferred to Phase 3+, performance regression tracking automation.

## Near-term critical path (as of today)

1. **`core::build::project` canonical build model** — unblocks `strata-build-model/1`, concept build evidence, and mid-term M1 queries.
2. **Stable CFG/entity ids** — prerequisite for interprocedural depth and LSP-grade references.
3. **Non-Rust taint `CallRecord` + second interprocedural summary** — proves the D4 pattern generalizes.
4. **Per-family fact-schema migrations + reference/external-symbol facts** — closes 2A.
5. **Concept vocabulary v1 + relationships** — makes the concept system maintainable.
6. **Corpus expansion toward flagship scale + benchmark automation** — the evidence base for every Phase 3 gate.
7. **Decision promotions:** `evidence-first`, `provenance-evidence-envelope`, `canonical-build-model`, `next-frontend-depth`, `corpus-manifest`, `plugin-payload-catalog`, `analysis-orchestration`, `diagnostics-model`, `storage-normalization` are all still Proposed despite their features largely existing — a documentation/decision debt worth clearing.

---

# Part 3 — What will exist: mid term (Phases 3–4)

Per `mid-term-phase-3-4.md`, eight workstreams M1–M8. Preconditions (the Phase 2 gates above) are partially met — structured output exists, diagnostics exist, corpus pilots exist; entity-identity stability and per-family migrations are the soft spots.

| WS | Content | Entry gate |
|---|---|---|
| **M1 Query/service contracts** | Versioned result envelopes for entity lookup, graph traversal, fact queries, diagnostics, diffs, build/variant summaries, run status; bounded deterministic query model; CLI-as-renderer; in-process query library (no daemon yet) | Mostly unblocked — `strata-result/1` is the seed |
| **M2 LSP/editor** | `strata-lsp`: mandatory lifecycle + doc sync, documentSymbol/workspace-symbol/definition/references/hover/diagnostics projections, custom `strata/*` requests (explain, concepts, variants, graph, diff, coverage), incremental invalidation, coexistence with rust-analyzer/clangd/tsserver/gopls/JDTLS | Gate A: query API + diagnostics + stable identity + one medium corpus baseline |
| **M3 Graph explorer/UI** | UI projections (evidence-first nodes/edges, variant filters, uncertainty overlays, diff views, coverage dashboards); local graph explorer before any web UI; web UI only if explorer proves value | Gate B: versioned projections + measured query budgets |
| **M4 Corpus/benchmarks** | Manifest format (done), pilot corpus (done at small scale), metrics (done), **regression baselines + flagship projects + latency/memory budgets** | Continuous |
| **M5 Performance/incremental** | Analysis profiles (`editor`/`cli`/`ci`/`corpus`/`deep`), dependency-aware scheduler, extended caching, scoped invalidation (keystroke→repo), profiling-driven optimization, storage-substrate decisions by measurement | After M4 baselines |
| **M6 Reliability/resources** | Robustness vs malformed/hostile input, resource limits (parse size, query bounds, plugin runtime, workers), failure model with partial results, checkpoint/resume for long runs | Continuous; required before service mode |
| **M7 Security hardening** | Trust taxonomy enforcement, plugin payload validation/provenance, **WASM/WASmtime sandbox spike**, opt-in isolated build execution (network-denied, auditable), security audit + malicious-fixture tests | Gate C before any untrusted plugin/build execution |
| **M8 Release/versioning** | Schema/version policies for all public contracts, supported-interface list (CLI, export format, plugin protocol, query API, LSP, corpus manifest), release artifacts, user docs | Before external consumers depend on Strata |

**Recommended Phase 3 sequence** (from the plan): query contracts → corpus pilots → LSP lifecycle → custom LSP requests → graph explorer → performance/scheduler → reliability → plugin trust + WASM spike → release policy → web UI last.

**Mid-term product shape:** `strata-lsp` as a project-aware *semantic* server complementing (not replacing) language servers; Strata-owned capabilities = cross-language entities, concepts+evidence, variants, provenance, bounded graph/diff queries, coverage/diagnostics. Delegated = completions, signatures, formatting, rename, language-native diagnostics.

---

# Part 4 — What will exist: long term (post-Phase 4)

`long-term-vision.md` defines LT1–LT13. Global preconditions: stable Phase 2 contracts, Phase 3 query surfaces, Phase 4 corpus/perf/reliability/security baselines, versioning policies, explicit trust boundaries.

| Track | Direction | Status | First spike |
|---|---|---|---|
| LT1 | Compiler-backed semantic producers (tiered: syntax baseline + optional Go `go/types`, C/C++ libclang, Rust rustdoc JSON, TS Compiler API, Python Pyright, JVM adapters) | Research needed | Go or C/C++ compile-DB extraction → resolved refs/types as facts |
| LT2 | Effect/resource, workflow, boundary, ecosystem representations | Proposed | One resource class in one language (e.g., Go channels); one generated-code workflow end-to-end |
| LT3 | Declarative rules / custom analysis (Datalog-like vs SQL/CTE vs DSL vs plugin hybrid) | Research needed | One bounded recursive query, then one analysis-as-data |
| LT4 | Deeper reasoning portfolio: interprocedural summaries → abstract interpretation → bounded symbolic execution → model checking → high-assurance | Proposed | Taint/unreachable diagnostics (done); next: bounded summaries, then AI domains |
| LT5 | Cross-language workflow/boundary intelligence (schema→code→service chains) | Proposed | One generated-code workflow with provenance + change impact |
| LT6 | Longitudinal intelligence: entity matching (`entity_match`/`entity_uid` confidence-scored facts), revision chains, drift, bitemporal metadata | Research needed | Extend `strata diff` to revision chains; track rename+signature change |
| LT7 | Optional runtime/dynamic evidence (traces, coverage, sanitizers) as a separate evidence class | Deferred/speculative | One privacy-safe user-supplied trace vs static predictions |
| LT8 | Ecosystem models: layered dependency facts (declared/resolved/PURL/usage), SBOM/advisory adapters (CycloneDX/SPDX/OSV as evidence, not verdicts) | Proposed | One package family: declared-vs-resolved + PURL mapping |
| LT9 | Product surfaces & agent-facing interfaces: CLI/LSP/UI/query API/plugin APIs; MCP as optional transport; agent tools (`explain_entity`, `entity_impact`, `coverage_report`, `semantic_diff`, `change_plan`…) | Proposed | Bounded `explain_entity`/`entity_impact` JSON + optional MCP wrapper |
| LT10 | Assurance/formal methods (contracts, bounded model checking, external verifiers ingested as facts) | Deferred/speculative | One tiny component + one external verifier |
| LT11 | Interoperability: SCIP export/import, Glean-inspired predicates, Kythe vocabulary — adapters, never canonical | Proposed | Map one fixture to SCIP doc; import one small SCIP index |
| LT12 | Trust/sandboxing evolution: WASM plugins → isolated build execution → deferred remote-untrusted | Proposed (builds on M7) | One WASM plugin behind existing payload contracts |
| LT13 | Storage at scale: measured progression SQLite→FTS5→materialized projections→content-addressed snapshots→columnar analytics; bitemporal history storage | Proposed | Benchmark FTS5+CTE vs corpus pilots; add one projection only if measured |

### The dreaming overlay (50 cataloged directions)

The eight 2026-12-09 dreaming reports produced a catalog of ~50 directions (D/E/G/I/L/N/P/S IDs) grouped into seven clusters: epistemic honesty, agent-facing decision support, change safety, longitudinal/ecological memory, boundary/ecosystem/compliance, translation/heritage, latent/behavioral needs. **None are committed.** The synthesis's posture: promote only via bounded probe + decision record; cheapest probes reuse planned contracts (coverage reports, freshness terrain, self-health, spec-drift, test-rot audits, provenance capture). Strategic questions it leaves open — now partially answered by `product-direction.md` (wedge order, read-only-now, temporal-identity posture, surface order) — still open: agent memory vs retrieval, honesty-as-product framing, latent-needs validation method.

---

# Part 5 — Critical path, gates, and divergence analysis

## The dependency spine

```
Stable contracts (mostly landed)
  → canonical BuildProject + stable CFG/entity ids        [2B, 2D — near-term blockers]
  → scheduler + profiles + finer invalidation             [2D/2E — mid-term M5 enabler]
  → structured query library (M1)                          [mid-term entry]
  → LSP + graph explorer (M2/M3)                            [Phase 3]
  → corpus at flagship scale + perf budgets (M4/M5)         [continuous, gating]
  → trust tiers + WASM sandbox (M7/LT12)                    [before any untrusted code]
  → LT1 compiler producers / LT6 entity matcher / LT9 agent surfaces / LT13 storage
```

## Decision gates status

- **Phase 2 Gate 1 (before next frontend):** entity identity ✅, semantic versioning ✅, provenance versioning ✅, variant rules ✅ — *largely passed retroactively*; next-frontend decision recorded (`next-frontend-depth`).
- **Phase 2 Gates 2–4:** partially passed — migration framework ✅, search strategy ✅ (FTS5); entity/symbol facts ✅; cache contract ✅. Interprocedural contract exists but thin; performance budget not yet measured at scale.
- **Phase 3 Gate A (before LSP):** query API ⚠️ (envelope exists, query library not extracted), diagnostics ✅, entity identity ⚠️ (snapshot-local only — acceptable for navigation, limits cross-revision features), corpus baseline ⚠️ (pilots yes, medium projects partial).
- **Phase 3 Gate B (before UI):** projections ❌, evidence display contract ❌, variant filters ❌ (data exists, UX contract doesn't), perf budgets ❌.
- **Phase 3 Gate C (before untrusted plugins):** trust taxonomy ✅ (enforced in code), payload validation ✅, **WASM spike ❌**, resource limits ⚠️ (plugin timeout yes, broader limits no), security tests ❌.
- **Long-term gates:** all open by design — each LT track lists its own prerequisites.

## Plan-vs-code divergence (what the docs understate)

The planning docs (last substantively updated 2026-12-08/09) lag the codebase (through 2026-12-11/12):

- **Java shipped** — `next-frontend-depth` proposed it third; it landed same-day as C++/TS. Planning docs still describe "Rust, Python, Go, C, JavaScript" as the frontend set in places (integration-contracts §5, long-term-vision LT1 candidate order).
- **`strata analyze`, `strata diagnostics`, full pagination, `language_capability` facts, corpus runner with 9 baselines** all landed after the planning docs' "current state" sections were written.
- **Nine Proposed decision records** describe contracts whose implementations largely exist — the main documentation debt is *promotion*, not design.
- Conversely, docs are honest about the big gaps: canonical build model, scheduler, LSP/UI, sandboxing, flagship corpus.

## Top risks to the plan (from `risks-and-unknowns.md` + this assessment)

1. **Scope creep** (High/High): 8 languages × 14 analyses × 8 build systems in ~5 days of commits; breadth is already extreme. Mitigation exists (vertical-slice-first principle) but Phase 3 wants *more* surfaces.
2. **Performance unknowns** (Medium/High): only pilot-scale measurements exist; ripgrep callgraph alone took ~122 s. Editor-latency budgets are unproven.
3. **Maintainability** (Medium/High): 8 tree-sitter frontends + per-language CFG lowerings is a large surface; the shared-builder approach (C/C++, JS/TS) helps but each new language still costs a frontend + project resolver + CFG lowering + fixtures.
4. **False assurance** (dreaming-synthesis risk): coverage/uncertainty labels exist in facts but aren't yet surfaced as product guarantees.
5. **Plugin security drift**: v1 is trusted-local; nothing yet prevents someone treating it as a boundary.
6. **Corpus neglect → Phase 3 gate risk**: Gate A wants a medium-project baseline with measured query latency; current baselines measure batch throughput, not interactive latency.

---

# Part 6 — Recommendations

Ordered by leverage on the critical path:

1. **Close Phase 2 structurally before Phase 3 surfaces.** The single highest-leverage near-term item is `core::build::project` — it unblocks the last payload schema, unifies concept build evidence, and gives M1 a canonical build query. Pair it with stable CFG ids (`FunctionId`/`VariableId`) since both are cheap-now/expensive-later migrations.
2. **Promote or explicitly defer the nine Proposed decision records.** Their features shipped; leaving them Proposed creates ambiguity about what is contract vs. experiment. This is a half-day documentation task with outsized coordination value.
3. **Extract the in-process query library (M1/Q1–Q4) as the real Phase 3 entry point** — not LSP first. The `strata-result/1` envelope is already the seed; formalizing bounded query requests + pagination + limitations is the unblock for LSP, UI, plugins, and agent surfaces simultaneously.
4. **Measure interactive latency on corpus pilots before any UI/LSP work.** Current baselines measure batch runs. Add query-latency metrics (facts/search/reach/concepts over the nine checkouts) — this is the cheapest way to derisk Gate A/B and M5.
5. **Do the WASM sandbox spike early** if any plugin ecosystem is envisioned; it's the long pole on the trust track and independent of everything else.
6. **Deepen before widening.** The next language should wait for corpus evidence (per `next-frontend-depth` and master-plan principle 6); Kotlin/Swift/C# have no demand signal yet. Better investments: non-Rust `CallRecord` population (generalizes taint + summaries), reference/external-symbol facts, concept relationships.
7. **For long-term directions, run the synthesis's cheapest probes** — coverage/producer-agreement reports, freshness terrain, self-health, spec-drift, test-rot audit — all reuse planned contracts and directly strengthen the epistemic-honesty differentiator that every dreaming run converged on.
8. **Cut the first release soon.** release-plz is wired but no `vX.Y.Z` exists; a tagged release forces the schema/version policy (M8/V1) to become real and gives corpus baselines a stable comparison point.

## What this report does not claim

- No benchmarks were re-run; corpus numbers are from committed baselines dated 2026-12-10/11.
- Dreaming directions are exploratory; nothing in Part 4 is a commitment.
- Build/test status **was** verified: `cargo check --workspace --all-targets`, `cargo test --workspace` (819 passed, 0 failed), and `cargo clippy --workspace --all-targets -- -D warnings` all clean on 2026-12-11. CLI smoke tests covered `analyze`, `concepts`/`suites`/`confirm`/`overrides`, `query`, `diff`, `symbols` (incl. C++/Java), `dataflow` (Java), `calls`/`callers`/`callees`/`reach`, `search`, `diagnostics`, `facts`, `versions --capabilities`, `deps`, `corpus` validate, `plugin list`/`run`. Corpus `run` was not executed (clones external repos).

## Evidence

- `docs/project-status.md` (2026-12-11), `docs/development/implementation-roadmap.md` (2026-12-11)
- `docs/planning/{master-plan,near-term-phase-2,mid-term-phase-3-4,long-term-vision,research-backlog,integration-contracts,project-dreaming-synthesis}.md`
- `docs/decisions/README.md`, `docs/decisions/product-direction.md`
- `docs/risks-and-unknowns.md`, `docs/audits/findings-index.md`
- `docs/reports/handoff-2026-12-12-strata-capabilities-corpus-pagination.md`, `docs/reports/README.md`
- `corpus/manifest.toml`, `corpus/baselines/ripgrep.json`
- Workspace inspection: `core/src`, `frontends/src`, `cli/src`, `cli/src/main.rs` dispatch table, `plugins/`
- Git log through `57e6c14` (2026-12-11)

---

# Part 7 — Verification audit (added 2026-12-11)

A follow-up pass that checked the codebase itself for mistakes and forgot-items, cross-checked planning docs for staleness, and reevaluated the roadmap against the verified state. All findings below were confirmed by reading code and/or running the CLI against `tests/fixtures/vertical-slice` into a temp fact DB.

## 7.1 Code findings (bugs / inconsistencies / forgotten items)

### F1 — `call_edge` facts embed absolute paths; all other entity facts are repo-relative — **confirmed breakage of call-graph joins**

`strata calls --out <db>` stores `call_edge` facts whose `caller`/`callee` entity ids are built from `frontends::callgraph::CallEdge` source paths, which are **absolute** (`function:/home/user2/.../src/lib.rs::f`), because `strata calls` has no repo-root context to relativize against. Meanwhile `entities`, `concepts`, `diff`, `symbols`, and `search` all emit `EntityKey`-canonical **repo-relative** ids (`function:app/src/lib.rs::transform_record` — verified in `core::entity`, `cli/src/entities.rs`, `cli/src/diff.rs`).

Consequences verified on the fixture:

- `strata callers <db> <relative-id>` → "no resolved callers"; `strata callers <db> <absolute-id>` → also nothing resolved (edge endpoints can't be matched back to `symbol`/`concept_classification` facts).
- `strata reach` from a call-graph seed produces no resolved path.
- `strata calls` print output itself mixes absolute caller ids with relative position paths in one edge — visibly inconsistent.
- Fact DBs are non-portable: call-edge ids embed the machine's absolute checkout path.

This is the most consequential finding: it undermines the Phase-2 claim that the call graph + entity identity are "done" (2A/A1), and it silently breaks every cross-producer join (`callers`/`callees`/`reach`/future LSP symbol resolution/corpus call-graph comparability). `entity-identity.md` specifies snapshot-local keys with `path` — the intent is clearly repo-relative; `calls` is the outlier.

### F2 — `strata analyze` ignores `[analysis] enabled` engine gates

`strata analyze` runs `entities` + `concepts` + `versions --capabilities` + `deps` unconditionally; it never consults the `KNOWN_ENGINES` whitelist that gates the individual commands (`cli/src/analyze.rs` vs `engine_disabled` checks in `main.rs`). A `strata.toml` with `enabled = ["versions"]` still gets entities+concepts+deps written by `analyze`. Either intentional (analyze = "run everything") or a missed gate — undocumented either way.

### F3 — `deps` has no engine family; gated under `versions`

`KNOWN_ENGINES` = `versions`, `dataflow[.<name>]`, `callgraph`, `concepts`, `entities`, `diff`, `build-model`. `strata deps` checks `engine_disabled("versions")`, so a user cannot enable deps without versions nor disable deps alone. Minor, but inconsistent with the one-engine-per-producer model.

### F4 — Concept overrides are write-only

`strata confirm` stores `concept_override` facts (`human-confirmation` producer, `Certainty::Certain`, `SourceKind::UserInput`) and `strata overrides` lists them — but `strata concepts` classification output and `strata query` do not consult them (verified: confirmed `reject` on a matched entity still shows `match` verdicts from inferred classifications). No dispute/reconciliation surface exists yet, so the override loop is incomplete. This makes near-term item F5/2F "human confirmation/override" **partially landed** — storage yes, consumption no.

### F5 — Capabilities KB coverage gap

`strata versions --capabilities` resolves editions only for `rust`, `python`, `go`, `cmake`, `node` (`core::versions::capabilities`/`kb`). C, C++, JS, TS, and Java return `LanguageCapability::Unknown` for everything — conservative but thin; the corpus baselines record `unknown` capability rows for 5 of 8 frontends.

### F6 — `.strata/` not gitignored; explicit `--db` parent dirs not created

`strata analyze` writes `<dir>/.strata/facts.db`; nothing in the repo's own `.gitignore` or docs warns that `.strata/` is a generated artifact (check `git status` after running analyze — it shows as untracked). Also `analyze --db /path/in/missing/dir/facts.db` fails if parents don't exist, while the default `.strata/` path works (it creates parents). Minor UX inconsistency.

### F7 — CLI usage text is stale in several spots

`strata --help`/per-command usage: `symbols` extension list omits newer languages; `dataflow` usage describes a subset; `calls`/`entities` usage notes misplaced (e.g., the `--export` note on `entities` describes payload output that lives elsewhere); several subcommand descriptions predate `analyze`/`diagnostics`/pagination. Cosmetic but confusing — the usage text is the de-facto CLI contract.

## 7.2 Docs-vs-code inconsistencies (confirmed)

| Doc claim | Reality |
|---|---|
| `integration-contracts.md`: "six frontends"/"all six languages" (lines ~130, 224, 270, 502) | **8** frontends (Rust, Python, Go, C, C++, JS, TS, Java) |
| `near-term-phase-2.md`: "eight pilot projects" | Corpus manifest has **12 entries, 9 enabled** (ripgrep, redis, caddy, pytest, postgres, fmt, axios, gson, vscode) + 3 candidates (fd, httpx, curl) |
| CFG docs: "eight analyses" | `core::dataflow::ANALYSES` has **13** (adds available-expressions, dead-branches, interval-analysis, taint-analysis beyond the original 9) |
| `repository-map.md` maturity line: "eight data-flow analyses" | 13 |
| `entity-identity.md`: "current five languages" | 8 frontends (doc is dated 2026-12-06, predates C++/TS/Java — acceptable as historical, but the "current" wording now misleads) |
| `project-status.md`: concept system "no human confirmation/override"; near-term 2F lists it as missing | `strata confirm`/`overrides` exist (see F4 — stored, not consumed) |
| `storage-and-query.md` "Current implementation (partial)" paragraph | Says FactStore lacks "search index" — FTS5 `search_fts` + `strata search` now exist; also doesn't mention `reach`, pagination, migrations |
| `project-status.md` `[analysis] enabled` engine list | Omits `entities` (present in `KNOWN_ENGINES`) |
| `SUPPORTED_PAYLOADS` in `plugin.rs` | `strata-entities/1`, `strata-facts/1`, `strata-semantic-file/1`, `strata-result/1` only — `strata-diagnostics/1` and build-model payload types defined in decision docs are **not** in the plugin contract |

## 7.3 Things verified working (no issues found)

- `cargo check`/`clippy -D warnings`/`test` — all clean (819 tests).
- `strata analyze` E2E on vertical-slice: writes `.strata/facts.db`, 14 classifications, 6 language-capability rows.
- `strata query`, `diff` (4 added / 5 modified on the r2 fixture), `search`, `diagnostics`, `facts`, `versions --capabilities`, `deps`, `concepts suites`, `plugin list`/`run` (echo plugin round-trip), `corpus validate` — all behave sanely.
- `strata callers/callees/reach` return structured "no resolved callers" output rather than crashing — the failure is silent emptiness, not an error (see F1).

## 7.4 Roadmap reevaluation

The verified state changes the priority order modestly. The near-term Phase-2 list is ~70–85% structurally complete; what remains is mostly **depth and contract correctness**, not new subsystems. Recommended adjustments:

1. **New top near-term item — entity-id normalization for call edges (F1).** Fix `strata calls`/`analyze --with-callgraph` to emit repo-relative `EntityKey` ids (relativize against the project root the loader already knows, or thread a `--root`), then add a regression test asserting `call_edge` endpoints join against `symbol` facts. This is load-bearing for 2A/A1 completion, `callers`/`callees`/`reach`, corpus call-graph comparability, and every future consumer (LSP, agents). Arguably should land **before** the canonical `BuildProject` work, since both touch path handling.
2. **Small correctness batch:** `analyze` engine gating (F2), `deps` engine family (F3), `.strata/` gitignore + `--db` parent creation (F6), usage-text sweep (F7). Cheap; do together.
3. **Close the override loop (F4)** or explicitly descope it — storing human verdicts that nothing reads is a half-feature; either wire overrides into classification/query as an override layer, or mark the consumption side as the actual 2F deliverable.
4. **Capabilities KB (F5)** — extend to C/C++/JS/TS/Java or document the conservative-unknown contract; cheap, improves baseline signal.
5. **Docs sweep** — update the stale counts (8 frontends, 13 analyses, 9 enabled pilots) in `integration-contracts.md`, `near-term-phase-2.md`, `repository-map.md`, CFG docs, and refresh the `storage-and-query.md` "Current implementation" paragraph. Low effort, high confusion-reduction.
6. **Unchanged spine:** canonical `BuildProject` → stable CFG/entity IDs → query library (M1) → LSP/UI remains the critical path; WASM sandbox spike still gates any plugin ecosystem.
7. **Add to corpus program:** record query latency (`callers`/`reach`/`query`) in baselines — needed before any UI/LSP latency claims (risk R2).

Net: the direction is sound; the audit found one **real functional bug** (F1), several half-landed features (F2/F3/F4), and doc drift — none of which change the Phase-3+ trajectory, but F1 should jump the queue because it silently corrupts the fact-store contract everything else builds on.

## Evidence (audit additions)

- `cli/src/calls.rs` (`store_call_edges` ~L324), `frontends/src/callgraph.rs` (CallEdge source paths), `core/src/entity.rs` (EntityKey canonical form), `cli/src/{entities,diff,main,analyze,versions}.rs`, `core/src/{fact_store,dataflow,concepts,versions,plugin}.rs`, `cli/src/plugin.rs` (`SUPPORTED_PAYLOADS` ~L356)
- Runtime verification: `tests/fixtures/vertical-slice` + `/tmp/strata-test/facts.db`; `cargo test --workspace` = 819 pass / 0 fail; `cargo clippy --workspace --all-targets -- -D warnings` clean
- `corpus/manifest.toml` (12 entries / 9 enabled), `docs/decisions/entity-identity.md`

## Last updated

2026-12-11 (Parts 1–6); 2026-12-11 (Part 7 appended same day)
