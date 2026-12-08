# Per-project configuration files for analyzed repositories

## Question

Should Strata define a project-local configuration file — something a user drops into an analyzed repository (analogous to `.gitignore`, `compile_commands.json`, or `.clangd`) — to supply directives and hints that cannot be inferred automatically? If so, what should it contain, how should it be discovered and layered, and what are the long-term design constraints?

## Context

The user asked whether Strata has (or needs) a plan for a custom config file placed into other projects' folders. Today the scanner has only a hardcoded `SKIP_DIRS` list (`core/src/scan.rs`: `.git`, `target`, `node_modules`, `.svn`, `.hg`), and no `strata.toml`/`.strata/`-style file is mentioned anywhere in the docs. The need is already visible in three places:

- [`real-world-corpus-projects.md`](real-world-corpus-projects.md) — corpus tooling "should exclude or tag `vendor/`, `node_modules/`, `third_party/` consistently," but no mechanism exists.
- [`../architecture/overview.md`](../architecture/overview.md) — the Workspace service owns "repository discovery, revisions, configurations, file inventory"; a per-project file is the natural input for the "configurations" part, but it is unspecified.
- [`../architecture/storage-and-query.md`](../architecture/storage-and-query.md) — cache keys already list "project configuration" as an input, which means config must eventually feed provenance; retrofitting that is expensive.

This research surveys how comparable tools solve the same problem before Strata commits to a format, because the choice interacts with scanner design, provenance, the variant dimension, and (eventually) plugins — all of which are cheaper to design for now than to retrofit.

## Sources

### ripgrep ignore-file ecosystem
- Type: Documentation / source
- URLs: https://github.com/BurntSushi/ripgrep/blob/HEAD/GUIDE.md, https://github.com/BurntSushi/ripgrep/issues/2777, https://github.com/BurntSushi/ripgrep/issues/901
- Date accessed: 2026-12-06
- Key findings: ripgrep layers ignore sources with explicit precedence — `--ignore-file` < global gitignore < `.git/info/exclude` < `.gitignore` < `.ignore` < `.rgignore`, with deeper files winning.
  - It follows gitignore semantics faithfully: negation with `!`, per-directory files, and the rule that a file cannot be re-included if its parent directory is ignored.
  - Maintainer-confirmed that "more specific" (closer to the file) always beats "more global."
  - The `-u` flag family (`-uu`, `-uuu`) progressively disables filtering — a useful UX precedent for "show me what you hid."

### Semgrepignore v2
- Type: Documentation
- URL: https://docs.semgrep.dev/semgrepignore-v2-reference
- Date accessed: 2026-12-06
- Key findings: Semgrep v2 infers a *project root* per scan root by walking up to the nearest `.git` (or equivalent VCS dir), then applies `.semgrepignore` files relative to that root.
  - Ignore patterns come from multiple sources (built-in defaults, gitignore, semgrepignore) with defined precedence.
  - Symlinks are not followed except at scan roots; git submodules are ignored.
  - This is the closest analog to "scan-root discovery + layered ignore config" that Strata will need for corpus work.

### CodeQL configuration
- Type: Documentation / issue tracker
- URLs: https://docs.github.com/en/code-security/reference/code-scanning/workflow-configuration-options, https://github.com/squirix/squirix/issues/18, https://runs-on.com/github-actions/codeql/
- Date accessed: 2026-12-06
- Key findings: `codeql-config.yml` supports `paths`, `paths-ignore`, and query-pack selection.
  - Critical limitation documented in the field: `paths-ignore` is **ignored for compiled languages under build tracing** (`autobuild`/`manual`) — CodeQL analyzes whatever the build compiles, so config cannot override build truth.
  - For interpreted languages or `build-mode: none`, path filters work.
  - Lesson: file-selection config and semantic-extraction config are different layers; a project file can only govern what the analyzer controls directly.

### clangd configuration model
- Type: Documentation / source discussions
- URLs: https://clangd.llvm.org/config.html, https://clangd.llvm.org/installation, https://github.com/clangd/clangd/discussions/1193, https://github.com/clangd/clangd/discussions/2288
- Date accessed: 2026-12-06
- Key findings: clangd uses layered YAML "fragments": `.clangd` files found by walking *all parent directories* of the active file, plus an OS-specific user config (`~/.config/clangd/config.yaml` on Linux).
  - Documents separate fragments with `---`; `If: PathMatch:` conditions scope fragments to file patterns.
  - Combination rule: "user config has the highest precedence, then inner project, then outer project" — deliberately inverted vs. intuition, because clangd treats config as *personal editing preference* rather than project truth.
  - Multiple `.clangd` files in nested directories each contribute fragments.
  - `compile_commands.json` (build-system truth) is discovered separately by walking parents and `build/` subdirs; `compile_flags.txt` is a hand-maintained fallback ignored when the DB exists.

### EditorConfig specification
- Type: Specification
- URLs: https://spec.editorconfig.org/, https://docs.editorconfig.org/en/master/editorconfig-format.html
- Date accessed: 2026-12-06
- Key findings: The canonical hierarchical config format: walk up from the file's directory, collect `.editorconfig` files until `root = true` or filesystem root; closer files override; sections are glob-scoped (`[*.{js,py}]`, `[lib/**.js]`, `[{package.json,.travis.yml}]`); last-matching-property wins.
  - INI-like, UTF-8, deliberately minimal.
  - The `root = true` escape hatch is a clean solution to "where does the project boundary end" — directly relevant to monorepo/subproject handling.

### Universal Ctags configuration
- Type: Documentation
- URLs: https://docs.ctags.io/en/stable/man/ctags.1.html, https://github.com/universal-ctags/ctags, https://deepwiki.com/universal-ctags/ctags/7.3-configuration-files-and-preload
- Date accessed: 2026-12-06
- Key findings: Layered preload order: system `/etc/ctags/` → XDG data → `~/.ctags.d/*.ctags` → `./.ctags.d/*.ctags` (project wins over user here — opposite of clangd). The `--optlib` mechanism lets users *define new parsers* in config files — a precedent for config that extends the tool's language coverage, analogous to what Strata's future plugin/concept-definition surfaces might need.

### SonarQube scanner configuration
- Type: Documentation
- URLs: https://docs.sonarsource.com/sonarqube-cloud/analyzing-source-code/scanners/sonarscanner-cli, https://docs.sonarsource.com/sonarqube-server/2026.1/analyzing-source-code/analysis-parameters/configuration-overview, https://docs.sonarsource.com/sonarqube-server/project-administration/adjusting-analysis/setting-analysis-scope/excluding-files-based-on-patterns
- Date accessed: 2026-12-06
- Key findings: `sonar-project.properties` at repo root is the scanner config.
  - Explicit precedence hierarchy: global UI settings < project UI settings < scanner config file < CLI args.
  - Notably, SonarQube *deliberately forbids* overriding auto-detected source/test classification with `sonar.sources`/`sonar.tests` when automatic configuration is on — the scanner warns and ignores them.
  - Exclusions (`sonar.exclusions`, `sonar.global.exclusions`) remain user-controllable on top of auto-detection.
  - Pattern syntax is Ant-style (`**`, `*`, `?`, `file:` prefix for absolute paths).
  - This is the strongest precedent for "auto-detect first, config only for what detection can't know."

### Sourcegraph `.batchignore` and SCIP indexers
- Type: Documentation / source
- URLs: https://sourcegraph.com/docs/batch-changes/manage-batch-changes, https://github.com/sourcegraph/src-cli/pull/509, https://github.com/sourcegraph/scip-java/issues/380, https://github.com/sourcegraph/scip-typescript
- Date accessed: 2026-12-06
- Key findings: Sourcegraph batch changes honor a `.batchignore` file at repo root that excludes a repository from batch operations; `--force-override-ignore` exists but the file is explicitly "a convention, not an authorization boundary."
  - The old `lsif-java` indexer read a `lsif-java.json` at the git root for JVM version — a per-indexer, per-language config file convention inside the analyzed repo.
  - `scip-typescript` is configured via CLI flags (`--pnpm-workspaces`, `--infer-tsconfig`) rather than a project file.

### Generated-code markers
- Type: Documentation / convention
- URLs: https://generated.at/, https://mondoo.com/docs/xgrep/code-scanning/file-filtering, https://docs.rs/big-code-analysis/latest/big_code_analysis/fn.is_generated.html
- Date accessed: 2026-12-06
- Key findings: `@generated` (Facebook/Meta convention, also in Cargo.lock, rustfmt, prettier, MegaLinter, GitHub super-linter) and `DO NOT EDIT` (Go protobuf canonical form) are de-facto content markers; `generated.at` documents them as a proposed standard.
  - Content-based detection is cheap: check the first ~50 lines/5KiB for marker phrases before parsing.
  - Mondoo's xgrep skips generated/binary files by default with `--include-generated` opt-in, and discovers files via `git ls-files --cached` — i.e., it trusts VCS tracking state as the file inventory rather than walking the filesystem.

### pre-commit configuration
- Type: Documentation / source
- URLs: https://pre-commit.com/, https://github.com/pre-commit/pre-commit/blob/main/pre_commit/clientlib.py
- Date accessed: 2026-12-06
- Key findings: `.pre-commit-config.yaml` supports `minimum_pre_commit_version` — a schema-version gate that fails fast with a clear message when the config uses features the installed tool doesn't know.
  - Hook repos are pinned to immutable `rev`s (tags/SHAs, never branches) for reproducibility.
  - Both are directly applicable: Strata's config will need a `version`/`schema` field, and anything it references (plugin definitions, rule packs) must be pinned or content-hashed to keep analysis reproducible — matching Strata's determinism principle.

### EditorConfig / toolconfig ecosystem
- Type: Crate documentation
- URL: https://crates.io/crates/toolconfig
- Date accessed: 2026-12-06
- Key findings: `toolconfig` is a meta-config that generates each tool's native config (`.editorconfig`, `rustfmt.toml`, `.prettierrc.json`, `ruff.toml`) from one TOML source — evidence that "one canonical project config → per-tool generated configs" is a viable pattern if Strata ever wants to *emit* config for other tools, though that's out of scope here.

## Conclusion

### The prior-art landscape splits into four distinct patterns

1. **Pure ignore files** (`.gitignore`, `.ignore`, `.rgignore`, `.semgrepignore`, `.batchignore`, `.dockerignore`): gitignore-format globs, layered by directory proximity, negation with `!`, no re-include under ignored dirs. Solves *file selection* only.

2. **Hierarchical fragment configs** (`.clangd` + `If: PathMatch:`, `.editorconfig` + glob sections, `.ctags.d/`): per-directory files or glob-scoped sections, walked upward, closer wins (or user-wins, in clangd's deliberate inversion). Solves *scoped settings*.

3. **Flat project manifests** (`sonar-project.properties`, `codeql-config.yml`, `lsif-java.json`, `.pre-commit-config.yaml`): one file at repo root, key-value or YAML, explicit CLI > file > global precedence. Solves *tool behavior*.

4. **Build-truth files** (`compile_commands.json`, `compile_flags.txt`, `tsconfig.json` discovered by clangd/scip-typescript): generated by the build system, treated as authoritative input, never hand-edited as primary source. Strata already parses the equivalents (Cargo.toml, CMakeLists.txt, Makefile).

### What the evidence says about each design question

**File vs. directory.** Both exist. Single files (`.clangd`, `sonar-project.properties`, `codeql-config.yml`) dominate for small configs; directories (`.ctags.d/`, `.pre-commit-config.yaml`'s ecosystem) win when config grows or needs local/gitignored parts. A `.strata/` directory also future-proofs for per-concern files (`config.toml`, `concepts/`, `ignore` files) without a format break.

**Format.** TOML is the natural fit: the workspace already depends on the `toml` crate for Cargo.toml parsing, it's stricter than YAML (no significant-whitespace surprises in a file users may hand-edit), and it handles nested tables well. INI/properties (SonarQube) is simpler but can't express nesting; YAML is the most common in this space but has the well-known type-coercion footguns.

**Discovery.** Every successful tool walks upward from the target (clangd, EditorConfig, Semgrepignore's project-root inference, compile_commands.json search). Strata should do the same: nearest ancestor containing the marker file wins; stop at VCS root or a `root = true`-style boundary marker (EditorConfig's escape hatch, needed for monorepos where a parent dir may have its own unrelated config).

**Precedence.** The contested question is user-global vs. project-committed. clangd puts *user* config above project config (personal preference wins); SonarQube, ctags, and EditorConfig put *project* config above user/global.
For an *analyzer* whose output feeds provenance and diffing — not a personal editing aid — project-committed config should be authoritative for correctness, with user-global config as defaults that project config overrides, and CLI flags on top of everything.
The clangd inversion is a warning: if Strata ever adds editor-facing features, the precedence story may need to differ per surface.

**What belongs in the file.** The evidence converges on a narrow set:

- *File selection:* extra include/exclude globs (Semgrepignore/CodeQL `paths-ignore`), generated-code directory hints, size limits. Cheap, high-value, unambiguous.
- *Analysis selection:* which engines/concepts/variants to run by default, default `Variant` constraints (ties directly into `decisions/variant-dimension.md`).
- *Semantic hints that can't be inferred:* entry points, module roots for nonstandard layouts, codegen input→output mappings that build frontends can't see, per-directory overrides.
- *Schema versioning:* `minimum`-style version field (pre-commit precedent) so future fields fail gracefully.

What must **not** belong: secrets or credentials (untrusted-input principle), arbitrary commands or build invocations (`frontend-model.md`: "never silently execute arbitrary project commands"), and anything duplicating build-system truth (dependency lists, feature flags already in Cargo.toml/CMakeLists.txt) — config that shadows build truth will drift and produce wrong variants.
CodeQL's `paths-ignore`-ignored-under-build-tracing is the canonical warning: config governs only what the analyzer controls.

**Interaction with auto-detection.** Two precedents pull opposite directions.
SonarQube *forbids* overriding auto-detected classification; CodeQL lets `paths-ignore` shrink scope but can't override the build.
The synthesis: auto-detection (file type, language, build model, `.gitignore`, `@generated` markers) should be the default; the config file exists for what detection *can't* know — project-specific exclusions, focus areas, and hints.
Config should also be able to say "trust the build model" vs. "analyze source-only," mirroring CodeQL's build-mode spectrum.

**`.gitignore` reuse.** No surveyed tool requires users to duplicate ignore rules into a tool-specific file when a VCS ignore file exists — ripgrep, Semgrep, and xgrep all honor `.gitignore` automatically.
Strata's scanner should respect `.gitignore` (and probably `.ignore`) *before* inventing exclusion config; a Strata-specific file should only carry what gitignore can't express (e.g., "analyze but tag as generated," "include this dir despite gitignore," per-analysis-type rules).

**Provenance and determinism.** Config content is an analysis input: it must be recorded (file path + content hash at minimum) in fact provenance, participate in cache keys (already anticipated by `storage-and-query.md`), and be part of `SemanticSnapshot`/diff inputs — a config change that alters results is itself a semantic change worth reporting.
Anything the config references (rule packs, plugin definitions, concept files) must be pinned or content-addressed, per the pre-commit `rev` lesson and Strata's reproducibility principle.

**Security.** The analyzed repo is untrusted input (`overview.md` trusted/untrusted boundary). The config file must be parsed defensively (bounded size, no eval, no path escapes outside the project root without explicit opt-in), unknown keys should warn-not-fail for forward compatibility, and a hostile config must never cause code execution or filesystem writes outside the fact store.

**Monorepos.** EditorConfig's `root = true` + walk-up, clangd's per-directory fragments, and Semgrepignore's project-root inference are the three workable models. For Strata's scale goals, a single root config with glob-scoped sections covers most cases; per-directory nested config files are a Phase-3+ concern. Corpus targets like ProtonMail/WebClients (pnpm workspace) and mozilla-central will exercise this early.

### Recommended shape (for a future decision record)

A single optional `strata.toml` discovered by upward search from the scan root (stop at VCS root or `root = true`), containing roughly:

```toml
schema_version = 1          # or minimum_strata_version, pre-commit style

[scan]
extra_excludes = ["**/fixtures/**"]   # gitignore-format globs, additive only
include_generated = false             # opt-in to @generated/DO NOT EDIT files
generated_dirs = ["out/**"]           # dirs to tag (not skip) as generated

[analysis]
default_variant = { platform = "linux" }   # feeds core::variant
enabled = ["dataflow", "callgraph"]        # engine selection

# [plugins.<name>] / [concepts.*] reserved for later, warn-on-unknown today
```

Plus: scanner honors `.gitignore`/`.ignore` natively first; config content hash recorded as provenance on every fact produced under it; CLI flags override file values.

### What remains genuinely open

- Whether the file should be `strata.toml`, `.strata/config.toml`, or both (file + directory for future expansion).
- Whether user-global config (`~/.config/strata/`) is worth having before project config exists — probably not; YAGNI until a second use case appears.
- Whether per-directory nested configs are needed for monorepo corpus targets or whether glob-scoped sections suffice.
- Whether config should be able to *define* concept definitions or only select among built-ins (plugin territory; defer).
- Interaction with `strata diff`: whether config-file diffs should be reported as their own entity class.

## Caveats and limitations

- Vendor documentation was the primary source; several details (exact Semgrepignore precedence ordering, clangd fragment merge semantics for conflicting keys) are documented loosely ("combined when this is sensible") and may differ in edge cases.
- The CodeQL `paths-ignore`-vs-build-tracing limitation is documented via GitHub discussion/issues rather than official docs; treat the mechanism (build tracing controls extraction) as confirmed, the specifics as approximate.
- No surveyed tool combines *all* of: hierarchical discovery, provenance recording, variant-aware analysis, and semantic diffing — Strata's combination is novel, so no single precedent covers the whole design.
- Version/config-format details (e.g., `minimum_pre_commit_version` semantics) were checked against current docs; formats evolve.

## Assumptions

- Strata remains a batch/static analyzer that never executes project code; config therefore cannot request builds or command execution.
- The `toml` crate (already a dependency for Cargo.toml parsing) is acceptable for config parsing.
- Corpus work (per `real-world-corpus-projects.md`) will need exclusion/tagging control soon enough that designing for it now is worthwhile.
- `.gitignore` honoring is desirable default behavior for the scanner (consistent with every surveyed tool).

## Project consequence

- **Scanner (`core::scan`):** replace/augment hardcoded `SKIP_DIRS` with `.gitignore`-aware traversal plus optional `strata.toml` extras; record which ignore source excluded each file for provenance/debuggability.
- **Fact store / provenance:** add a `project_config` provenance field or fact type carrying config path + content hash; ensure `export`/`import` round-trips it.
- **Variant dimension:** `[analysis].default_variant` (or CLI equivalent) should produce `core::variant::Variant` values directly.
- **Diff:** consider reporting config-file changes as a distinct diff entity.
- **Docs:** this note should inform a decision record (`decisions/project-config-file.md`, status Proposed) before scanner work hardens the current behavior; also update `docs/architecture/overview.md` Workspace-service description and `docs/repository-map.md` when implemented.
- **Deferred explicitly:** user-global config, per-directory nested configs, plugin/concept config sections, config-defined rules.

## Date

2026-12-06

## Related decisions

- [`decisions/evidence-first.md`](../decisions/evidence-first.md) — config-as-provenance-input follows directly from evidence-first design
- [`decisions/variant-dimension.md`](../decisions/variant-dimension.md) — `[analysis]` config selects default variants
- [`decisions/no-universal-ir.md`](../decisions/no-universal-ir.md) — config hints annotate facts; they do not create a parallel semantic channel
- [`decisions/canonical-semantic-model.md`](../decisions/canonical-semantic-model.md) — file-inventory semantics (what counts as a source file) should be consistent across frontends
- [`research/prior-art-open-source-projects.md`](prior-art-open-source-projects.md) — SCIP/LSIF/Glean precedents for indexer configuration
- [`research/real-world-corpus-projects.md`](real-world-corpus-projects.md) — the corpus need that makes exclusion/tagging config concrete
