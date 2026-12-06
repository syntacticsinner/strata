# Decision: Branching Strategy and Git Workflow

**Status:** Accepted
**Date:** 2026-12-06

## Context and forces

Strata is an open source project that needs a clear branching strategy to support:
- Multiple contributors working in parallel
- Code review before merging
- CI/CD integration
- Release management
- Clear history

The project uses GitHub as its hosting platform and GitHub CLI (gh) for automation.

## Decision

### Branching model

**Primary branch:** `main`
- This is the source of truth
- Always contains code for the next potential release
- Should be in a stable state
- Protected: requires PR reviews and CI checks before merging

**Feature branches:**
- Use prefixes: `feature/`, `fix/`, `docs/`, `refactor/`, `test/`, `chore/`
- Format: `prefix/description` (e.g., `feature/python-frontend`, `fix/parser-crash`)
- Branch off `main`
- Merge back to `main` via PR
- Delete after merge

**No long-lived branches:**
- Only `main` is long-lived
- All other branches are temporary
- Release versions are marked by tags, not branches

### Commit convention

**Format:** Conventional Commits
```
type(scope): description

[optional body]

[optional footer(s)]
```

**Types:**
- `feat`: New user-facing feature
- `fix`: User-facing bug fix
- `docs`: Documentation only
- `refactor`: Code change that is neither fix nor feat
- `test`: Test-only changes
- `chore`: Tooling, dependencies, housekeeping
- `ci`: CI/CD configuration
- `build`: Build system, packaging
- `style`: Whitespace, formatting
- `perf`: Performance improvement

**Breaking changes:**
- Add `!` after type: `feat!: breaking API change`
- Or add `BREAKING CHANGE:` footer

**Scope:** Optional, specifies the affected area (e.g., `feat(frontend): add Python parser`)

**Examples:**
```
feat(frontend): add Python frontend Tier 1 support
fix(parser): handle deeply nested structures safely
docs(readme): update installation instructions
chore(deps): upgrade to Rust 1.75.0
```

### Merge strategy

**Recommended:** Squash-merge
- PR title must follow conventional-commit format (becomes the single commit)
- Individual commits in PR don't affect changelog
- Clean history on main branch

**Alternative:** Merge commit
- All commits in PR are preserved
- Useful if commit history within PR is meaningful

### Issue and PR linking

**Closing issues automatically:**
Include issue reference in commit message or PR description:
- `fix: handle edge case (#123)` — closes issue #123 when merged
- PR description: "Closes #123"

**Related issues:**
Use "Related to #123" to reference without closing

## Alternatives considered

### Alternative 1: Git Flow (main + develop branches)

**Pros:**
- Separates development from release
- Clear release preparation phase

**Cons:**
- More complex than needed for most projects
- Additional branch management overhead
- Can delay integration
- Conflicts are harder to resolve

**Rejected:** Too complex for Strata's current needs. Main branch workflow is simpler and sufficient.

### Alternative 2: Trunk-based development

**Pros:**
- Fastest integration
- No branch management
- Continuous deployment friendly

**Cons:**
- Requires very strong CI/CD
- Requires ability to roll back quickly
- Less flexibility for incomplete features
- Harder for open source with multiple contributors

**Rejected:** Too aggressive for an open source project with potentially distributed contributors. Feature branches allow for better code review and isolation.

### Alternative 3: No conventional commits

**Pros:**
- No additional overhead
- Commit messages can be any format

**Cons:**
- Cannot automate changelog generation
- Inconsistent commit history
- Harder to understand what changed
- Cannot automatically determine version bumps

**Rejected:** Conventional commits enable automation (changelog, versioning) and provide a consistent history.

## Consequences and trade-offs

### Positive consequences

- **Clear workflow:** Everyone knows how to branch and merge
- **Clean history:** Squash-merge keeps main branch history clean
- **Automation:** Conventional commits enable automated changelog and versioning
- **Code review:** PR-based workflow ensures all code is reviewed
- **CI integration:** Protected branch ensures CI runs before merging
- **Flexibility:** Feature branches allow parallel work without conflicts

### Negative consequences

- **Branch management overhead:** Need to create and delete branches
- **PR overhead:** Every change requires a PR (slower than direct push)
- **Commit message discipline:** Must follow conventional commit format
- **Merge conflicts:** Parallel work can create conflicts (need to resolve)

### Trade-offs

- Accepting branch management overhead in exchange for code review and isolation
- Accepting PR overhead in exchange for quality control
- Accepting commit message discipline in exchange for automation

## Evidence or research links

- Research note: [`../research/git-github-integration.md`](../research/git-github-integration.md)
- GitHub open source best practices
- Conventional Commits specification
- Keep a Changelog format

## Assumptions and conditions

### Assumptions

- GitHub will be the hosting platform
- GitHub CLI (gh) is available for contributors
- CI/CD will be integrated with GitHub Actions
- The project will use automated releases

### Conditions for revisiting

- If the project grows very large and trunk-based development becomes necessary
- If GitHub is no longer the hosting platform
- If the team strongly prefers a different workflow
- If automated releases are abandoned

## Related decisions

- [`core-platform-language.md`](core-platform-language.md) — Rust core platform (affects CI setup)
- [ ] Decision record: CI/CD approach (to be created)
- [ ] Decision record: Release automation (to be created)

## Implementation notes

When implementing:
1. Protect the `main` branch in GitHub settings
2. Configure branch protection rules:
   - Require PR reviews (at least 1)
   - Require status checks to pass
   - Require conversation resolution
   - Restrict who can push to main
3. Set up branch protection in GitHub repository settings
4. Document the workflow in AGENTS.md (done)
5. Create templates for issues and PRs (done)
6. Consider adding a commit-msg hook to enforce conventional commits (optional)

## Enforcement

**Branch protection:**
- Enforced by GitHub branch protection rules
- Cannot be bypassed without repository admin permissions

**Conventional commits:**
- Enforced by commit-msg hook (optional, can be bypassed with --no-verify)
- CI can check commit message format (optional)
- PR templates guide contributors to use proper format

## Evidence basis

This decision is based on open source best practices and the research note on git/GitHub integration. The repository has been initialized with this workflow.

## Last updated

2026-12-06
