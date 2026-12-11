# Agent Skills Integration Plan

This document describes how Strata adopts **agent skills** — reusable
`SKILL.md` workflows for AI coding agents (Devin CLI and compatible tools) — to make
repeated tasks consistent and reduce reliance on re-explaining procedures each session.

The first batch is **implemented** (2026-12-11): `verify`, `audit`, `decision`,
`research`, `report`, `handoff`, `pr`, and `ci-status` live under
`.devin/skills/`. Additional agent tooling (lifecycle hooks, permission
presets, subagent profiles, snapshot blueprint) is documented under
[Agent configuration beyond skills](#agent-configuration-beyond-skills).
Further skills are added incrementally as workflows prove themselves repeated.

## What agent skills are

A skill is a directory containing a `SKILL.md` file: YAML frontmatter plus a prompt
that is injected when the skill is invoked (via `/skill-name` or autonomously by the
agent when relevant). Project skills live in `.devin/skills/<name>/SKILL.md` and are
committed to git, so every agent and contributor shares them.

Key frontmatter fields used by this project:

| Field | Purpose |
|---|---|
| `name` | Skill identifier (defaults to directory name) |
| `description` | Shown in slash-command completions; also used by the agent to decide relevance |
| `argument-hint` | Hint for expected arguments (e.g., `[scale]`) |
| `allowed-tools` | Tools auto-approved while the skill runs (does not restrict others) |
| `permissions.deny` | Hard-block tools during inline skill execution |
| `triggers` | `user` (slash command), `model` (agent-invoked), or both |
| `subagent` / `agent` | Run as an independent subagent (experimental) |

## Design principles

1. **Skills reference canonical docs; they do not replace them.** `AGENTS.md` and
   `docs/` remain the source of truth. A skill prompt should point at the relevant
   doc (e.g., `docs/audits/audit-template.md`) rather than copy its contents, so
   improvements to the docs automatically improve the skill.
2. **One skill, one workflow.** Prefer several focused skills over one mega-skill.
   If a skill needs an "and then" covering unrelated concerns, split it.
3. **Add skills only for repeated or error-prone work.** A skill earns its place
   when the same procedure is done more than once, or when following the docs
   manually has produced inconsistent results.
4. **Minimal permissions.** Declare only the `allowed-tools` the workflow actually
   needs. Use `permissions.deny` for anything the workflow must never do (e.g., a
   read-only audit skill denies `edit`/`write`).
5. **Review skills like code.** Skills live in git and affect agent behavior;
   changes go through the same PR process and conventional commits.

## Planned skill inventory

Skills are grouped by the project phase in which they become useful. Names are
directory names under `.devin/skills/`.

### Phase 0 — documentation and process workflows (implemented 2026-12-11)

| Skill | Purpose | Canonical docs | Notes |
|---|---|---|---|
| `audit` | Implemented | Run a scoped audit (choose scale, apply template, write findings, update index) | `docs/audits/` | `argument-hint: "[scale] [focus]"` |
| `decision` | Implemented | Draft a decision record following the repo format | `docs/decisions/README.md` | Drafts as `Proposed` unless told otherwise |
| `research` | Implemented | Run the research protocol and produce a research note | `docs/development/research-protocol.md`, `docs/research/README.md` | Requires a defined question before starting |
| `report` | Implemented | Produce a milestone/mission report in `docs/reports/` | `docs/reports/README.md` | For major missions only; routine work uses handoff |
| `handoff` | Implemented | Produce the end-of-task handoff summary | `docs/development/handoff-template.md` | Saves `docs/reports/handoff-*.md`; commits only that file |
| `pr` | Implemented | Create a PR via `gh` following repo conventions | `docs/decisions/branching-strategy.md`, `.github/PULL_REQUEST_TEMPLATE.md` | Does not merge; release-plz owns versions/tags |

### Phase 0.1–0.2 — build and CI workflows (implemented 2026-12-11)

| Skill | Status | Purpose | Canonical docs | Notes |
|---|---|---|---|---|
| `verify` | Implemented | Run the standard verification suite (build, test, clippy, fmt) and report | `docs/development/testing.md`, CONTRIBUTING.md | Encodes the exact CI commands |
| `ci-status` | Implemented | Check CI run status and summarize failures | `docs/research/git-github-integration.md` | Read-only; never retries runs |

### Phase 1 — vertical slice workflows (add as components land)

| Skill | Purpose | Canonical docs | Notes |
|---|---|---|---|
| `frontend` | Scaffold a new language frontend at a given tier (directory, crate wiring, test skeleton) | `docs/architecture/frontend-model.md`, `docs/development/implementation-planning.md` | Highest-value repeat candidate once frontends multiply |
| `concept` | Draft an executable concept definition with evidence requirements and tests | `docs/architecture/concepts.md` | Depends on concept representation decisions |
| `analysis` | Add a new typed analysis pass following the pass/orchestration conventions | `docs/architecture/analysis-engines.md` | Depends on analysis language design |

### Phase 2+ — evaluate later

Candidates, not committed: release checklist, corpus evaluation runner, LSP
debugging helper, plugin scaffolding. Reassess once the vertical slice exists and
real repetition patterns emerge.

## Agent configuration beyond skills

The first support batch (2026-12-11, per
[`../research/agent-development-support.md`](../research/agent-development-support.md))
added the following under `.devin/`:

| File | Purpose |
|---|---|
| `config.json` | Permission presets: auto-approve read-only inspection and the `cargo build/test/clippy/fmt/check/metadata/tree/doc` verification commands plus `gh`/`git` read operations; deny `sudo`, force-push, `git reset --hard`, `git clean -f`, `git branch -D`, `git tag -d`, and writes to `.env*` files |
| `hooks.v1.json` + `hooks/` | Lifecycle hooks: `PreToolUse` on `exec`/`write_to_process` runs `hooks/block_destructive.py` (blocks force-push, hard resets, `rm -rf` outside `target/`+`/tmp`, `sudo`, device writes — fails open); `SessionStart` runs `hooks/session_context.py` injecting branch/dirty-count/last-commit context |
| `agents/researcher.md`, `agents/reviewer.md` | Custom subagent profiles: read-only codebase research and read-only code review (the `agent:` frontmatter field can bind skills to them) |
| `../environment.yaml` | Devin snapshot-setup blueprint (Rust toolchain + clippy/rustfmt + `cargo fetch`); **not yet verified** via `devin cloud drs build` |

Deferred per the research note: nested per-crate `AGENTS.md` files, dogfooding
`strata` facts as agent context, and MCP exposure of Strata query surfaces.

## Conventions for writing skills

- **Location:** `.devin/skills/<kebab-case-name>/SKILL.md`, committed to git.
- **Frontmatter:** always set `name` and a `description` specific enough for the
  agent to trigger it correctly; set `argument-hint` when the skill takes input.
- **Body:** numbered steps, explicit file paths, and pointers to canonical docs.
  State what "done" looks like and what to do on failure.
- **Permissions:** prefer `allowed-tools` for routine reads/exec; add
  `permissions.deny` only when a workflow must hard-block a tool.
- **Triggers:** default `[user, model]`. Use `triggers: [user]` for skills with
  side effects the agent should never initiate alone (e.g., publishing, pushing).
- **Subagents:** consider `subagent: true` for self-contained research skills
  (e.g., `audit` at repository-baseline scale) to keep the main context clean.
  Remember `allowed-tools`/`permissions` do not apply to subagent skills.

## How to add a new skill

1. Confirm the workflow is actually repeated or error-prone (not a one-off).
2. Identify the canonical doc(s) the skill should reference.
3. Create `.devin/skills/<name>/SKILL.md` following the conventions above.
4. Test with `/name` and iterate on the prompt.
5. Commit via a `docs:` or `chore:` conventional commit; mention the skill in the
   PR description.
6. Update the inventory table in this document.

## Relationship to other agent guidance

- `AGENTS.md` — always-on rules and task-type routing (stays concise)
- `docs/development/*.md` — canonical procedures (source of truth)
- `.devin/skills/*/SKILL.md` — executable invocations of those procedures
- `docs/decisions/` — record a decision record if a skill introduces a new
  convention (e.g., subagent usage policy)

## Open questions

- Custom subagent profiles now exist (`researcher`, `reviewer` in
  `.devin/agents/`); revisit whether the `audit`/`research` skills should bind
  to them via `agent:` once the skills prove useful in practice.
- Whether any skills should be global (`~/.config/devin/skills/`) vs. project-scoped.
  Default is project-scoped so they are versioned with the code.

## Related documentation

- [`../audits/`](../audits/) — audit program the `audit` skill wraps
- [`../decisions/README.md`](../decisions/README.md) — decision record format
- [`../development/handoff-template.md`](../development/handoff-template.md)
- [`../development/research-protocol.md`](../development/research-protocol.md)
- [`../reports/README.md`](../reports/README.md)
- [`../research/agent-development-support.md`](../research/agent-development-support.md) — broader agent-support assessment (hooks, permissions, subagents, env setup)

## Evidence basis

Based on the Devin CLI skills documentation (SKILL.md format, triggers,
permissions, subagent execution), the Agent Skills open standard
(agentskills.io), and the existing docs-driven workflows in this repository.
Eight skills are implemented under `.devin/skills/`; the remaining tables are
still plans, not descriptions of implemented functionality.

## Last updated

2026-12-11
