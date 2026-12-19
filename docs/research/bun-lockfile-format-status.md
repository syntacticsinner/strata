# Bun lockfile format status: `bun.lockb` vs `bun.lock`

## Question

Should Strata's `strata deps` support Bun's binary `bun.lockb`
lockfile, and what is the current upstream format situation?

## Context

`core::deps` parses `bun.lock` (JSONC-tolerant) and deliberately does not
parse `bun.lockb` (binary) — documented in the module header and covered
by the `ignores_bun_lockb_and_malformed_pnpm` test. The backlog's
lockfile row lists binary `bun.lockb` as the remaining unsupported
format. This note records the upstream status that resolves the
priority question.

## Sources

### Bun documentation — Lockfile
- Type: Official documentation
- URL: https://bun.com/docs/pm/lockfile (checked 2026-12-19)
- Key findings:
  - `bun install` creates `bun.lock` (text, JSONC — JSON with comments
    and trailing commas).
  - Migration path for existing binary lockfiles:
    `bun install --save-text-lockfile --frozen-lockfile --lockfile-only`
    or `bun pm migrate`; `bun.lockb` is still supported "for a long
    time" but is no longer the default.

### Bun v1.2 release blog post
- Type: Official blog post
- URL: https://bun.com/blog/bun-v1.2 (2024-12; still current per docs)
- Key findings:
  - Bun v1.1.39 introduced text-based `bun.lock` via
    `--save-text-lockfile`; v1.2 made it the default for new projects.
  - Rationale upstream: binary lockfiles can't be reviewed in PRs,
    merge conflicts are unresolvable, and tooling (e.g. Dependabot)
    couldn't parse them — the same reasons Strata would want text.
  - `bun.lock` shape: top-level `lockfileVersion`, `workspaces`, and
    `packages` — matching what `core::deps::detect_bun_lock` already
    parses.

### Third-party migration report
- Type: Blog post (secondary, single-author test)
- URL: https://neko-note.org/en/bun-lockb-to-text-lockfile-en/
- Date accessed: 2026-12-19
- Key findings: `bun install --save-text-lockfile --frozen-lockfile
  --lockfile-only` converts `bun.lockb` → `bun.lock` preserving pins;
  tested on Bun 1.4.4. Confirms the migration command works on current
  Bun releases.

## Conclusion

1. **Do not implement a `bun.lockb` parser.** Upstream has deprecated
   the binary format in favor of text `bun.lock` since Bun v1.2
   (Jan 2025); new projects get `bun.lock` by default, and a supported
   migration path exists. Writing a binary parser invests in a
   format upstream is actively retiring.
2. **The right Strata behavior is detect-and-advise:** when a scan
   finds `bun.lockb` (and no `bun.lock`), emit a `diagnostic` fact
   (producer `deps` or `scan`, severity `info`/`warning`) noting the
   binary lockfile is unsupported and suggesting
   `bun install --save-text-lockfile` — consistent with Strata's
   evidence-first posture (visible known-unknown, not silent skip).
   This is a small `work`-session increment; no decision record needed.
3. **Backlog lockfile row → Answered:** the supported set
   (Cargo.lock/poetry.lock/uv.lock/package-lock/yarn.lock-classic/
   pnpm-lock.yaml/bun.lock JSONC/bun.lock JSON/Pipfile.lock/
   requirements.txt/go.sum) is the priority list; `bun.lockb` is
   excluded by upstream deprecation, not by oversight.

## Caveats and limitations

- `bun.lockb` remains *supported* by Bun "for a long time" — legacy
  repos will keep hitting the diagnostic until they migrate; that is
  acceptable (the diagnostic is the honest answer).
- The `bun.lock` JSONC parser is tolerant (comments/trailing commas);
  upstream format evolution (`lockfileVersion` bumps) may require
  parser updates — same maintenance posture as other lockfiles.
- Single-author migration report is secondary evidence; the migration
  command is also in official docs.

## Assumptions

- Strata's deps coverage targets current ecosystem defaults, not
  legacy-format archaeology.

## Project consequence

- Backlog lockfile row → **Answered** with this note + the detect-
  and-advise increment recorded as remaining work.
- No decision record: exclusion follows upstream deprecation; the
  detect-and-advise behavior is a minor diagnostics addition.

## Date

2026-12-19

## Related decisions

- [`../decisions/diagnostics-model.md`](../decisions/diagnostics-model.md) (Proposed)

## Related planning documents

- [`../planning/research-backlog.md`](../planning/research-backlog.md)
- [`../architecture/detection-capabilities.md`](../architecture/detection-capabilities.md)
