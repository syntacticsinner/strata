# Audit: GitHub repository configuration and CI/release hardening

## Audit metadata

**Audit title:** GitHub repo hardening review — CI, release automation, repo settings

**Audit type:** Repository and agent-readiness audit (focused on GitHub-facing infrastructure)

**Audit scale:** Subsystem audit (`.github/` + repository settings)

**Auditor:** Devin

**Date:** 2026-12-12

**Scope:** `.github/workflows/*`, `.github/dependabot.yml`, PR/issue templates, `deny.toml`, `release-plz.toml`, GitHub repo settings (branch protection, merge methods, security features), and release history. Rust crate code, docs content, and plugin code are out of scope.

**Timebox:** Single session, evidence-gathering via `gh` CLI + file inspection.

### Context and objectives

**Why this audit?** User asked whether the GitHub repo could/should be improved or hardened further.

**What are we trying to learn?** Whether CI, release automation, dependency/security alerting, and repo hygiene settings are correctly configured and actually working.

**What triggered this audit?** Ad-hoc request.

### Evidence inspected

**Files and directories:**
- [x] `.github/workflows/ci.yml` — build/test/clippy/fmt, cargo-deny, machete, conventional-PR-title jobs; minimal `contents: read` permissions; concurrency cancel-in-progress
- [x] `.github/workflows/audit.yml` — weekly `cargo audit` (cron Mon 06:17 UTC) + manual dispatch; has not run yet (added 2026-12-11, first cron 2026-12-15)
- [x] `.github/workflows/release-plz.yml` — `release-plz/action@v0.5` on push to main, `contents: write` + `pull-requests: write`, `fetch-depth: 0`
- [x] `.github/dependabot.yml` — cargo + github-actions weekly updates
- [x] `.github/PULL_REQUEST_TEMPLATE.md`, `.github/ISSUE_TEMPLATE/*` (bug_report, documentation, feature_request)
- [x] `deny.toml` — advisories/bans/sources/licenses checks configured
- [x] `release-plz.toml` — git_only unified versioning, `dependencies_update = true`
- [x] `docs/decisions/release-process.md` — documents intended release flow and known pending settings changes
- [x] `.gitignore` — covers target/, .env*, .strata/
- [x] `Cargo.toml` workspace — members: core, cli, frontends

**GitHub repo state (via `gh api` / `gh run list`):**
- [x] Branch protection on `main`: requires `build, test, clippy, fmt` + `conventional PR title` with `strict: true` (up-to-date branches); blocks force pushes/deletions; `enforce_admins` off (documented as intentional)
- [x] Merge methods: squash, merge commit, and rebase all enabled; `allow_auto_merge` false; `delete_branch_on_merge` false
- [x] **Release-plz: 30/30 runs failed, zero successes; no releases, no tags exist**
- [x] Dependabot version-update PRs work (e.g. #209–#213 merged)
- [x] Dependabot alerts/security updates: **disabled** (API: "Dependabot alerts are disabled for this repository"); `vulnerability-alerts` endpoint 404
- [x] Private vulnerability reporting: **enabled** (API 200)
- [x] `security_and_analysis` code-scanning fields: not exposed/404 (CodeQL not configured)
- [x] Community profile health: 71% — missing code of conduct and security policy file
- [x] 14 stale remote branches (auto-delete off)

**Coverage limits:** Did not inspect crate source, docs content, or plugin implementations. Did not test workflow behavior locally. `security_and_analysis` details unavailable via token scope.

### Findings

**GH-001 — release-plz has never succeeded; release automation is completely broken**
- **Affected area:** `.github/workflows/release-plz.yml`
- **Evidence:** All 30 recorded runs of the Release-plz workflow failed (`gh run list --workflow release-plz.yml` → `{"failure":30}`); `gh release list` and `/repos/.../tags` are empty. Latest failure log: `Error: environment variable GITHUB_TOKEN is undefined` inside the action's `git-config` step. The workflow invokes `release-plz/action@v0.5` without passing `env: GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}`, which the action requires.
- **Impact:** High — the documented release process (decision `release-process.md`) cannot produce a release; every push to main emits a failing check.
- **Likelihood:** Certain — fails on every run.
- **Confidence:** High — directly observed in run logs.
- **Type:** Observed defect
- **Recommended next action:** Add `env: GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}` to the release-plz step; verify with `workflow_dispatch`, then confirm a release PR opens. Also update `docs/decisions/release-process.md` once verified.
- **Status:** Open

**GH-002 — `cargo deny` and `unused dependencies` CI jobs are not required status checks**
- **Affected area:** GitHub branch protection vs `.github/workflows/ci.yml`
- **Evidence:** `required_status_checks.contexts` = `["build, test, clippy, fmt", "conventional PR title"]` only. The decision record itself notes these jobs "must likewise be added to the required-checks list in repo settings" — that step is still pending.
- **Impact:** Medium — advisory/license/banned-source failures and unused-dependency regressions can merge unnoticed.
- **Likelihood:** Medium — will matter on the first failing dependency or license change.
- **Confidence:** High — directly observed via protection API.
- **Type:** Observed gap
- **Recommended next action:** Add `cargo deny` and `unused dependencies` to required checks for `main` (repo settings → branch protection).
- **Status:** Open

**GH-003 — Dependabot alerts and security updates are disabled**
- **Affected area:** Repository security settings vs `.github/dependabot.yml`
- **Evidence:** `GET /repos/.../dependabot/alerts` → 403 "Dependabot alerts are disabled for this repository"; `GET /repos/.../vulnerability-alerts` → 404. Version-update PRs do work, so only the alert/security-update half is off.
- **Impact:** Medium — known-vulnerability signal relies solely on the weekly `cargo audit` cron (which hasn't run yet) and non-required `cargo deny` (see GH-002). No automated security-fix PRs.
- **Likelihood:** Medium — dependency advisories are routine.
- **Confidence:** High — API responses observed; caveat: token scope may hide some security settings.
- **Type:** Observed gap
- **Recommended next action:** Enable Dependabot alerts + security updates in repo settings (Security → Dependabot). Consider also enabling CodeQL for Rust if desired.
- **Status:** Open

**GH-004 — Merge-commit and rebase-merge are enabled despite squash-only convention**
- **Affected area:** Repository merge settings vs conventional-commit release flow
- **Evidence:** `allow_merge_commit: true`, `allow_rebase_merge: true`, `required_linear_history: false`. Release-plz derives versions/changelog from conventional commits on `main`; only squash merges guarantee PR titles become commit subjects.
- **Impact:** Medium — a merge/rebase merge would introduce non-conventional commits on `main`, silently degrading release-plz changelog/version accuracy.
- **Likelihood:** Low-Medium — solo project, convention is followed, but nothing enforces it at merge time.
- **Confidence:** High — settings observed; impact inferred from release-plz semantics.
- **Type:** Risk
- **Recommended next action:** Disable merge-commit and rebase merging in repo settings (keep squash), or enable required linear history. Cheapest hardening available.
- **Status:** Open

**GH-005 — Merged branches are not auto-deleted; 14 stale remote branches exist**
- **Affected area:** Repository settings (`delete_branch_on_merge: false`)
- **Evidence:** Branch list includes `chore/agent-env-rounds`, `docs/handoff-night-session-3`, `feature/d2-f2-vocabulary`, `fix/js-new-expression-call-record`, etc. — most correspond to merged PRs.
- **Impact:** Low — clutter, ambiguous "active work" signal, minor confusion for collaborators/agents.
- **Likelihood:** Certain — already accumulated.
- **Confidence:** High.
- **Type:** Improvement opportunity
- **Recommended next action:** Enable "Automatically delete head branches" in repo settings; optionally prune existing stale branches.
- **Status:** Open

**GH-006 — No SECURITY.md or code of conduct; community health at 71%**
- **Affected area:** Repository root / community profile
- **Evidence:** `gh api .../community/profile` reports `health_percentage: 71`, `code_of_conduct: null`, no security policy file detected. Private vulnerability reporting **is** enabled (good). `LICENSE` (Apache-2.0), `CONTRIBUTING.md`, `README.md`, PR template, and issue forms all present.
- **Impact:** Low — discoverability/hygiene; security researchers lack a documented reporting channel beyond private vulnerability reporting.
- **Likelihood:** N/A — enhancement.
- **Confidence:** High.
- **Type:** Improvement opportunity
- **Recommended next action:** Add a minimal `SECURITY.md` (pointing to private vulnerability reporting) and optionally a `CODE_OF_CONDUCT.md`. Low effort, improves community profile.
- **Status:** Open

**GH-007 — GitHub Actions are pinned to major-version tags, not commit SHAs**
- **Affected area:** All three workflows (`actions/checkout@v7`, `amannn/action-semantic-pull-request@v6`, `release-plz/action@v0.5`, `Swatinem/rust-cache@v2`, `EmbarkStudios/cargo-deny-action@v2`, `taiki-e/install-action@v2`, `dtolnay/rust-toolchain@stable`)
- **Evidence:** No SHA pinning anywhere; Dependabot `github-actions` weekly updates mitigate drift but a compromised tag could still serve malicious code between updates.
- **Impact:** Low — supply-chain hardening gap; standard practice is tag-pinning for most projects.
- **Likelihood:** Low.
- **Confidence:** High.
- **Type:** Improvement opportunity
- **Recommended next action:** Optional — adopt SHA pinning (Dependabot can maintain the version comments) if the project wants maximum supply-chain hardening.
- **Status:** Open

**GH-008 — `machete` job hardcodes workspace member directories**
- **Affected area:** `.github/workflows/ci.yml` lines 104–109
- **Evidence:** `for d in core cli frontends; do (cd "$d" && cargo machete); done` — a literal list duplicating `[workspace] members` in `Cargo.toml`. Adding a fourth crate would silently skip the unused-dependency check for it.
- **Impact:** Low — latent coverage gap on workspace growth.
- **Likelihood:** Low — only triggers when members change.
- **Confidence:** High.
- **Type:** Improvement opportunity
- **Recommended next action:** Derive member dirs from `cargo metadata` (e.g. `cargo metadata --no-deps --format-version 1 | jq -r '.packages[].manifest_path'`) or accept the maintenance burden consciously.
- **Status:** Open

**GH-009 — Community profile "documentation" link points to `/tree/master/docs` (stale)**
- **Affected area:** GitHub community profile settings (auto-detected)
- **Evidence:** `community/profile` response: `"documentation":"https://github.com/syntacticsinner/strata/tree/master/docs"` — `master` does not exist; default branch is `main`.
- **Impact:** Low — cosmetic broken link on the repo's community page.
- **Likelihood:** Certain — link is already wrong.
- **Confidence:** High.
- **Type:** Observed gap
- **Recommended next action:** Edit the community profile (repo Insights → Community Standards) to point at `main` or remove the field.
- **Status:** Open

### Summary

**Overall assessment:** The GitHub setup is thoughtful — minimal workflow permissions, conventional-commit enforcement feeding release-plz, Dependabot for updates, private vulnerability reporting enabled, strict up-to-date branch protection. However, **the headline release automation has never worked** (GH-001), and two configured CI jobs plus Dependabot alerts are not wired into enforcement (GH-002/003).

**Key themes:** Configuration exists but enforcement/verification lags — release-plz broken silently for ~30 runs, cargo-deny/machete unrequired, Dependabot alerts off.

**Positive observations:**
- Least-privilege `permissions:` blocks; write scopes only where needed (release-plz)
- Concurrency groups with `cancel-in-progress` on both CI workflows
- `fetch-depth: 0` documented for release-plz changelog needs
- Dependabot version updates demonstrably working (merged PRs #209–#213)
- Branch protection: strict status checks, no force-push/delete on main
- Private vulnerability reporting enabled; issue forms + PR template present

**Areas of concern:**
- GH-001 blocks the entire release process — highest priority
- GH-002/GH-003 leave advisory and license regressions able to merge
- GH-004 allows history shapes release-plz can't parse

### Recommendations

**Immediate actions (high priority):**
- [ ] GH-001: add `GITHUB_TOKEN` env to release-plz step, dispatch workflow, verify release PR opens — owner: repo maintainer
- [ ] GH-002: add `cargo deny` + `unused dependencies` to required checks — repo settings
- [ ] GH-003: enable Dependabot alerts/security updates — repo settings

**Short-term actions (medium priority):**
- [ ] GH-004: restrict merge methods to squash (or require linear history)
- [ ] GH-006: add `SECURITY.md` (and optionally `CODE_OF_CONDUCT.md`)

**Long-term actions (low priority):**
- [ ] GH-005: enable auto-delete head branches; prune stale branches
- [ ] GH-007: evaluate SHA pinning for actions
- [ ] GH-008: derive machete crate list from workspace metadata
- [ ] GH-009: fix community-profile docs link

**Process improvements:**
- [ ] After fixing GH-001, add a note to `docs/decisions/release-process.md` or a checklist item verifying the first real release end-to-end
- [ ] Consider a scheduled smoke check that alerts if the Release-plz workflow's last run failed (it currently fails silently in the Actions list)

### Follow-up

**Who is responsible for follow-up?** Repo maintainer (syntacticsinner)

**When should this audit be repeated?** After GH-001–GH-003 settings changes land; otherwise at next baseline audit.

**How will findings be tracked?** `findings-index.md` (IDs GH-001 … GH-009).

## Last updated

2026-12-12
