---
name: frontend
description: Scaffold or extend a Strata language frontend at the correct tier — module layout, crate wiring, parsing, symbols, imports, call sites, fixtures, tests. Use when adding support for a new programming language or extending an existing frontend.
argument-hint: "<language> [tier or feature]"
allowed-tools:
  - read
  - grep
  - glob
  - edit
  - exec
permissions:
  allow:
    - Write(frontends/**)
    - Write(tests/**)
    - Write(cli/**)
    - Exec(cargo test)
    - Exec(cargo build)
    - Exec(cargo fmt)
    - Exec(git status)
    - Exec(git log)
---

Add or extend a language frontend following Strata's tier model. First read
the canonical docs — do not copy them:

- `docs/architecture/frontend-model.md` — tier definitions and requirements
- `docs/architecture/representations.md` — source/semantic model contracts
- `docs/development/implementation-planning.md` and
  `docs/development/implementation-roadmap.md` — where this work sits
- `docs/decisions/next-frontend-depth.md` — depth priorities per language

Then study the nearest existing implementation — frontends are modules in
the single `strata-frontends` crate under `frontends/src/`:

- Syntax/symbols/imports/calls: `frontends/src/<lang>.rs` + `frontends/src/<lang>/`
- Project-level resolution: `frontends/src/<lang>_project.rs`
- Shared helpers: `c.rs`/`c_project.rs` (C/C++ share), `js.rs`/`ts.rs`/
  `js_project.rs` (JS/TS share), `diagnostics.rs` (parse-error extraction)
- Wiring: `frontends/src/lib.rs`, `cli/src/` command dispatch, fixtures in
  `tests/fixtures/<lang>-sample/`

Implementation order (smallest coherent increment per tier):

1. **Tier 1** — tree-sitter parse wrapper + file-type detection + fixture.
2. **Tier 2** — symbols, imports/exports, comments, call sites,
   `semantic_model`, parse diagnostics.
3. **Tier 3** — project loader (`*_project.rs`) + call-graph producer facts
   (`<lang>-call-graph`).
4. **CFG + dataflow** — `frontends/src/<lang>/cfg.rs` lowering feeding the
   shared analyses (`docs/architecture/analysis-engines.md`), with
   `<LANG>_CFG_ASSUMPTIONS` provenance.

Rules:

- Every tier needs tests: fixture-based coverage like
  `tests/fixtures/*-sample/` plus unit tests; see `docs/development/testing.md`.
- Follow the existing module's error handling and naming exactly — check how
  the most recently added frontend (java) is structured.
- Update `docs/project-status.md`, `docs/repository-map.md`, and the
  roadmap status annotation when a tier lands.
- Language-specific payloads go in `SemanticFile.extensions` as
  `"<lang>.<name>"` (Phase 2A convention) — check `canonical-semantic-model.md`.
