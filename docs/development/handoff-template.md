# Handoff Template

This document provides a template for handing off work to the next agent or contributor. It is process guidance; implementation state is tracked in `project-status.md`.

Save completed handoffs in [`../reports/`](../reports/) as `handoff-YYYY-MM-DD-<slug>.md`.

## Overview

A good handoff enables the next person to continue efficiently without rereading the entire repository. Use this template when completing a task.

## Handoff template

**Formatting conventions:**
- Section headers use title case (e.g., "Task Summary", "What You Inspected", "Verification Performed")
- Handoffs are written in second-person perspective ("What you inspected", "What you changed") since they are for the next agent
- Use en-dash (–) for ranges (e.g., "Tier 1–3", "Phase 2–3")

### Task Summary

**What was the task?**
[Brief description of what you were asked to do]

**What did you accomplish?**
[Summary of what was actually done]

**Status:**
- [ ] Complete
- [ ] Partially complete (describe what remains)
- [ ] Blocked (describe blocker)

### What You Inspected

**Files examined:**
- [ ] File path — [why examined]
- [ ] File path — [why examined]

**Documentation read:**
- [ ] Doc link — [relevant takeaways]
- [ ] Doc link — [relevant takeaways]

**Areas investigated:**
- [ ] Area/subsystem — [what you learned]
- [ ] Area/subsystem — [what you learned]

### What You Changed

**Files created:**
- `path/to/file` — [purpose]
- `path/to/file` — [purpose]

**Files modified:**
- `path/to/file` — [what changed, why]
- `path/to/file` — [what changed, why]

**Files deleted:**
- `path/to/file` — [why deleted]

**Dependencies added:**
- [Dependency name] — [version, why needed]

**Configuration changes:**
- [Config file] — [what changed, why]

### Resume State

**Current position:**
- Active task/increment: [what was in progress, or "none"]
- Exact next action: [the next concrete step]
- Todo/done state: [checklist or concise list of completed and open items]

**Durable state already written:**
- [ ] Roadmap/status docs updated through [item or round]
- [ ] Session notes/handoff updated
- [ ] Deferrals/blockers recorded

**Compression safety:**
- [ ] Current task is checkpointed at a verifiable boundary
- [ ] No in-progress task is expected to span context compression
- [ ] Next agent should reread [files/docs] before continuing

### What Remains

**Unfinished work:**
- [ ] Task — [why not finished, what's needed]
- [ ] Task — [why not finished, what's needed]

**Known issues:**
- Issue — [description, impact, suggested fix]

**Technical debt:**
- Debt item — [description, why it's debt, when to address]

**Follow-up tasks:**
- [ ] Task — [priority, context]
- [ ] Task — [priority, context]

### Where to Look

**For the next person working on this:**
- Start here: [file or documentation]
- Key files: [list relevant files]
- Key functions/modules: [list important symbols]
- Related decisions: [link to decision records]
- Related research: [link to research notes]

**For understanding the context:**
- Background: [link to relevant docs]
- Architecture: [link to relevant architecture docs]
- Prior work: [link to related code or issues]

### Verification Performed

**Tests run:**
```bash
# Commands you ran
[command]
[command]
```

**Results:**
- All tests passed / [X] tests failed
- Build succeeded / failed
- Linting passed / failed

**Manual checks:**
- [ ] Check 1 — result
- [ ] Check 2 — result

### What You Learned

**Surprises or discoveries:**
- [Discovery] — [why it was surprising, implications]

**Things that didn't work:**
- [Approach] — [why it didn't work, what you tried instead]

**Process improvements:**
- [Suggestion] — [how the process could be better]

### Uncertainty

**What you couldn't verify:**
- [Claim] — [why couldn't verify, what would resolve it]

**Assumptions made:**
- [Assumption] — [why needed, how to validate]

**Open questions:**
- [Question] — [why it's important, how to investigate]

### Risks

**Risks introduced:**
- Risk — [description, likelihood, impact, mitigation]

**Existing risks this affects:**
- Risk — [how this change affects it]

### Documentation Updates

**Documentation created:**
- `path/to/doc` — [purpose]

**Documentation updated:**
- `path/to/doc` — [what updated, why]

**Documentation that needs updating:**
- `path/to/doc` — [what needs updating, suggested content]

### Commits

**Commit messages:**
```
[Commit hash] - [message]
[Commit hash] - [message]
```

**Branch:**
[Branch name, if applicable]

## Kickoff session working-document mode

Inside a `kickoff` session (see
[`agent-session-types.md`](agent-session-types.md)), the handoff file is not
written once at the end — it is a **working document** created in the first
round and updated at every task/round boundary:

- Keep "Resume State" (current position, todo/done, exact next action)
  current after each task; it is the primary resume artifact after context
  compression.
- Update "What You Changed", "Commits", and "What Remains" incrementally —
  don't batch them into a final pass.
- Commit handoff updates at round boundaries alongside the round's work.
- At session stop, fill the remaining sections (verification, uncertainty,
  risks, deferrals) and confirm the file is complete — it becomes the final
  handoff without being rewritten from scratch.

For kickoff sessions, "Resume State" should additionally record:

- **Rounds completed / target:** e.g., "5 of 5–10 (effort: medium)"
- **Current round's tasks:** the 2–4 tasks selected for the in-progress or
  next round, with per-task status
- **Next round's candidate tasks:** what the following round should select

## Example handoff

### Task Summary

**What was the task?**
Implement a basic Python frontend with Tier 1 (syntax parsing) and Tier 2 (local semantics) support.

**What did you accomplish?**
Implemented Python frontend using Tree-sitter for parsing and a simple name resolver for local semantics. Can parse Python files, extract symbols, and resolve references within a module. Test suite included.

**Status:**
- [x] Complete

### What You Inspected

**Files examined:**
- `docs/architecture/frontend-model.md` — To understand frontend tier requirements
- `docs/architecture/representations.md` — To understand source and semantic model
- Tree-sitter Python grammar documentation — To understand available syntax constructs

**Documentation read:**
- `docs/development/testing.md` — To understand testing expectations
- `docs/development/implementation-planning.md` — To plan the implementation

**Areas investigated:**
- Tree-sitter Rust bindings — Confirmed they provide the APIs we need
- Python name resolution rules — Researducted scoping rules for implementation

### What You Changed

**Files created:**
- `frontends/python/Cargo.toml` — Python frontend crate definition
- `frontends/python/src/lib.rs` — Main frontend implementation
- `frontends/python/src/parser.rs` — Tree-sitter parser integration
- `frontends/python/src/resolver.rs` — Local name resolver
- `frontends/python/tests/` — Test suite

**Files modified:**
- `Cargo.toml` — Added workspace member for python frontend
- `docs/project-status.md` — Updated to reflect Python frontend at Tier 2
- `docs/repository-map.md` — Added Python frontend to repository map

**Dependencies added:**
- `tree-sitter` — Rust bindings for Tree-sitter
- `tree-sitter-python` — Python grammar for Tree-sitter

### Resume State

**Current position:**
- Active task/increment: none — Python frontend Tier 1–2 is complete
- Exact next action: Plan the Tier 3 cross-file resolution increment
- Todo/done state: Tier 1–2 implementation done; Tier 3 and annotation refinement open

**Durable state already written:**
- [x] Roadmap/status docs updated through Python frontend Tier 1–2
- [x] Session notes/handoff updated
- [x] Deferrals/blockers recorded

**Compression safety:**
- [x] Current task is checkpointed at a verifiable boundary
- [x] No in-progress task is expected to span context compression
- [x] Next agent should reread `docs/architecture/frontend-model.md` before continuing

### What Remains

**Unfinished work:**
- [ ] Tier 3 (project semantics, cross-file resolution) — deferred to future work
- [ ] Type annotation extraction — simple implementation done, needs refinement

**Known issues:**
- Import resolution is heuristic-based; doesn't handle all Python import edge cases

**Technical debt:**
- Name resolver doesn't handle comprehension scopes correctly — tracked as issue #42

**Follow-up tasks:**
- [ ] Implement cross-file symbol resolution (Tier 3)
- [ ] Add support for Python 3.10+ pattern matching
- [ ] Improve import resolution accuracy

### Where to Look

**For the next person working on this:**
- Start here: `frontends/python/src/lib.rs` — main entry point
- Key files: `parser.rs`, `resolver.rs`
- Key functions: `parse_file()`, `resolve_symbols()`
- Related decisions: None yet

**For understanding the context:**
- Background: `docs/architecture/frontend-model.md`
- Architecture: `docs/architecture/representations.md` (source and semantic models)

### Verification Performed

**Tests run:**
```bash
cargo test --package frontend-python
```

**Results:**
- All 42 tests passed
- Build succeeded
- No linting configured yet

**Manual checks:**
- [x] Parsed several real Python files successfully
- [x] Verified symbol resolution for simple cases
- [ ] Not yet tested on large codebases

### What You Learned

**Surprises or discoveries:**
- Tree-sitter's error recovery is better than expected; handles incomplete files well

**Things that didn't work:**
- Initial approach to import resolution was too complex; simplified to heuristic-based

**Process improvements:**
- Should set up linting before writing more code

### Uncertainty

**What you couldn't verify:**
- Performance on large Python files — haven't tested yet

**Assumptions made:**
- Tree-sitter Python grammar is complete enough for our needs — seems true but not verified for all constructs

**Open questions:**
- Should we use Python's AST module via an external process for more accurate semantics?

### Risks

**Risks introduced:**
- Import resolution may be inaccurate for complex package structures — low likelihood, medium impact, mitigate by adding more test cases

### Documentation Updates

**Documentation created:**
- None (updated existing docs instead)

**Documentation updated:**
- `docs/project-status.md` — Added Python frontend
- `docs/repository-map.md` — Added frontend-python directory

**Documentation that needs updating:**
- `docs/development/implementation-roadmap.md` — Mark Python frontend as complete

### Commits

**Commit messages:**
```
abc1234 - Implement Python frontend with Tier 1 and Tier 2 support
def5678 - Add Python frontend to workspace
ghi9012 - Update project status and repository map
```

**Branch:**
feature/python-frontend-tier-1-2

## Best practices

1. **Be specific:** Don't say "I fixed some bugs" — say which bugs and how
2. **Link, don't duplicate:** Point to existing docs rather than repeating them
3. **Highlight unknowns:** Explicitly state what you're uncertain about
4. **Keep it concise:** Focus on what the next person actually needs
5. **Update as you go:** Don't wait until the end to start the handoff notes
6. **Preserve resume state:** Record todos, dones, and the exact next action so context compression or handoff cannot lose progress

## Related documentation

- [`lifecycle.md`](lifecycle.md) — Development lifecycle
- [`implementation-planning.md`](implementation-planning.md) — Implementation planning

## Evidence basis

This document is based on collaboration best practices. It is a handoff template; implementation state is tracked in `project-status.md`.

## Last updated

2026-12-15
