# Decision: Release Automation via release-plz

**Status:** Accepted
**Date:** 2026-12-10

## Context and forces

Strata is a Cargo workspace of three crates (`strata-core`,
`strata-frontends`, `strata-cli`) that ship as one product — the
`strata` binary. Crate dependencies are path-only with no version
requirements, so the crates are not independently publishable today.
Prior to this decision there was no release process: all manifests sat
at `0.1.0`, CI covered only build/test/clippy/fmt, and there was no
changelog or tagging convention.

[`../research/git-github-integration.md`](../research/git-github-integration.md)
evaluated release tooling and recommended release-plz (Rust-native,
conventional-commit-driven, produces a Release PR with version bumps
and changelog updates). The repository already uses conventional
commits and squash merges, so PR titles become the release history.

## Decision

- **release-plz** (`release-plz.toml` + `.github/workflows/release-plz.yml`)
  automates releases on every push to `main` (plus manual dispatch).
- **Unified product versioning:** all three crates share
  `version_group = "strata"`, so every release bumps them in lockstep.
  `strata-cli` acts as the facade: it alone owns the `v{{ version }}`
  git tag and the GitHub release; `strata-core`/`strata-frontends`
  have tag/release creation disabled.
- **Single root `CHANGELOG.md`** (Keep a Changelog format) maintained
  by release-plz from conventional commits; `strata-cli`'s changelog
  includes commits from the other crates via `changelog_include`.
- **`git_only` mode:** versions are tracked via git tags; nothing is
  published to crates.io. `semver_check` is disabled until publishing
  begins (it compares against registry versions).
- **Conventional PR titles enforced:** `ci.yml` runs
  `amannn/action-semantic-pull-request` on PRs so squash-merge commit
  messages always parse for release-plz.
- **Supporting automation:** weekly `cargo audit` workflow
  (`audit.yml`) and Dependabot for cargo + GitHub Actions updates.

## Release flow

1. Feature work merges to `main` via PRs with conventional-commit
   titles (`feat:`, `fix:`, `feat(scope):`, `!`/`BREAKING CHANGE:` for
   breaking changes).
2. The next `main` push makes release-plz open (or update) a
   `chore(release): vX.Y.Z` PR labeled `release`, bumping all three
   manifests and `CHANGELOG.md` per SemVer (`0.x` while pre-1.0).
3. Merging that PR triggers `release-plz release`, which pushes the
   `vX.Y.Z` tag and creates the GitHub release.
4. To release manually or re-run: Actions → "Release-plz" →
   "Run workflow".

To enable crates.io publishing later: remove `git_only`, set
`semver_check = true`, publish each crate once manually (crates.io
requires it for new crates), and configure `CARGO_REGISTRY_TOKEN` or
trusted publishing. Per-part independent versioning is possible by
dropping `version_group` and giving each crate its own tag template.

## Alternatives considered

- **Per-crate versions/tags:** more granular but triple the release
  noise for crates users never consume directly (path-only deps);
  revisit if the crates are published independently.
- **semantic-release / grubble:** JS-oriented or younger; release-plz
  is Rust-native and already recommended by prior research.
- **Manual releases:** error-prone and was the status quo.

## Consequences

- Release PRs and tags are machine-generated; humans only merge the
  release PR.
- Non-conventional PR titles fail CI, protecting changelog quality.
- Requires the repo Actions setting "Allow GitHub Actions to create and
  approve pull requests" (one-time, repo settings).
- Dependabot/audit workflows add minor CI surface area.
- `main` branch protection requires all four CI checks
  (`build, test, clippy, fmt`, `conventional PR title`,
  `cargo deny`, `unused dependencies`) with up-to-date branches, and
  blocks force pushes/deletions; `enforce_admins` is off so the owner
  retains a bypass. PR review requirements are left to convention
  (solo project) — revisit if collaborators join. Merge methods are
  restricted to squash so PR titles always become the commit subjects
  release-plz parses, and head branches auto-delete on merge.
- The release-plz action requires `GITHUB_TOKEN` in the step `env`
  (added 2026-12-12 after every run failed without it — see
  `docs/audits/2026-12-12-github-repo-hardening-audit.md`, GH-001).
- `ci.yml` no longer ignores docs-only changes on `pull_request` so
  required checks always report; `push` to `main` keeps the
  `paths-ignore` optimization.

## Last updated

2026-12-12
