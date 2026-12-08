# Strata Documentation

This directory contains detailed documentation for the Strata project. For a quick orientation, start with the root [`README.md`](../README.md).

## Documentation index

### Getting oriented

- [`../README.md`](../README.md) — Project overview and quick start
- [`../AGENTS.md`](../AGENTS.md) — Concise instructions for AI agents
- [`project-status.md`](project-status.md) — Current state, maturity, and known gaps
- [`repository-map.md`](repository-map.md) — Directory and subsystem atlas

### Architecture

- [`architecture/overview.md`](architecture/overview.md) — High-level architecture and technical direction
- [`architecture/representations.md`](architecture/representations.md) — Multiple representations and their relationships
- [`architecture/frontend-model.md`](architecture/frontend-model.md) — Language frontend tiers and integration strategy
- [`architecture/storage-and-query.md`](architecture/storage-and-query.md) — Storage architecture and query APIs
- [`architecture/analysis-engines.md`](architecture/analysis-engines.md) — Analysis engine portfolio and orchestration
- [`architecture/concepts.md`](architecture/concepts.md) — Higher-level concept system
- [`architecture/cross-language.md`](architecture/cross-language.md) — Cross-language workflow and boundary modeling
- [`architecture/payload-catalog.md`](architecture/payload-catalog.md) — Versioned JSON payload schemas (CLI `--json`, exports, plugins)

### Development

- [`development/lifecycle.md`](development/lifecycle.md) — Development lifecycle and process
- [`development/implementation-planning.md`](development/implementation-planning.md) — How to plan implementation tasks
- [`development/implementation-roadmap.md`](development/implementation-roadmap.md) — Suggested implementation sequence
- [`development/testing.md`](development/testing.md) — Testing expectations and strategies
- [`development/research-protocol.md`](development/research-protocol.md) — How to conduct and record research
- [`development/handoff-template.md`](development/handoff-template.md) — Template for agent handoffs

### Planning

- [`planning/README.md`](planning/README.md) — Forward-looking near/mid/long-term planning layer
- [`planning/master-plan.md`](planning/master-plan.md) — Cross-horizon sequencing and principles
- [`planning/near-term-phase-2.md`](planning/near-term-phase-2.md) — Detailed Phase 2 expansion plan
- [`planning/mid-term-phase-3-4.md`](planning/mid-term-phase-3-4.md) — Phases 3–4 editor/UI, corpus, scale, and hardening plan
- [`planning/long-term-vision.md`](planning/long-term-vision.md) — Ambitious long-term platform directions
- [`planning/integration-contracts.md`](planning/integration-contracts.md) — Contracts required across horizons
- [`planning/research-backlog.md`](planning/research-backlog.md) — Open external research questions

### Decisions

- [`decisions/README.md`](decisions/README.md) — Decision record index and format
- [`decisions/core-platform-language.md`](decisions/core-platform-language.md) — Decision to use Rust for the core platform
- [`decisions/no-universal-ir.md`](decisions/no-universal-ir.md) — Decision to use multiple representations instead of a single universal IR
- [`decisions/evidence-first.md`](decisions/evidence-first.md) — Decision to make evidence, provenance, and uncertainty first-class
- [`decisions/canonical-semantic-model.md`](decisions/canonical-semantic-model.md) — Canonical language semantic model schema
- [`decisions/variant-dimension.md`](decisions/variant-dimension.md) — Variant/configuration dimension for facts
- [`decisions/branching-strategy.md`](decisions/branching-strategy.md) — Branching strategy and git workflow
- [`decisions/project-type.md`](decisions/project-type.md) — Project type and Cargo workspace layout
- [`decisions/sample-project.md`](decisions/sample-project.md) — Sample project for the Phase 1 vertical slice
- [`decisions/per-project-config-file.md`](decisions/per-project-config-file.md) — Per-project `strata.toml` configuration

### Audits

- [`audits/README.md`](audits/README.md) — Audit program overview
- [`audits/audit-scales.md`](audits/audit-scales.md) — When to use each audit scale
- [`audits/audit-types.md`](audits/audit-types.md) — Audit types and their purposes
- [`audits/audit-template.md`](audits/audit-template.md) — Template for conducting audits
- [`audits/finding-format.md`](audits/finding-format.md) — Format for recording findings
- [`audits/findings-index.md`](audits/findings-index.md) — Tracked findings and resolution status

### Research

- [`research/README.md`](research/README.md) — Research notes index
- [Individual research notes](research/) — Durable research on specific questions

### Reports

- [`reports/README.md`](reports/README.md) — Agent and project reports index
- [`reports/kickoff-report.md`](reports/kickoff-report.md) — Documentation kickoff mission report

### Reference

- [`glossary.md`](glossary.md) — Project terminology
- [`risks-and-unknowns.md`](risks-and-unknowns.md) — Material risks and open questions

## Documentation principles

1. **Inspect before documenting:** Base descriptions on inspected evidence, not assumptions
2. **Separate implemented from proposed:** Clearly label current state vs. intended direction
3. **Keep one canonical location:** Link to information rather than copying it
4. **Record evidence and uncertainty:** Point to repository paths and mark unverified claims
5. **Make documents maintainable:** Include update triggers so docs change when code changes

## Update triggers

Documentation should be updated when:

- A subsystem changes materially → update its repository-map or architecture entry
- A public interface or data model changes → update its contract documentation and relevant decision record
- A new build or test command is verified → update the developer guide
- An audit finds a significant gap → update the findings index
- A decision is accepted or superseded → update the decision index and relevant guidance

## Last verified

This documentation structure was created on 2026-12-06 and updated on 2026-12-08. The repository now contains the Phase 1 vertical slice and early Phase 2 increments; use [`project-status.md`](project-status.md) for the current implementation state.
