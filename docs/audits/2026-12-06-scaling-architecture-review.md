# Audit: Architectural Scaling Risks — Variants, Convergence Debt, Language Versions

## Audit metadata

**Audit title:** Scaling review — platform variants, representation convergence, language/tool versions
**Audit type:** Architecture review (self-assessment)
**Audit scale:** Lightweight — targeted review of Phase 2 implementation against the technical blueprint
**Auditor:** Devin (autonomous session, prompted by user questions)
**Date:** 2026-12-06
**Scope:** `core/`, `frontends/`, `cli/` as of `main` @ `61110b1` (post PRs #25–#28). Not a full code audit.

## Context and objectives

Three questions prompted this review:

1. Does the system handle OS-dependent env vars/constants flexibly across all platforms simultaneously — and is that even desirable?
2. Does the fast Phase 1–2 execution still permit the "gigantic" planned feature base, or has minimal-increment interpretation created convergence debt?
3. How should different language/tool versions (Python 3.8 vs 3.12, Rust editions, CMake versions, etc.) be supported without combinatorial explosion?

## Evidence inspected

- `core/src/build.rs` — Makefile parser; `expand_with`/`effective_value` provide per-invocation variable overrides (`--set K=V`)
- `core/src/cargo.rs` — parses `cfg(windows)`-style `target` strings as inert metadata; does **not** parse `edition` or `rust-version`
- `core/src/cmake.rs` — records `cmake_minimum_required` but never uses it to gate modeled commands
- `core/src/dataflow.rs` — shared `FunctionGraph` CFG IR consumed by Rust, Python, and Go lowerings
- `core/src/concepts.rs` — `EntityProfile` is built in `cli/` from per-frontend shapes plus Makefile build model; predicates are mostly `SourceContains` regexes over source text
- `frontends/src/{rust,python,go}.rs` — each independently implements symbol walking, doc-comment collection, import parsing, and call-site extraction; no shared semantic-model type
- `docs/decisions/no-universal-ir.md` — **Proposed** decision: multiple connected representations ("semantic fabric"), explicitly rejecting a single universal IR
- `docs/architecture/overview.md:74` — blueprint already names OS/feature-flag/compiler-option variants as a first-class concern
- Grep for `cfg(target_os`, `platform`, `env_var`, `edition`, `rust-version`, `python_version` across `core/`, `frontends/`, `cli/` — zero hits outside tests and the inert Cargo `target` string

## Findings

### F1 — No platform/variant model exists; all conditionals are parsed unconditionally

Every frontend lowers *all* branches of conditional compilation (`#[cfg]`, `#ifdef`, CMake `if(WIN32)`, Python `sys.platform` checks) into the same fact stream with no platform attribution. The Makefile parser's `--set K=V` overrides are the only variant mechanism, and they are per-invocation CLI sugar, not a model.

**Risk:** As type-aware and interprocedural analyses arrive, "which platforms does this entity apply to" becomes unanswerable, and per-OS false positives/negatives accumulate silently.

**Direction (not decided):** Introduce a `Variant`/`Config` dimension in `core` — platform, feature flags, build type, *and* language/tool version as attributes of one variant value.
Facts get tagged with the variant(s) they hold under; analyses run per-variant on demand or platform-agnostically (union).
Do **not** eagerly enumerate OS×arch×feature combinations — that explodes state.
The blueprint's "configurations" row in the build model is the natural home.

**On "all OSes simultaneously":** desirable for a knowledge-graph tool — the valuable output is *platform-tagged facts* ("this call exists on Windows and Linux but not macOS"), not N parallel analyses. Simultaneity should mean a shared variant lattice, not N runs.

### F2 — Convergence debt: the "language semantic model" representation exists only implicitly

The `no-universal-ir` decision (status: **Proposed**) mandates a semantic fabric of typed representations. In practice only two are real: the source model (per-frontend syntax trees) and the CFG/data-flow model (`core::dataflow::FunctionGraph`, genuinely shared — this is why Go got all four analyses cheaply). Everything else is per-frontend ad-hoc:

- `symbols()`, `comments()`, `imports()`, `call_sites()` are reimplemented in `rust.rs`, `python.rs`, `go.rs` with different shapes
- `EntityProfile` in `core::concepts` is a shallow glue record assembled in `cli/` from those shapes; its predicates are mostly source-text regexes
- Call-graph resolution is per-language (`project.rs`, `python_project.rs`, `go_project.rs`)

This is **not** a violation of `no-universal-ir` — the fix is not one IR but a *canonical semantic-model schema* (the fabric's "Language semantic model" row) that each frontend lowers into, plus typed relations between representations. Without it, language N costs O(N) duplicated extraction logic and every new cross-language analysis must be reimplemented per frontend.

**Direction:** Before adding another language, extract the semantic-model types into `core` (symbol, import, call-site, doc-comment — the intersection all three frontends already compute) and make frontends emit them. Per-language extras stay in language-specific side tables, consistent with the fabric decision. `EntityProfile` should consume the canonical model, not frontend-specific shapes.

**Counter-evidence worth noting:** the Go increment was cheap *because* `FunctionGraph` was already shared — proof that converging on shared representations pays off immediately.

### F3 — No language/tool version awareness anywhere

Nothing records or reasons about versions: `edition`, `rust-version`, `requires-python`, `go` directive in go.mod, `cmake_minimum_required` (recorded but unused), `.python-version`/`rust-toolchain.toml`, C standard flags. tree-sitter grammars parse a version-agnostic syntax superset unconditionally.

**Is per-version support feasible without explosion? Yes — if version is data, not code:**

1. **Detect and record, don't branch.** Parse toolchain/manifest declarations into `language_version`/`toolchain` facts with provenance (the fact store already has provenance). This alone answers "what does this repo target."
2. **Keep grammars version-agnostic.** tree-sitter parses syntax unions; genuinely version-gated syntax is rare and can be recorded as ambiguity rather than rejected.
3. **Model version differences as capability facts.** The differences that matter are semantic — stdlib APIs, new syntax semantics (pattern matching, exception groups), CMake commands introduced in 3.x, C standard library functions. A `feature_available(language, feature, since_version)` knowledge base lets analyses ask "is X available under V" instead of carrying per-version code paths.
4. **Unify with F1's variant model.** Version × platform × feature-flags are all attributes of the same `Variant`. One dimension mechanism, many keys — do not build N version systems.
5. **Default posture:** analyze against the declared version; fall back to "unknown" and tag facts with the version assumption so results stay explainable.

**Anti-pattern to avoid:** per-version grammar forks or exhaustive version×feature matrices. Support the *declared* version well; treat others as explicit, on-demand variants.

## Relationship to existing decisions

- `no-universal-ir.md` — F2's recommendation is consistent with it (canonical schema per representation, not one IR); the decision's "Language semantic model" row is the under-implemented piece. Its status is still **Proposed** — this audit is evidence for promoting it and adding the semantic-model schema as an explicit deliverable.
- `evidence-first.md` — F1/F3 depend on facts carrying variant/version provenance; compatible, needs schema extension.
- `core-platform-language.md` — unaffected.

## Recommended next steps (ordered by leverage)

1. **Promote `no-universal-ir` to Accepted** and add the semantic-model schema task to the roadmap (unblocks cheaper frontend N+1 and gives concepts a real substrate).
2. **Add `Variant` (platform + config) to `core`** with facts tagged by variant; start with platform only, version as a later attribute — cheap now, expensive after the fact schema calcifies.
3. **Version detection pass** (manifests/toolchain files → facts) — small, immediately useful, no analysis changes required.
4. Defer per-version semantic modeling until a concrete analysis needs it.

## Uncertainty

- The semantic-fabric decision is Proposed, not Accepted — F2 assumes it stands; if it is rejected, the convergence recommendation changes shape (though the duplication problem remains).
- No external research was done on how comparable tools (LSIF/SCIP indexers, Joern, CodeQL) model platform/version variants; recommendations are first-principles.
- Estimate that F2's refactor touches all three frontends + `cli/` concept assembly — medium-sized increment, best done before language #4.
