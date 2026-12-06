# Git and GitHub Integration Implementation Plan

## Purpose

This plan outlines how to integrate git, GitHub CLI (gh), CI/CD, and release workflows into Strata to make it a proper open source project.

## Implementation phases

### Phase 1: Git and GitHub basics (immediate)

**Goal:** Establish basic git configuration and GitHub repository structure.

**Tasks:**
1. Initialize git repository (if not already done)
2. Create `.gitignore` for Rust project
3. Create `.github/` directory structure
4. Create issue templates
5. Create PR template
6. Update AGENTS.md with GitHub CLI usage guidance
7. Create decision record for branching strategy

**Deliverables:**
- Initialized git repository
- `.gitignore` file
- `.github/ISSUE_TEMPLATE/` with templates
- `.github/PULL_REQUEST_TEMPLATE.md`
- Updated AGENTS.md
- Decision record: Branching strategy

**Estimated effort:** Small (1-2 hours)

---

### Phase 2: CI/CD foundation (before first code)

**Goal:** Set up basic CI that will run on first code commit.

**Tasks:**
1. Create `.github/workflows/ci.yml` with:
   - Rust toolchain installation (dtolnay/rust-toolchain)
   - Build cache (Swatinem/rust-cache)
   - cargo build
   - cargo test
   - cargo clippy (with -D warnings)
   - cargo fmt check
2. Create decision record for CI/CD approach
3. Update implementation roadmap to include CI setup
4. Update AGENTS.md with CI workflow guidance

**Deliverables:**
- `.github/workflows/ci.yml`
- Decision record: CI/CD approach
- Updated implementation roadmap
- Updated AGENTS.md

**Estimated effort:** Small (2-3 hours)

---

### Phase 3: Release automation (when first release is needed)

**Goal:** Set up automated release process with release-plz.

**Tasks:**
1. Add release-plz configuration
2. Create `.github/workflows/release.yml`
3. Create CHANGELOG.md
4. Configure release-plz for SemVer
5. Create decision record for release automation
6. Update AGENTS.md with release workflow guidance
7. Update project-status.md with release capability

**Deliverables:**
- `release-plz.toml` or equivalent config
- `.github/workflows/release.yml`
- `CHANGELOG.md`
- Decision record: Release automation
- Updated documentation

**Estimated effort:** Medium (3-4 hours)

**Note:** Defer this until the project has its first release-worthy code.

---

### Phase 4: GitHub CLI integration in agent workflows (ongoing)

**Goal:** Integrate gh commands into agent workflows for efficiency.

**Tasks:**
1. Document gh commands for common operations in AGENTS.md
2. Create helper scripts or documentation for:
   - Creating issues from templates
   - Creating PRs with proper templates
   - Linking commits to issues
   - Viewing CI status
3. Consider creating gh extensions if needed for Strata-specific workflows

**Deliverables:**
- Updated AGENTS.md with gh command examples
- Optional: gh extension for Strata workflows

**Estimated effort:** Small (1-2 hours)

---

### Phase 5: Advanced CI (when needed)

**Goal:** Add advanced CI features as the project grows.

**Tasks:**
1. Add coverage reporting (optional)
2. Add security auditing (cargo-audit)
3. Add dependency checking (cargo-deny)
4. Add matrix testing for multiple Rust versions
5. Add platform testing (macOS, Windows)
6. Add Dependabot configuration

**Deliverables:**
- Additional CI workflows as needed
- Dependabot configuration

**Estimated effort:** Medium (varies by features added)

**Note:** Add these incrementally as needed, not all at once.

---

## Detailed task breakdown

### Phase 1 tasks

#### Task 1.1: Initialize git repository
```bash
git init
git add .
git commit -m "chore: initialize repository with documentation"
```

#### Task 1.2: Create .gitignore
Standard Rust .gitignore including:
- target/
- Cargo.lock (for libraries, not binaries - decide based on project type)
- .DS_Store
- IDE files (.vscode/, .idea/)
- OS files (Thumbs.db, etc.)

#### Task 1.3: Create .github/ directory structure
```
.github/
├── ISSUE_TEMPLATE/
│   ├── bug_report.yml
│   ├── feature_request.yml
│   └── documentation.yml
├── PULL_REQUEST_TEMPLATE.md
└── workflows/
    └── (empty for now)
```

#### Task 1.4: Create issue templates
Use GitHub's template format with:
- bug_report.yml: Fields for reproduction steps, expected behavior, actual behavior
- feature_request.yml: Fields for motivation, proposed solution, alternatives
- documentation.yml: Fields for what needs documentation, where

#### Task 1.5: Create PR template
Include sections for:
- Description
- Type of change (feat, fix, docs, etc.)
- Related issues
- Testing done
- Checklist (tests pass, docs updated, etc.)

#### Task 1.6: Update AGENTS.md
Add section on GitHub CLI usage:
- Creating issues from templates
- Creating PRs
- Linking commits to issues
- Viewing CI status

#### Task 1.7: Create decision record
Document:
- Branching strategy (main as primary, feature branches)
- Commit convention (Conventional Commits)
- Merge strategy (squash-merge recommended)

---

### Phase 2 tasks

#### Task 2.1: Create ci.yml workflow
```yaml
name: CI

on:
  pull_request:
  push:
    branches: [main]

jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
      - uses: Swatinem/rust-cache@v2
      - run: cargo build
      - run: cargo test
      - run: cargo clippy -D warnings
      - run: cargo fmt --check
```

#### Task 2.2: Create decision record
Document:
- Tool choices (dtolnay/rust-toolchain, Swatinem/rust-cache)
- CI scope (build, test, clippy, fmt)
- Platform strategy (start with Linux, add others later)

#### Task 2.3: Update implementation roadmap
Add Phase 0.2: CI/CD foundation

#### Task 2.4: Update AGENTS.md
Add guidance on:
- Running CI locally before pushing
- Interpreting CI failures
- Fixing CI issues

---

### Phase 3 tasks

#### Task 3.1: Add release-plz configuration
```toml
[config]
default_registries = ["crates.io"]

[changelog]
path = "CHANGELOG.md"

# Additional release-plz configuration
```

#### Task 3.2: Create release.yml workflow
Use release-plz GitHub Action or custom workflow

#### Task 3.3: Create CHANGELOG.md
Initial template:
```markdown
# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Initial project structure
```

#### Task 3.4: Configure SemVer
Document versioning strategy:
- v0.x.x for pre-1.0 (breaking changes allowed in minor)
- v1.x.x+ for stable (SemVer strict)

#### Task 3.5: Create decision record
Document:
- Tool choice (release-plz)
- Release process (Release PR → merge → tag → publish)
- Versioning strategy

#### Task 3.6: Update AGENTS.md
Add release workflow guidance

#### Task 3.7: Update project-status.md
Note release capability as implemented

---

## Risk mitigation

**Risk:** CI/CD setup might be too complex for initial phase.
**Mitigation:** Start with minimal CI (build, test only). Add clippy, fmt, caching later.

**Risk:** Release automation might be overkill for early development.
**Mitigation:** Defer Phase 3 until first release is needed. Use manual tagging for early versions.

**Risk:** Conventional commits might be burdensome.
**Mitigation:** Use commit-msg hook for enforcement but allow override. Document the benefits.

**Risk:** GitHub CLI might not be used by all contributors.
**Mitigation:** Document both gh commands and web UI alternatives. gh is optional for contributors.

## Dependencies

- Phase 1: None (can start immediately)
- Phase 2: Phase 1 (need git repository)
- Phase 3: Phase 2 (need CI to ensure quality before release)
- Phase 4: Phase 1 (need gh integration basics)
- Phase 5: Phase 2 (need CI foundation)

## Success criteria

**Phase 1 success:**
- Git repository initialized
- Templates in place
- AGENTS.md updated
- Decision record created

**Phase 2 success:**
- CI runs on every PR
- CI catches build failures, test failures, lint issues
- Documentation updated

**Phase 3 success:**
- Release PR can be created
- Merging Release PR creates tag and GitHub release
- CHANGELOG.md is updated automatically

**Phase 4 success:**
- Agents can use gh for common operations
- gh usage is documented

**Phase 5 success:**
- Additional CI features work as intended
- Project has comprehensive quality checks

## Open questions

1. **Project type:** Will Strata be a library (crate) or binary? This affects .gitignore (Cargo.lock) and release process (crates.io publishing).
2. **Initial release timeline:** When will the first release be? This affects when to implement Phase 3.
3. **Team size:** Will there be multiple contributors? This affects branch protection rules and review requirements.
4. **Platform support:** Does Strata need to work on macOS/Windows from the start? This affects CI matrix.

## Related documentation

- Research note: [`git-github-integration.md`](git-github-integration.md)
- Implementation roadmap: [`../development/implementation-roadmap.md`](../development/implementation-roadmap.md)
- AGENTS.md: [`../../AGENTS.md`](../../AGENTS.md)

## Date

2026-12-06
