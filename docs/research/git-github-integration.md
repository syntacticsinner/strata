# Git and GitHub Integration Research

## Question

How should Strata integrate git, GitHub CLI (gh), CI/CD, and release workflows to become a proper open source project?

## Context

The user has configured git and GitHub CLI (gh) and wants Strata to become a proper open source project with branches, releases, CI jobs, changelog, etc. This research will inform the project's development workflow, CI/CD setup, and release process.

## Sources

### Open source project best practices

**Source:** 10up Open Source Best Practices, mrahhal/release-cycle, compass.executablebooks.org

**Date accessed:** 2026-12-06

**Key findings:**
- Use `main` or `master` as the primary development branch
- Protect the main branch with PR reviews and status checks
- Use feature branches for all work
- Merge feature branches via pull requests
- Follow Semantic Versioning (SemVer 2.0.0)
- Use Keep a Changelog format for CHANGELOG.md
- Use GitHub Releases for releases
- Use Conventional Commits for automatic changelog generation
- Automate releases via GitHub Actions

### GitHub CLI usage

**Source:** GitHub CLI mastery blog post, skills.rest, agent-tools

**Date accessed:** 2026-12-06

**Key findings:**
- `gh` is a GitHub client, not a git plugin - handles issues, PRs, reviews, releases, Actions
- Use `gh issue create --template` for consistent issue filing
- Use `gh pr create` with templates for consistent PRs
- `gh` can trigger workflows, view logs, and interact with GitHub API
- `gh` is preinstalled on GitHub Actions runners
- Conventional commits can be enforced with gh workflows
- Extensions exist for specialized workflows (gh-aw for agentic workflows)

### Rust CI/CD best practices

**Source:** Cargo Book CI guide, Rust Project Primer, GitHub Actions Rust tutorial

**Date accessed:** 2026-12-06

**Key findings:**
- Use `dtolnay/rust-toolchain` action for toolchain installation (faster than rustup)
- Use `Swatinem/rust-cache@v2` for caching build artifacts (cuts build time by 50-80%)
- Use `taiki-e/install-action@v2` for cargo subcommands (cargo-nextest, cargo-hack, etc.)
- Test across multiple Rust versions if needed (stable, beta, nightly, MSRV)
- Use `clippy -D warnings` to fail on warnings
- Run `cargo build` and `cargo test` in CI
- Consider dependency verification jobs
- Use matrix strategy for multiple platforms/versions

### Automated release tools

**Source:** release-plz, semantic-release-action/rust, rust-automated-cicd-template, grubble

**Date accessed:** 2026-12-06

**Key findings:**
- **release-plz:** Rust-specific tool that automates CHANGELOG generation, GitHub releases, crates.io publishing, version bumps. Uses Conventional Commits and cargo-semver-checks. Works via GitHub Action or CLI.
- **semantic-release-action/rust:** Opinionated reusable GitHub Actions for Rust CI/CD. Provides CI and release binary workflows.
- **rust-automated-cicd-template:** Comprehensive template with separate workflows for build, test, clippy, fmt, coverage, semver, release, publish, changelog, dependabot.
- **grubble:** Automatic semantic versioning from conventional commits. Works with AI-generated commits. Supports Rust, Node, Python presets.

**Recommended:** release-plz appears to be the most Rust-focused and actively maintained option.

## Conclusion

### Recommended approach for Strata

1. **Branching strategy:**
   - Use `main` as the primary development branch
   - Protect main with PR reviews and CI checks
   - Use feature branches (`feature/`, `fix/`, `docs/` prefixes)
   - No long-lived branches other than main

2. **Commit convention:**
   - Use Conventional Commits format
   - Types: feat, fix, docs, refactor, test, chore, ci, build, style, perf
   - Breaking changes marked with `!` or `BREAKING CHANGE:` footer
   - Enforce via commit hooks or CI checks

3. **CI/CD setup:**
   - Use GitHub Actions
   - Workflows:
     - `ci.yml`: Build, test, clippy, fmt check on every PR
     - `release.yml`: Automated release via release-plz
     - `audit.yml`: Periodic security audits
   - Use dtolnay/rust-toolchain for toolchain
   - Use Swatinem/rust-cache for caching
   - Test on Linux (primary), macOS, Windows (if needed)

4. **Release process:**
   - Use release-plz for automated releases
   - SemVer versioning (v0.x.x for pre-1.0, v1.x.x+ for stable)
   - release-plz creates Release PR with:
     - CHANGELOG.md updates
     - Cargo.toml version bumps
     - Cargo.lock updates
   - Merging Release PR triggers:
     - Git tag creation
     - GitHub release creation
     - crates.io publishing (when ready)

5. **GitHub CLI integration:**
   - Document gh commands for common workflows in AGENTS.md
   - Create issue templates (.github/ISSUE_TEMPLATE/)
   - Create PR templates (.github/PULL_REQUEST_TEMPLATE.md)
   - Use gh in workflows for GitHub API calls
   - Consider gh extensions for specialized tasks (if needed)

6. **Changelog:**
   - Use Keep a Changelog format
   - Maintain CHANGELOG.md in repository root
   - Auto-generated by release-plz from Conventional Commits
   - Manual edits for release notes that need more context

7. **Dependabot:**
   - Enable Dependabot for dependency updates
   - Group minor/patch updates
   - Auto-merge non-breaking updates (optional, with care)

8. **Branch protection:**
   - Require PR reviews before merging to main
   - Require CI checks to pass before merging
   - Require conversation resolution
   - Restrict who can push to main

## Caveats and limitations

- **Pre-1.0 flexibility:** Before 1.0.0, minor version changes can include breaking changes, but they should still be marked with `!` or `BREAKING CHANGE:`
- **Release automation complexity:** release-plz is powerful but adds complexity. May need to adjust workflow based on project needs.
- **CI costs:** Multiple matrix jobs increase CI costs. Start with Linux-only, add others if needed.
- **Dependency verification:** Optional but recommended. Adds CI time.

## Assumptions

- Project will use Rust as the primary language (per proposed decision)
- Project will publish to crates.io eventually (not immediately)
- Project values automated releases to reduce manual overhead
- Project values consistent workflows through templates and conventions

## Project consequence

This research will inform:
- CI/CD workflow design
- Release process automation
- GitHub CLI integration in agent workflows
- Branching and commit conventions
- Documentation updates for development workflow

## Date

2026-12-06

## Related decisions

- [x] Create decision record: Branching strategy and CI/CD approach — covered by existing AGENTS.md workflow + `decisions/release-process.md`
- [x] Create decision record: Release automation tool selection — [`../decisions/release-process.md`](../decisions/release-process.md) (release-plz, `git_only` mode)
- [x] Create decision record: Conventional commits adoption — enforced via `amannn/action-semantic-pull-request` in `ci.yml`; see `decisions/release-process.md`
