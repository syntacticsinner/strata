# Agent skills ecosystem survey and skill-design principles for Strata

## Question

Which open-source agent skills are worth adopting for development of the Strata repository, what do skill-authoring best practices say about designing them, and what additional agent-support mechanisms fit the project's current and future state?

## Context

On 2026-12-11 Strata gained its first agent-support batch: eight `.devin/skills/` workflows, lifecycle hooks, permission presets, two subagent profiles, and an `environment.yaml` blueprint (see [`agent-development-support.md`](agent-development-support.md)). This note evaluates the broader open-source skill ecosystem against Strata's actual development process, extracts transferable design rules, and identifies further support mechanisms.

**Assumed development process** (from `git log`, `AGENTS.md`, and planning docs):

- Agent-driven, roadmap-sequenced work: autonomous multi-task sessions via `agent-kickoff-prompt.md`, batched PRs, conventional commits enforced by CI, release-plz automation.
- Docs-heavy discipline: decision records, research notes, audits, handoffs — agents are expected to keep them current.
- Rust workspace; verification is `cargo build/test/clippy -D warnings/fmt --check`.
- Domain is unusual: the product *is* a semantic analyzer — frontends parse untrusted source, a plugin runtime executes out-of-process JSON-stdio plugins, and taint/supply-chain analyses handle adversarial input. Bugs are often deep (tree-sitter edge cases, CFG lowering, variant handling) rather than shallow.
- Review load is real: PR numbers are in the 240s, many agent-authored.

## Sources

### Skill ecosystems

- **mattpocock/skills** — https://github.com/mattpocock/skills (engineering README, accessed 2026-12-11)
  - ~38 lean skills split into *user-invoked* (orchestration: `implement`, `to-spec`, `to-tickets`, `wayfinder`, `triage`, `retro`, `ask-matt`) and *model-invoked* (discipline: `tdd`, `diagnosing-bugs`, `code-review`, `research`, `pr`, `domain-modeling`, `codebase-design`, `prototype`, `wizard`).
  - Key ideas: the user/model trigger split is deliberate — orchestration skills are user-only, reusable disciplines are model-reachable; `retro` improves the agent's *environment* (navigation, checks, steering files) after sessions; `diagnosing-bugs` is a disciplined reproduce→minimize→hypothesize→instrument→fix→regression-test loop; `code-review` runs Standards and Spec axes as parallel sub-agents.
- **obra/superpowers** — https://github.com/obra/superpowers (accessed 2026-12-11)
  - Mandatory-workflow skills: `test-driven-development` ("NO PRODUCTION CODE WITHOUT A FAILING TEST FIRST", delete code written before tests), `systematic-debugging` (4 phases, "NO FIXES WITHOUT ROOT CAUSE INVESTIGATION FIRST"), plus brainstorming/subagent-driven-development skills.
  - Teaches "the agent checks for relevant skills before any task" — skills as enforced workflow, not suggestions.
- **trailofbits/skills** — https://github.com/trailofbits/skills (accessed 2026-12-11)
  - 97 security-audit skills from a security firm: `rust-review` (unsafe boundaries, concurrency, panic-DoS, FFI), `c-review`, `semgrep`, `supply-chain-risk-auditor`, `agentic-actions-auditor` (audits CI workflows that invoke AI agents), `audit-context-building`, variant analysis, fp-check false-positive verification.
  - Long skills (~11 KB avg) with rationalizations the agent must reject, mandatory gates, and verification steps — audit practice encoded as skill.
- **ComposioHQ/awesome-claude-skills, VoltAgent/awesome-agent-skills, awesomeclaude.ai** — https://github.com/ComposioHQ/awesome-claude-skills , https://github.com/VoltAgent/awesome-agent-skills , https://awesomeclaude.ai/awesome-claude-skills (accessed 2026-12-11)
  - Catalogs of 300–1000+ skills; mostly domain/business/media skills irrelevant to a systems project. Signal: volume without curation is noise; the curated engineering/security sets above are the useful subset. Third-party skills can execute arbitrary code — install selectively.
- **anthropics/skills + claude-plugins-official** — referenced via https://github.com/zhuyansen/awesome-claude-code-skills-collections audit (accessed 2026-12-11): Anthropic's own ~20 skills are the format reference and smallest curated set.

### Skill-design guidance

- **Anthropic skill-authoring best practices** — https://platform.claude.com/docs/en/agents-and-tools/agent-skills/best-practices (accessed 2026-12-11)
  - Context window is a public good: metadata (~100 tokens/skill) is always loaded; body loads on selection. Be concise; assume the model is smart — add only what it lacks (project conventions, non-obvious edge cases, exact commands).
  - Match freedom to fragility: low freedom (exact commands) for fragile operations like migrations; high freedom (heuristics) for judgment tasks like review.
  - `description` carries all triggering weight: third person, what + when ("Use when…"), specific keywords. Avoid vague descriptions.
  - Gerund naming preferred (`testing-code`); consistent naming patterns.
  - `SKILL.md` under ~500 lines; split detail into `references/`/`scripts/` loaded on demand (progressive disclosure).
  - Test skills with the models you plan to use.
- **Agent Skills spec + best practices** — https://agentskills.io/specification , https://github.com/agentskills/agentskills/blob/main/docs/skill-creation/best-practices.mdx , https://github.com/agentskills/agentskills/blob/main/docs/skill-creation/optimizing-descriptions.mdx (accessed 2026-12-11)
  - One coherent capability per skill; skills that do several things have diffuse descriptions and trigger unreliably.
  - Imperative "Use this skill when…" phrasing; concise descriptions (1024-char hard limit).
  - Skills trigger mainly for tasks needing specialized knowledge — generic one-step tasks bypass them even on perfect description match.
- **OpenAI eval guidance** — https://developers.openai.com/blog/eval-skills (accessed 2026-12-11)
  - Small prompt sets (10–20 per skill) catch regressions: explicit invocation, implicit invocation, contextual invocation, and negative controls (adjacent requests that must NOT trigger).
- **Deterministic vs non-deterministic control** — https://code.claude.com/docs/en/best-practices , https://agentpractices.dev/agent-engineering/tool-use/use-hooks-for-deterministic-control/ (accessed 2026-12-11)
  - Instructions/skills are advisory (model decides); hooks/deny rules are deterministic enforcement. Use hooks for "must always/never happen"; keep hard allow/deny in the permission system; hooks add checks on top. Review hooks from repos/plugins before enabling (they run arbitrary commands).
- **Academic** — http://arxiv.org/pdf/2607.25032 "Authoring Agent Skills: A Software-Engineering Approach" (accessed 2026-12-11): single responsibility per skill sharpens triggering; interface (frontmatter) vs implementation (body) separation is built into staged loading; skills couple to each other through shared conventions — version them like code.

## Conclusion

### Skills worth adopting for Strata (ranked by fit)

Assuming the agent-driven, docs-heavy, Rust, PR-batched process above:

1. **`debug` (systematic debugging)** — highest value. Strata's bugs are deep (tree-sitter edge cases, CFG lowering, variant/config interactions). Both obra's `systematic-debugging` and mattpocock's `diagnosing-bugs` converge on: reproduce reliably → gather evidence → hypothesize → instrument → minimal fix → regression test. Adopt a concise Strata-flavored version referencing `docs/development/testing.md`.
2. **`review` (pre-PR diff review)** — PR volume is high and mostly agent-authored; a two-axis review (repo standards + originating spec/roadmap item) before `/pr` catches doc-drift and convention breaks. Map to the existing `reviewer` subagent profile via `agent: reviewer`.
3. **`retro` (agent-environment improvement)** — uniquely aligned: Strata's agent support is itself a first-class concern (this very task). A post-session skill that proposes improvements to `.devin/`, `AGENTS.md`, hooks, and docs closes the loop the research note opened.
4. **`tdd`** — repo policy already requires tests for substantial features; a lightweight red-green-refactor skill pointing at `testing.md` and the co-located `#[cfg(test)]`/`tests/fixtures/` conventions makes the policy executable.
5. **`security-review`** — justified by domain: Strata parses untrusted source files and runs out-of-process plugins. A lean checklist (unsafe justification, secrets, untrusted-input panics/DoS, plugin trust tiers per `plugin-runtime.md`, `deny.toml`/cargo-audit already in CI) captures the Trail-of-Bits pattern at Strata scale without importing 97 skills.
6. **`frontend`** — the `agent-skills.md` Phase-1 plan item whose precondition has now arrived (8 language frontends exist). Scaffold guidance pointing at `frontend-model.md` and the nearest existing module.

Explicitly **not** adopted: `to-spec`/`to-tickets`/`wayfinder`/`triage`/`implement-spec` (issue-tracker-centric flows; Strata's queue is `implementation-roadmap.md` + GitHub issues, and the kickoff prompt already orchestrates), `domain-modeling`/`grill-with-docs` (Strata already has `glossary.md` + decision records; overlap risk), `prototype`/`wizard` (occasional value, add if a need appears), bulk awesome-lists (curation cost exceeds value; third-party skills can run arbitrary code).

### Design principles applied to Strata's skills

- **Trigger hygiene:** descriptions rewritten to third-person "Use when…" form with concrete triggers; negative cases moved into evals rather than description bloat.
- **Degrees of freedom matched:** `verify` stays low-freedom (exact commands); `audit`/`research`/`debug` stay high-freedom (judgment + canonical docs).
- **Conciseness:** bodies kept short; canonical docs remain the source of truth (links, not copies) — consistent with progressive disclosure since skills load whole-body on selection.
- **Trigger evals:** added `.devin/evals/<skill>.csv` prompt sets (explicit/implicit/negative cases) per OpenAI guidance — small, expandable.
- **Deterministic enforcement stays in hooks/permissions:** new `PostToolUse` reminder hook added for Rust edits; hard blocks remain in `block_destructive.py` + `config.json` denies.

### Additional agent-support items identified

- **`debug`, `review`, `tdd`, `retro`, `security-review`, `frontend` skills** — implemented this session.
- **PostToolUse `remind_verify` hook** — once-per-turn reminder after `.rs` edits to run fmt/tests before commit (advisory context, not a block).
- **Skill evals** — `.devin/evals/` CSVs; run manually or in CI later.
- **Deferred (unchanged):** `.agents/skills/` portability, nested per-crate `AGENTS.md`, dogfooding `strata` facts, MCP exposure, `environment.yaml` cloud verification, `concept`/`analysis` scaffold skills (add when those workflows repeat).

## Caveats and limitations

- Ecosystem findings are snapshots (2026-12-11); skill repos churn fast. Catalog counts are marketing-adjacent; the curated shortlists above are the reliable signal.
- mattpocock/obra skills are written for Claude Code; frontmatter fields differ slightly across agents (`disable-model-invocation`, `agents/openai.yaml`). Strata's skills target the Agent Skills spec + Devin CLI, which both support `triggers`.
- Trail of Bits skills are long and assume their plugin subagent structure; only the *checklist patterns* were adapted, not the files.
- Trigger evals are unexecuted — they are a format + starter sets, not measured pass rates.
- More skills ≠ better: each skill costs ~100 tokens of always-loaded metadata and risks trigger collisions; additions should stay evidence-driven per `agent-skills.md` principle 3.

## Assumptions

- Development remains agent-driven with human review at PR boundaries.
- Strata's own docs (not third-party skill bodies) remain canonical — external skills inform *patterns*, never copied content.
- The Agent Skills open standard keeps `.agents/skills/` + `SKILL.md` portable across Devin/Codex/Copilot.

## Project consequence

- Implemented: 6 new skills (`debug`, `review`, `tdd`, `retro`, `security-review`, `frontend`), description upgrades on the original 8, `.devin/evals/` trigger-eval CSVs, `PostToolUse` `remind_verify.py` hook, and doc updates (`agent-skills.md`, `repository-map.md`, `project-status.md`).
- `agent-skills.md` gains a "Design principles adopted" note and updated inventory.
- Revisit trigger evals if skills misfire in practice; consider `.agents/skills/` if non-Devin agents join.

## Date

2026-12-11

## Related decisions

- [`agent-development-support.md`](agent-development-support.md) — prior support assessment this extends
- [`../decisions/plugin-runtime.md`](../decisions/plugin-runtime.md) — trust tiers referenced by `security-review`
- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)

## Related documentation

- [`../development/agent-skills.md`](../development/agent-skills.md)
- [`../development/testing.md`](../development/testing.md)
- [`../architecture/frontend-model.md`](../architecture/frontend-model.md)
