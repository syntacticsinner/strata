# Handoff — Roadmap 4.1 digest-skip completion (entities/concepts/callgraph) + batch audit (2026-12-13)

## Task Summary

**What was the task?**
Autonomous `work` session at `night` effort: continue the roadmap 4.1 performance program beyond the landed B8 dataflow digest-skip, per `docs/development/agent-session-types.md` + `agent-kickoff-prompt.md`.

**What did you accomplish?**
Completed the digest-skip extension to every remaining `analyze` pass on branch `perf/digest-skip-entities` (PR #334, three commits):

- `entities`: per-file input digests skip re-extraction on warm runs; unsupported-language files excluded from digest inputs (also lands the recorded unsupported-language cache-key skip for this pass).
- `concepts`: whole-pass input digest over scanned file fingerprints + definition files + dataflow evidence + constants provenance + compile_commands ancestors; fact store and SQLite `-wal`/`-shm`/`-journal` sidecars excluded as pass outputs.
- `callgraph`: whole-pass input digest (`callgraph.analyze` scope, canonical-root key) over scanned fingerprints + non-scanned loader-scope files + seeds + C/C++ compile-command fingerprints + variant/config provenance.
- `semantic_file_and_diagnostics_cached_hit` skips reading files in languages without a semantic model.
- New `entities_skipped`/`concepts_skipped`/`callgraph_skipped` summary fields in text + `--json`.
- Ran the cadence-required change-level audit (`docs/audits/2026-12-13-digest-skip-batch-audit.md`): two findings (AUDIT-PERF-001 concepts digest missing non-scanned loader files; AUDIT-PERF-002 callgraph invalidation keyed too narrowly) — both fixed same-day (`pass_input_digest` whole-root non-scanned fingerprints; `FactStore::clear_input_digests` scope-wide clear in `store_call_edges_inner`).

Measured: warm ripgrep `analyze --with-dataflow --with-callgraph` **18.1s → 0.93s** (debug build) with all passes reporting skipped; a `build.rs` content change invalidated exactly the affected passes.

**Status:**
- [x] Complete — PR #334 open with all commits; CI re-running at handoff time

### What You Inspected

**Files examined:**
- `cli/src/{entities,concepts,calls,analyze,main}.rs` — digest machinery, pass wiring, output surfaces
- `cli/src/corpus.rs` — `callgraph_seeds` selection/dedup logic
- `core/src/{fact_store,cache,scan}.rs` — `input_digests` API, `tree_key`/`SKIP_DIRS`/`collect_files`, scanner file-set semantics
- `frontends/src/{project,python_project,go_project}.rs` — loader read sets (raw filesystem walks, `mod` following)
- `docs/planning/performance-and-efficiency.md`, `docs/development/implementation-roadmap.md` — batch plan + status conventions
- `docs/development/{agent-session-types,agent-kickoff-prompt,agent-cadence,handoff-template}.md` — session protocol

**Documentation read:**
- `docs/audits/{audit-scales,audit-template,finding-format,findings-index}.md` — audit program
- `.github/PULL_REQUEST_TEMPLATE.md`, `AGENTS.md` — PR/commit conventions

**Areas investigated:**
- Digest input coverage vs loader read sets (the audit's core question)
- Store-backed rewrite → digest invalidation paths for every pass
- SQLite WAL sidecar churn inside the scanned root (found + fixed during development)

### What You Changed

**Files created:**
- `docs/audits/2026-12-13-digest-skip-batch-audit.md` — change-level audit report
- `docs/reports/handoff-2026-12-13-perf-digest-skip-all-passes.md` — this handoff

**Files modified:**
- `cli/src/entities.rs` — `EntitiesDigestContext`/`file_digest`/skip logic, `language_has_semantic_model` use
- `cli/src/concepts.rs` — `pass_input_digest` + `pass_exclusion_sets`/`scanned_file_fps` helpers + non-scanned file fingerprints, `DIGEST_SCOPE` invalidation, semantic-model cache language gate
- `cli/src/calls.rs` — `ANALYZE_DIGEST_SCOPE`, `analyze_pass_input_digest`, `collect_loader_files`, scope-wide invalidation in `store_call_edges_inner`, `call_graph_key_scope`/`compile_commands_fingerprint` → `pub(crate)`
- `cli/src/analyze.rs` — `AnalyzeSummary` skip fields, digest-skip wiring for entities/concepts/callgraph
- `cli/src/main.rs` — JSON + text output for the three skip counters
- `core/src/cache.rs` — `SKIP_DIRS` → `pub`
- `core/src/fact_store.rs` — `clear_input_digests(scope)`
- `cli/tests/integration.rs` — `analyze_{entities,concepts,callgraph}_digest_skip_rerun` tests
- `docs/planning/performance-and-efficiency.md`, `docs/development/implementation-roadmap.md` — eleventh-batch landed status
- `docs/audits/findings-index.md` — AUDIT-PERF-001/002 rows + history

**Dependencies added:** none (`rayon` was already a dependency)

### Resume State

**Current position:**
- Active task/increment: none — roadmap 4.1 perf program is complete through the eleventh batch
- Exact next action: select the next roadmap batch — remaining §4 rows are **4.2 Real-project corpus**, **4.3 Reliability improvements**, **4.4 Security hardening** (`docs/development/implementation-roadmap.md` §4.2–4.4); 4.1's only open item is B6 (analysis session), re-scoped to "only if a measured consumer needs it" — warm analyze is ~0.9s so no consumer currently does
- Todo/done state: Round 1 (entities+concepts+unsupported-lang) and Round 2 (callgraph) complete; cadence audit done; docs updated; PR #334 awaiting CI/merge

**Durable state already written:**
- [x] Roadmap/status docs updated through the eleventh 4.1 batch
- [x] Session notes/handoff updated (this file)
- [x] Deferrals/blockers recorded (audit findings resolved same-day; B6 re-scope noted in perf plan)

**Compression safety:**
- [x] Current task is checkpointed at a verifiable boundary (all work committed + pushed)
- [x] No in-progress task is expected to span context compression
- [x] Next agent should reread `docs/planning/performance-and-efficiency.md` §"Landed status" and `docs/development/implementation-roadmap.md` §4 before continuing

### What Remains

**Unfinished work:**
- [ ] Roadmap 4.2 (real-project corpus), 4.3 (reliability), 4.4 (security hardening) — untouched this session; each is a multi-item scope for fresh rounds
- [ ] PR #334 CI completion + merge (title/body updated to cover all three passes; three commits: `3794f2f`, `7aa0ebb`, `f099fac`)

**Known issues:**
- Documented digest residual (shared with `tree_key`): loader reads *outside* the scan root (`#[path]` escapes, manifests above root, cargo registry sources) are not digest-covered — recorded in `analyze_pass_input_digest`/`pass_input_digest` doc comments and the audit
- Digest computation re-reads every scanned file each run (~0.5s on ripgrep) — possible future persisted-digest optimization, low priority

**Technical debt:**
- `strata concepts`/`entities --db` ↔ `analyze` mixed-command invalidation lacks a dedicated regression test (audit short-term recommendation)
- AUDIT-CLI-003 (workaround-marker lexical matching) and AUDIT-CLI-004-era items remain open from prior audits — unrelated to this work

**Follow-up tasks:**
- [ ] Mixed-command invalidation test: `analyze --with-callgraph` → `strata calls --db` from different cwd → `analyze` must not skip (design now guarantees via scope-wide clear; test would lock it)
- [ ] Measure digest-computation cost on the largest corpus checkout (postgres) if optimizing further

### Where to Look

**For the next person working on this:**
- Start here: `docs/planning/performance-and-efficiency.md` "Landed status (2026-12-13, eleventh batch)" — full design + verification summary
- Key files: `cli/src/concepts.rs` (`pass_input_digest`, `pass_exclusion_sets`, `scanned_file_fps`), `cli/src/calls.rs` (`analyze_pass_input_digest`, `ANALYZE_DIGEST_SCOPE`, `store_call_edges_inner`), `cli/src/entities.rs` (`file_digest`, `DigestContext`), `cli/src/analyze.rs` (`run_callgraph` skip wiring)
- Key functions/modules: `FactStore::{input_digests,put_input_digest,delete_input_digest,clear_input_digests}`, `ContentCache::tree_key`, `corpus::callgraph_seeds`, `calls::call_graph_key_scope`
- Related decisions: `docs/decisions/rayon-parallelism.md`, `docs/decisions/default-analysis-cache.md`, `docs/decisions/fact-store-pragmas.md`

**For understanding the context:**
- Background: `docs/development/implementation-roadmap.md` §4.1 + Last-updated entries (batches 1–11)
- Prior work: PRs #329–#333 (perf batches 7–10), #332 (B8 dataflow digest-skip this extends)
- Audit: `docs/audits/2026-12-13-digest-skip-batch-audit.md`

### Verification Performed

**Tests run:**
```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p strata-cli --test integration digest_skip
cargo test -p strata-cli --test integration callgraph
```

**Results:**
- All tests passed (1,104 workspace tests; 3 new digest-skip tests + existing dataflow test green)
- Build succeeded; clippy `-D warnings` clean; fmt clean

**Manual checks:**
- [x] Warm ripgrep `analyze --with-dataflow --with-callgraph`: 18.1s → 0.93s, all passes report skipped
- [x] `build.rs` content change → affected passes recompute identically (8 graphs / 10,702 edges), then re-skip
- [x] `input_digests` table inspected: `entities` per-file rows, `concepts` + `callgraph.analyze` whole-pass rows present with expected keys
- [x] `strata calls --db` invalidation path verified by code inspection (scope-wide clear); live mixed-command repro not run — listed as follow-up

### What You Learned

**Surprises or discoveries:**
- The open `FactStore` keeps `facts.db-wal`/`-shm` inside the scanned root — they churn every run and defeated the whole-pass digest until excluded as pass outputs (SQLite sidecars are db internals, not inputs)
- Project loaders (`RustProject::load` etc.) walk the raw filesystem ignoring `.gitignore`/generated markers — scanner file sets are a *view*, not the loader read set; digests must fingerprint non-scanned files under loader scopes (the audit caught the concepts pass missing this)
- Digest keys and fact-rewrite scopes must align; where a whole-pass row coexists with per-seed fact rewrites from other commands, invalidation must be scope-wide (`clear_input_digests`)

**Things that didn't work:**
- Initial `analyze_concepts_digest_skip_rerun` failure (`left: 0, right: 1`) — root cause was WAL sidecar churn, fixed via `pass_exclusion_sets` suffix handling
- Keyed (`rel_base`) callgraph digest invalidation — too narrow for `strata calls --db` from other cwds; replaced with scope-wide clear

**Process improvements:**
- The cadence audit earned its keep: both findings were real correctness gaps the tests didn't cover — consider requiring the "loader read set vs scan coverage" checklist whenever a new pass adopts `input_digests` (recorded in the audit's process-improvement section)

### Uncertainty

**What you couldn't verify:**
- C/C++ compile-command-heavy repos end-to-end (ripgrep A/B was Rust-only; coverage verified by inspection against `call_graph_cache_key`/`CompileCommandResolver` — same residual noted in the prior handoff)
- `strata calls --db` mixed-command invalidation live (code-path verified only)
- Whether `pass_input_digest`'s whole-root non-scanned walk is cheap enough on repos with large ignored trees (e.g. vendored dirs not in `SKIP_DIRS`) — ripgrep/postgres-scale untested for this specific walk

**Assumptions made:**
- Walked paths and `repo.files` `absolute_path`s share canonical form (both derive from canonicalized roots; scanner and walker both skip symlinked dirs) — mismatches only over-hash (conservative), never under-hash
- `call_graph_key_scope` roots + exts bound everything loaders read (same boundary `tree_key` already assumes for cache correctness)

**Open questions:**
- Should `strata entities`/`concepts`/`calls` standalone commands also consult the analyze digests (they currently only invalidate)? — design question for a future increment
- Does any consumer need B6 (shared analysis session)? — re-scoped to measurement-driven; warm analyze ~0.9s suggests no

### Risks

**Risks introduced:**
- Whole-pass skip could mask a missed input → stale facts presented as fresh; mitigated by audit + documented residuals + invalidation-on-rewrite
- `clear_input_digests` on every `store_call_edges` call adds one DELETE per seed per analyze run — negligible vs the writes it precedes

**Existing risks this affects:**
- None — additive fast path; cold-run behavior unchanged (digests record only after successful stores; any doubt forces recompute)

### Documentation Updates

**Documentation created:**
- `docs/audits/2026-12-13-digest-skip-batch-audit.md` — audit report
- `docs/reports/handoff-2026-12-13-perf-digest-skip-all-passes.md` — this handoff

**Documentation updated:**
- `docs/planning/performance-and-efficiency.md` — eleventh-batch landed status
- `docs/development/implementation-roadmap.md` — §4.1 status + Last-updated entry
- `docs/audits/findings-index.md` — AUDIT-PERF-001/002 + history + sources

**Documentation that needs updating:**
- `docs/project-status.md` — may warrant a line noting analyze warm-rerun digest-skip coverage (not updated this session; low urgency)

### Commits

**Commit messages:**
```
3794f2f - perf: digest-skip entities and concepts passes on warm analyze (roadmap 4.1)
7aa0ebb - perf: digest-skip callgraph pass on warm analyze (roadmap 4.1)
f099fac - fix: close digest-skip coverage gaps found by batch audit (roadmap 4.1)
```

**Branch:**
`perf/digest-skip-entities` → PR **#334** (https://github.com/syntacticsinner/strata/pull/334)

## Best practices

1. **Be specific:** Don't say "I fixed some bugs" — say which bugs and how
2. **Link, don't duplicate:** Point to existing docs rather than repeating them
3. **Highlight unknowns:** Explicitly state what you're uncertain about
4. **Keep it concise:** Focus on what the next person actually needs
5. **Update as you go:** Don't wait until the end to start the handoff notes
6. **Preserve resume state:** Record todos, dones, and the exact next action so context compression or handoff cannot lose progress
