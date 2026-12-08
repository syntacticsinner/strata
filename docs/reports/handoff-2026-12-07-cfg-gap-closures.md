# Handoff: CFG Gap Closures — let-else, format captures, Go goto (2026-12-07)

## Task Summary

**What was the task?**
Continue autonomous development of the Strata repository per `docs/development/agent-kickoff-prompt.md`, working Phase 2 roadmap items from a clean `main`.

**What did you accomplish?**
One PR (#81, branch `feature/cfg-gap-closures`) with three CFG-subset gap closures, the top candidates from the previous handoff:

1. **Rust `let ... else`** (`rust::cfg::gen_let`): `let_declaration.alternative` (the else `block`) is modeled as a diverging dead-end branch. The statement is split — initializer uses in the pre-let block, pattern defs on a continuation block — so the else body sees pre-let state. Non-diverging else fallthrough is dropped (Rust requires divergence).
2. **Rust format-string captures** (`rust::cfg`): `collect_uses` now handles `string_literal`/`raw_string_literal` via `in_format_macro` (ancestor walk to `macro_invocation`, last `::` segment against `FORMAT_MACROS`) and `collect_format_captures` (scans `string_content` for `{ident}` heads and `ident$` width/precision refs; `{{`/`}}` escapes, positional args, and format-type specs ignored). Positions computed per byte offset.
3. **Go `goto`/labels** (`go::cfg`): `gen_labeled` gives each labeled statement its own entry block (goto lands exactly at the statement); `gen_goto` edges to known labels or queues `pending_gotos` resolved after `gen_seq(body)`; `goto_targets` is pre-scanned (skipping `func_literal`) so dead-code labels revive only when targeted. `gen_seq` no longer early-breaks on dead fallthrough.

**Status:**
- [x] Complete (this session's increments; roadmap items remain open)

## What You Inspected

**Files examined:**
- `frontends/src/rust/cfg.rs`, `frontends/src/go/cfg.rs` — CFG builders
- `frontends/src/{python,c}/cfg.rs` — assumption constants (candidates surveyed, not changed)
- `tree-sitter-rust-0.24.2/src/node-types.json`, `tree-sitter-go-0.25.0/src/node-types.json` (cargo registry) — grammar shapes: `let_declaration.alternative`, `macro_invocation.macro`/`token_tree`, `string_content`, `goto_statement`/`labeled_statement`/`label_name`

**Documentation read:**
- `AGENTS.md`, `CONTRIBUTING.md`, `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md`, `docs/risks-and-unknowns.md`, `docs/development/agent-kickoff-prompt.md`, prior handoffs in `docs/reports/`

## What You Changed

**Files created:**
- `docs/reports/handoff-2026-12-07-cfg-gap-closures.md` — this handoff

**Files modified (PR #81):**
- `frontends/src/rust/cfg.rs` — let-else modeling, format-capture helpers, 2 tests, docs/assumptions
- `frontends/src/go/cfg.rs` — goto/label modeling, `HashMap`/`HashSet` label state, 3 tests, docs/assumptions
- `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md` — gap lists updated

## What Remains

**Unfinished work:**
- [ ] Phase 2.3: content-addressed caching, finer-grained invalidation, concept-classification invalidation (needs per-repository scope), variant-scoped `delete_for_source`
- [ ] Phase 2.2 remaining CFG gaps: Rust closures/`?` edges/labeled jumps/control-flow exprs in value position; Python lambdas/nested scopes/decorators, `try` refinement; Go func literals/type expressions/`select`+`switch` approximations/labeled break-continue/type-switch alias precision; C nested-expression assignments, goto/labels, preprocessor-conditional evaluation
- [ ] Phase 2.1: type information, Tier 4
- [ ] Phase 2.4: deeper Cargo semantics, more build systems
- [ ] Phase 2.5 plugin system, Phase 2.6 remaining CLI/tooling, Phase 3+

**Known issues:**
- None introduced this session.

## Where to Look

**For the next person working on this:**
- Start here: `docs/project-status.md` known gaps #5, then `docs/development/implementation-roadmap.md` Phase 2 statuses
- Key files: `frontends/src/{rust,go,c,python}/cfg.rs` (`*_ASSUMPTIONS` constants enumerate remaining gaps precisely)
- Key functions: `rust::cfg::gen_let`/`collect_format_captures`/`in_format_macro`, `go::cfg::gen_labeled`/`gen_goto`/`collect_goto_targets`

## Verification Performed

```bash
cargo build --workspace --all-targets
cargo test --workspace   # 164 core + 151 frontends + cli tests, all pass
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

## What You Learned

- tree-sitter-rust `let ... else` surfaces as `let_declaration` field `alternative` (a `block`), not an `else_clause`.
- `string_literal`/`raw_string_literal` both carry `string_content` children; escape sequences are separate nodes, so format scanning only sees literal text.
- Go labels are function-scoped; `goto` kills fallthrough but a later `labeled_statement` must be allowed to revive a dead path — `gen_seq` can no longer early-break on `current.is_none()`.
- Format captures: head identifier before `:`/`}` captures; `ident$` inside the spec captures width/precision args; `{{`/`}}` are the only escapes (backslash escapes live in `escape_sequence` nodes).

## Uncertainty

- Format-macro detection is syntactic: any string literal inside a format macro's token tree is scanned, so non-format string arguments (e.g. `assert!(s == "{x}")`, `println!("{}", "{x}")`) over-approximate uses. Documented in `CFG_ASSUMPTIONS`.
- Rust format captures assume ASCII identifiers; unicode-idents in format strings are missed.
- Go: labels inside dead nested blocks can revive when targeted (Go forbids jumping into blocks, so this only affects invalid code); labeled `break L`/`continue L` still bind to the innermost construct.

## Risks

- Go `gen_seq` now walks dead code fully; all `gen_node` arms were audited for `current.is_none()` safety (handlers early-return or `emit` no-ops). Slight extra work on unreachable code only.

## Documentation Updates

- Updated in PR #81: `docs/project-status.md` (known gap #5), `docs/repository-map.md` (Last updated), `docs/development/implementation-roadmap.md` (2.2 gap list).
- `*_ASSUMPTIONS` constants are the precise per-language gap record.

## Commits

```
340dd2b - feat(frontends): model Rust let-else branches in CFGs
2324db6 - feat(frontends): count Rust format-string captures as CFG uses
f3765dd - feat(frontends): model Go goto and labels in CFGs
4e168c4 - docs: record CFG gap closures for let-else, format captures, and Go goto
```

All on `feature/cfg-gap-closures`, merged via PR #81.

## Next Steps

1. Read `docs/project-status.md` + roadmap Phase 2 statuses; pick the earliest unfinished increment.
2. Good next candidates: C nested-expression assignments (`frontends/src/c/cfg.rs` — needs defs threaded through expression-use collection), Rust `?` edges or control-flow-expr value position, Python `try` refinement, or concept-classification invalidation scoping.
3. Follow the kickoff prompt: feature branch, conventional commits, accumulate increments, PR at coherent boundaries, merge after CI.
