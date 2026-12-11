# Supporting AI agents that develop Strata

## Question

What mechanisms exist (as of 2026-12) for supporting AI coding agents that work *on* the Strata repository itself — beyond the documentation already in place — and which of them should Strata adopt next?

## Context

Strata's documentation already invests heavily in agent support: `AGENTS.md` (always-on rules), `docs/development/agent-kickoff-prompt.md` (autonomous multi-task sessions), `docs/development/agent-skills.md` (a plan for `.devin/skills/` that has not been implemented), the research protocol, handoff templates, conventional-commit CI enforcement, and a fully automated release pipeline. Development is already agent-driven: recent `git log` shows PRs numbered into the 240s, consistent with the kickoff prompt's autonomous batching model.

The open question is which *additional* support layers are worth adopting now or planning for: executable skills, lifecycle hooks, permission presets, custom subagents, environment/snapshot setup, nested instruction files, and MCP/tooling integration. This note also records what the broader ecosystem standardization looks like so Strata's choices stay portable across agents, not just Devin.

This note is distinct from [`agent-facing-semantic-interfaces.md`](agent-facing-semantic-interfaces.md), which covers agents consuming Strata's *product* outputs. Here the subject is agents contributing *to* the Strata codebase.

## Sources

### Devin CLI extensibility documentation
- Type: Official product documentation (local install)
- Path: `share/devin/docs/extensibility/` (`index.mdx`, `skills/overview.mdx`, `hooks/overview.mdx`)
- Date accessed: 2026-12-11
- Key findings:
  - Project-level configuration lives in `.devin/`: `config.json` (permissions/imports), `config.local.json` (gitignored personal overrides), `mcp_config.json`, `hooks.v1.json` (Claude Code-compatible lifecycle hooks), `skills/<name>/SKILL.md`, `agents/<name>.md` (custom subagent profiles).
  - Rules come from `AGENTS.md`/`CLAUDE.md` plus imported `.cursor/rules`, `.windsurf/rules`, `.claude/` commands/subagents/hooks. Import is on by default and per-provider toggleable via `read_config_from`.
  - Skills support `allowed-tools` auto-approval, `permissions.allow/deny/ask`, `triggers: [user|model]`, model override, and `subagent: true` execution in an isolated context window.
  - Hooks fire on `PreToolUse`, `PostToolUse`, `PermissionRequest`, `UserPromptSubmit`, `Stop`, `PostCompaction`, `SessionStart`, `SessionEnd`. Command hooks receive JSON on stdin, can block via exit code 2 or `{"decision":"block"}`, inject context via `additionalContext`, and rewrite tool input via `updatedInput`. `DEVIN_PROJECT_DIR` is set for hook scripts.
  - `.local.` config files are auto-gitignored — a clean pattern for personal agent overrides.

### Agent Skills open standard
- Type: Official specification
- URLs: https://agentskills.io/specification , https://github.com/agentskills/agentskills
- Date accessed: 2026-12-11
- Key findings:
  - SKILL.md = YAML frontmatter (`name`, `description`, optional `license`/`compatibility`/`metadata`/`allowed-tools`) + Markdown body; supporting `scripts/`, `references/`, `assets/` directories are part of the format.
  - `.agents/skills/` is the cross-client project-level convention; Devin CLI reads `.agents/skills/`, `.devin/skills/`, `.windsurf/skills/`, `.claude/skills/`, `.github/skills/` (Copilot), `.codex/skills/`, `.kiro/skills/` — so one committed skill directory can serve many agents if placed in a shared location.
  - Skills are "expert knowledge" bundles: portable workflows, not proprietary config.

### AGENTS.md adoption census
- Type: Academic preprint + industry tracking
- URLs: https://arxiv.org/abs/2610.31715 , https://agents.md/ , https://agentfriendlycode.com/report/agents-md , https://thenewstack.io/agents-md-instruction-files/
- Date accessed: 2026-12-11
- Key findings:
  - AGENTS.md appears in ~26% of a 22,854-repo census and ~56–60% of popular repos; growth is steep (~70x since Aug 2025 per press coverage).
  - Nested per-package `AGENTS.md` files are common practice in larger repos; the nearest file takes precedence.
  - A non-trivial share of instruction files carry generator signatures and are edited after creation — i.e., agents themselves maintain these files, matching Strata's "update AGENTS.md-referenced docs as you work" convention.
  - Census caveat: ~74% of directives give no rationale; concise, evidence-linked rules (Strata's existing style) are the stronger pattern.

## Conclusion

### What Strata already has (do not rebuild)

- Always-on rules (`AGENTS.md`), canonical procedures (`docs/development/`), a task queue with status annotations (`implementation-roadmap.md`), an autonomous kickoff prompt, a handoff template, a research protocol, CI-enforced conventional commits, and release automation. This is already ahead of most repos in the census.

### Gaps and candidate support layers

Ordered roughly by leverage-to-cost:

1. **Implement the Phase 0 skills from `agent-skills.md`.** The plan exists but `.devin/skills/` does not. `verify` (encodes the exact `cargo build/test/clippy/fmt` suite), `handoff`, `decision`, `research`, `audit`, and `pr` are all doc-backed and repeated. Skills convert doc procedures into one-command workflows and are the single highest-value addition. Prefer `.agents/skills/` (or dual-location) over `.devin/skills/` for cross-agent portability if the project wants non-Devin agents (Codex, Copilot, etc.) to share them.
2. **`.devin/config.json` permission presets.** Auto-approve the read-only/verification commands agents run constantly (`cargo build|test|clippy|fmt`, `git status|diff|log`, `gh pr|run|issue` reads) and keep destructive/network-mutating commands behind prompts. This reduces friction in autonomous sessions without weakening the "actions requiring permission" rules — those remain enforced by convention and hooks.
3. **Lifecycle hooks for policy enforcement.** Highest-value candidates:
   - `PreToolUse` on `exec`: block obviously destructive commands (`git push --force`, `git reset --hard`, `rm -rf` outside `target/`) — a hard backstop under the kickoff prompt's "never destructive" rule.
   - `PostToolUse` on `edit`/`write` or a `Stop` hook: remind to run `cargo fmt`/docs updates, or inject "did you update project-status.md?" context.
   - `SessionStart`: inject `git status`/current branch/roadmap position so resumed sessions orient faster.
   Keep hooks thin and deterministic; they are policy, not intelligence.
4. **Custom subagent profiles (`.devin/agents/`).** A read-only `research`/`audit` subagent profile (grep/glob/read/web_search only) would let the `audit` and `research` skills run in isolated context — already anticipated as an open question in `agent-skills.md`.
5. **Environment/snapshot setup (`environment.yaml`).** A Devin snapshot blueprint installing the Rust toolchain (1.82+, clippy, rustfmt) plus `gh` would let cloud/remote agent sessions start warm. The repo's setup is simple (no submodules, no external services), so this is low-effort.
6. **Nested `AGENTS.md` files.** As `core/`, `frontends/`, `cli/` grow distinct conventions (e.g., frontend tier model, CLI envelope rules), per-crate instruction files improve locality. Defer until crate-specific conventions actually diverge — premature nesting adds maintenance.
7. **Dogfooding Strata as agent context.** Medium-term: `strata analyze`/`strata facts`/`strata search` already emit structured, evidence-carrying output (`strata-result/1`). A `verify`-adjacent skill or hook could run `strata analyze . --db target/strata-facts.db` on the repo itself so agents get symbol/call-graph/diagnostic facts about Strata rather than relying on grep alone. This also exercises the product on its own codebase — a natural corpus entry. Caveat: Strata's frontends don't yet cover all of Strata's own needs uniformly, and fact DBs must be rebuilt per session; treat as experiment, not infrastructure.
8. **MCP server exposure.** Only after the agent-facing interfaces research (`agent-facing-semantic-interfaces.md`) matures: exposing `strata query`/`facts`/`search`/`reach` as MCP tools would let *any* MCP-capable agent query Strata semantics. Premature now — the CLI `--json` envelopes already provide the structured contract, and MCP is a transport decision for later.

### Cross-cutting reasoning

- **Portability beats optimization.** The ecosystem is consolidating on open formats (AGENTS.md, `.agents/skills/`, MCP). Strata should put agent config in standard locations and keep Devin-specific extras (`.devin/config.json` permissions) thin, so the same repo works for Codex/Copilot/other agents via import.
- **Docs remain canonical; config should point, not copy.** `agent-skills.md`'s design principle 1 (skills reference docs rather than duplicate them) matches what the census shows works: instruction files that drift from reality are worse than none.
- **Enforcement layering.** Today policy lives in prose (AGENTS.md "actions requiring permission", kickoff "never destructive"). Hooks and permission presets are the only *enforced* layer; prose is advisory. Adding a small set of hard-block hooks for destructive operations closes the gap between stated and enforced policy.
- **Token economy is already addressed** in the kickoff prompt; skills/subagents extend it by isolating verbose workflows (audits, corpus runs) from main context.

## Caveats and limitations

- Devin CLI docs are versioned with the local install; hook/schema details may change. Verify against `/hooks` and current docs before committing config.
- The AGENTS.md census is a snapshot (Oct–Dec 2026); adoption rates are directional, not prescriptive.
- Skills/hooks add maintenance surface; each must earn its place per `agent-skills.md` principle 3.
- Dogfooding `strata` on itself depends on Strata's own frontend coverage of Rust being sufficient for useful facts — plausible (Rust frontend is the most mature) but unverified for agent workflows.
- Custom subagent profiles and hook `prompt`-type hooks involve LLM-evaluated decisions; keep policy hooks deterministic (`command` type) for auditability.

## Assumptions

- Development of Strata will remain substantially agent-driven (evidenced by PR cadence and the kickoff prompt's existence).
- The project wants agent config committed and shared (consistent with versioned docs and skills plan).
- "Future support" means both near-term tooling (skills/hooks/config) and the longer-term product direction of agent-facing semantic interfaces — this note covers the former in depth and defers the latter to the existing research note.

## Project consequence

- **Implemented 2026-12-11** (first batch): eight skills under `.devin/skills/` (`verify`, `audit`, `decision`, `research`, `report`, `handoff`, `pr`, `ci-status`), `.devin/config.json` permission presets, `.devin/hooks.v1.json` with `block_destructive.py` (PreToolUse) and `session_context.py` (SessionStart), `.devin/agents/researcher.md` + `reviewer.md` subagent profiles, root `environment.yaml` (unverified), `.gitignore` entries for `.devin/*.local.json`, and doc updates in `agent-skills.md`, `repository-map.md`, `project-status.md`.
- Deferred with triggers: `.agents/skills/` portability (revisit if non-Devin agents become regular contributors), nested per-crate `AGENTS.md` (when crate conventions diverge), dogfooding `strata` facts as agent context (experiment once Rust frontend coverage is proven sufficient), MCP exposure (gated on `agent-facing-semantic-interfaces.md` maturation), `environment.yaml` cloud verification via `devin cloud drs build`.
- No decision record created — these are reversible configuration additions; revisit if hooks/subagents introduce new policy conventions (then record per `agent-skills.md` open questions).

## Date

2026-12-11

## Related decisions

- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)
- [`../decisions/plugin-runtime.md`](../decisions/plugin-runtime.md) (trust-tier analog for agent tooling)

## Related documentation

- [`../development/agent-skills.md`](../development/agent-skills.md) — skills plan this note extends
- [`../development/agent-kickoff-prompt.md`](../development/agent-kickoff-prompt.md) — autonomous session rules
- [`agent-facing-semantic-interfaces.md`](agent-facing-semantic-interfaces.md) — the product-side counterpart
- [`../AGENTS.md`](../AGENTS.md) (repo root) — always-on rules
