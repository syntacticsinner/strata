# Repository Map

This document provides an atlas of the repository's directories and subsystems. As the repository grows, this will serve as a navigable index to important files and their roles.

**Current status:** This repository is empty. This document is a template for future use.

## Intended structure

When implementation begins, the repository is expected to contain:

```
strata/
├── README.md              # Project overview and quick start
├── AGENTS.md              # Instructions for AI agents
├── .devin/skills/         # Agent skills (SKILL.md workflows, proposed)
├── docs/                  # Documentation (this directory)
│   ├── project-status.md  # Current state and maturity
│   ├── repository-map.md  # This file
│   ├── architecture/      # Architecture documentation
│   ├── development/       # Development process and guidance
│   ├── decisions/         # Architectural decision records
│   ├── audits/            # Audit program and findings
│   ├── research/          # Research notes
│   ├── glossary.md        # Terminology
│   └── risks-and-unknowns.md  # Risks and open questions
├── core/                  # Rust core platform (proposed)
├── frontends/             # Language frontends (proposed)
├── analysis/              # Analysis engines (proposed)
├── storage/               # Storage clients and adapters (proposed)
├── concepts/              # Concept definitions (proposed)
├── cli/                   # Command-line interface (proposed)
├── language-server/       # LSP implementation (proposed)
├── plugins/               # Plugin system and plugins (proposed)
├── tests/                 # Test suites and fixtures (proposed)
├── corpus/                # Real-project test corpus (proposed)
└── tools/                 # Utility tools and scripts (proposed)
```

## How to use this document

When this repository has code, this document should be updated to include:

### For each significant subsystem

- **Purpose and scope:** What this subsystem does and doesn't do
- **Important paths:** Key directories and entry points
- **Important symbols:** Main types, functions, or modules
- **Inputs and outputs:** What data flows in and out
- **Dependencies:** What this subsystem depends on
- **Dependents:** What depends on this subsystem
- **Configuration:** Relevant configuration files or options
- **Tests:** Where tests for this subsystem live
- **Current maturity:** Implemented, partial, experimental, proposed, or unknown
- **Known limitations:** Gaps or constraints
- **Related documentation:** Links to architecture docs, decision records, etc.
- **Owner (if verified):** Only if ownership is explicitly documented

### Guidelines

- Keep this an efficient index. Do not attempt to explain every function.
- Include enough file- and symbol-level pointers that an agent can find relevant implementation without searching blindly.
- Update this document when a subsystem is added, removed, or materially changed.
- Use links to architecture docs and decision records rather than duplicating information.

## Update trigger

Update this document when:
- A new major subsystem is added
- An existing subsystem is restructured or moved
- A subsystem's purpose or scope changes materially
- Important entry points or interfaces change

## Last updated

2026-12-06 (template created; repository is empty)
