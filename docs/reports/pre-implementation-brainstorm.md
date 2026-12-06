# Pre-Implementation Brainstorm

**Date:** 2026-12-06
**Purpose:** Identify any tasks remaining before starting code implementation

## What we have ✓

### Documentation
- ✓ Comprehensive architecture documentation
- ✓ Development lifecycle and processes
- ✓ Decision record system with initial decisions
- ✓ Audit program and templates
- ✓ Research notes structure
- ✓ Glossary and risks/unknowns
- ✓ Repository map template

### Git and GitHub workflow
- ✓ Branching strategy decision (main + feature branches)
- ✓ Conventional commits convention
- ✓ Issue templates (bug, feature, documentation)
- ✓ PR template with checklist
- ✓ GitHub CLI (gh) usage guidance
- ✓ Research on CI/CD and release automation

### Planning
- ✓ Implementation roadmap (Phases 0-4)
- ✓ Git/GitHub integration plan (5 phases)
- ✓ Task planning template
- ✓ Handoff template

## What might be missing before implementation

### Critical (should decide before or with first code)

1. **License decision**
   - **Current:** README says "[To be determined]"
   - **Why needed:** License affects how others can use, modify, and distribute the code
   - **Options:** MIT, Apache-2.0, GPL-3.0, BSD-3-Clause, etc.
   - **Recommendation:** MIT or Apache-2.0 for maximum compatibility
   - **Effort:** 5 minutes to choose and add LICENSE file

2. **CONTRIBUTING.md for humans**
   - **Current:** We have AGENTS.md for AI agents, but no guide for human contributors
   - **Why needed:** Human contributors need different guidance (how to set up dev environment, how to run tests, etc.)
   - **Content:** Development setup, coding standards, how to contribute
   - **Effort:** 30-60 minutes to draft

3. **Sample project selection (for vertical slice)**
   - **Current:** Implementation roadmap says "Choose a sample project" but no decision made
   - **Why needed:** The vertical slice needs a concrete project to work against
   - **Considerations:** Multiple languages, build system, generated code, nontrivial workflow
   - **Options:** A real open source project or a synthetic test project
   - **Effort:** 1-2 hours to evaluate and choose

4. **Project type decision: Library vs Binary**
   - **Current:** Not explicitly decided
   - **Why needed:** Affects .gitignore (Cargo.lock), release process (crates.io), packaging
   - **Impact:** Library → publish to crates.io; Binary → distribute executables
   - **Recommendation:** Likely both (library + CLI tool)
   - **Effort:** 15 minutes to decide and document

### Important but can be done alongside first code

5. **Git repository initialization**
   - **Current:** Not initialized (user has git configured but repo not init'd)
   - **Why needed:** Need to commit the documentation foundation
   - **Effort:** 5 minutes (git init, git add, git commit)

6. **Initial README badge placeholders**
   - **Current:** No badges
   - **Why needed:** Shows build status, coverage, etc. once CI runs
   - **Options:** Build status, crates.io version, license badge
   - **Effort:** 10 minutes (can add after CI is set up)

7. **Editor configuration**
   - **Current:** None
   - **Why needed:** Consistent formatting across contributors
   - **Options:** .editorconfig, .vscode/settings.json
   - **Effort:** 15 minutes

8. **Pre-commit hooks (optional)**
   - **Current:** None
   - **Why needed:** Enforce conventional commits, formatting, etc. locally
   - **Options:** Conventional commits hook, rustfmt hook
   - **Effort:** 30 minutes (optional, can add later)

### Nice to have but can wait

9. **Code of Conduct**
   - **Why needed:** Standard for open source projects
   - **When:** Before first external contributor
   - **Effort:** 15 minutes (use standard template)

10. **Security policy**
    - **Why needed:** For reporting security vulnerabilities
    - **When:** Before first release
    - **Effort:** 15 minutes (use GitHub security advisories)

11. **GitHub Projects for work tracking**
    - **Why needed:** Visual tracking of tasks and milestones
    - **When:** When team size grows beyond 1-2 people
    - **Effort:** 30 minutes

12. **CLA (Contributor License Agreement)**
    - **Why needed:** Legal protection for larger projects
    - **When:** Probably not needed for early stage
    - **Effort:** Significant (legal review needed)

13. **Funding/sponsorship setup**
    - **Why needed:** If project seeks financial support
    - **When:** When project has users and maintainers
    - **Effort:** 30 minutes

14. **Website or docs site**
    - **Why needed:** Better documentation presentation
    - **When:** When docs become extensive
    - **Effort:** Significant (can use GitHub Pages later)

## Recommended order

### Before first code commit (do now)
1. **Choose and add license** (5 min)
2. **Initialize git repo and commit documentation** (5 min)
3. **Decide project type: library vs binary** (15 min)
4. **Create CONTRIBUTING.md for humans** (30-60 min)

### With first code (Phase 0.1)
5. **Add editor configuration** (15 min)
6. **Initialize Cargo workspace** (this is Phase 0.1 itself)

### After first code but before CI
7. **Add README badge placeholders** (10 min)

### Before first external contributor
8. **Add Code of Conduct** (15 min)
9. **Add Security policy** (15 min)

### Before first release
10. **Choose sample project for vertical slice** (1-2 hours)

### Optional/later
11. Pre-commit hooks
12. GitHub Projects
13. Funding/sponsorship
14. Website/docs site

## Sample project selection research

The vertical slice requires a sample project with:
- At least two programming languages
- A build system with configuration
- Generated code or schemas
- A nontrivial workflow spanning components

**Candidate approaches:**

**Option A: Use a real open source project**
- **Pros:** Real-world complexity, actual bugs to find
- **Cons:** May be too complex initially, external dependency
- **Examples:**
  - A web app with backend (Rust/Go) + frontend (TypeScript/JavaScript)
  - A data pipeline with Python + SQL + config files
  - A CLI tool with Rust + shell scripts + Makefile

**Option B: Create a synthetic test project**
- **Pros:** Controlled complexity, can design for specific needs
- **Cons:** May not reflect real-world complexity
- **Examples:**
  - Multi-language calculator (Rust core + Python plugin)
  - Config processor (YAML config → generated Rust code → Python scripts)

**Option C: Use the Strata project itself**
- **Pros:** Dogfooding, no external dependency
- **Cons:** Chicken-and-egg (need Strata to analyze Strata)
- **Feasibility:** Only after Strata has basic functionality

**Recommendation:** Start with Option B (synthetic test project) for the vertical slice. It allows controlled complexity to validate the architecture without external dependencies. Later, use Option A (real projects) for corpus testing.

## Project type recommendation

**Recommendation:** Hybrid - both library and CLI tool

**Rationale:**
- **Library:** Core functionality as a Rust crate for use by other tools
- **CLI:** Command-line interface for human interaction and standalone use
- **Pattern:** Many successful projects follow this (ripgrep, bat, etc.)

**Implications:**
- `.gitignore`: Keep `Cargo.lock` (binary needs it, library consumers generate their own)
- `Cargo.toml`: Workspace with both library and binary crates
- Release process: Publish both to crates.io and GitHub releases
- Documentation: Document both library API and CLI usage

## Next actions

**Immediate (can do now without user input):**
1. Choose license (recommend MIT or Apache-2.0)
2. Initialize git repository
3. Commit documentation foundation
4. Create LICENSE file
5. Draft CONTRIBUTING.md
6. Document project type decision

**Requires user decision:**
1. Final license choice
2. Sample project selection (when ready for vertical slice)

**Can defer:**
- Everything else listed under "Nice to have"

## Conclusion

The repository is in very good shape for starting implementation. The critical missing pieces are:
1. **License** - quick decision
2. **Git initialization** - quick action
3. **CONTRIBUTING.md** - moderate effort
4. **Project type decision** - quick decision

All other items can be added incrementally as the project grows. The documentation foundation is excellent and the workflow is well-defined.

**Recommendation:** Complete the 4 critical items above, then proceed with Phase 0.1 (Cargo workspace setup).
