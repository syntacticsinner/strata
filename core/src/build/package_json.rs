//! package.json build-model parsing (roadmap item 2.4).
//!
//! Parses the documented subset of an npm `package.json` manifest into a
//! [`PackageModel`]: package metadata (name, version, description,
//! license, `private`, `type`), entry points (`main`, `module`,
//! `types`/`typings`, normalized `bin`), lifecycle/`scripts` commands,
//! dependency sections (`dependencies`, `devDependencies`,
//! `peerDependencies`, `optionalDependencies`), `workspaces` globs with
//! filesystem resolution, `engines` version ranges, and the `exports`
//! field (recorded as present, not interpreted).
//!
//! # Documented subset and approximations
//!
//! - Standard `serde_json` parsing; the file must be a single JSON
//!   object. Unknown keys are ignored; known keys with unexpected JSON
//!   types are skipped rather than errors.
//! - Dependency values are recorded verbatim as version spec strings
//!   (`^1.2.3`, `workspace:*`, `file:../x`, git URLs);
//!   [`PackageDependency::spec_kind`] classifies each spec (semver
//!   range, `workspace:`/`file:`/`git:`/`npm:`/URL protocol, or
//!   dist-tag) but no range resolution is performed.
//! - `bin` accepts both forms: a string (bound to the package's
//!   unscoped name, per npm) or an object of `name -> path`.
//! - `workspaces` accepts the array form and the object form
//!   (`{"packages": [...]}`). Patterns support literal segments and
//!   single-segment `*` wildcards; `**` and extglob syntax are not
//!   resolved (the pattern is still recorded). Resolved directories
//!   must contain a `package.json`.
//! - `exports`/`imports` conditional maps are modeled structurally:
//!   subpath/`#`-specifier keys map to [`ExportTarget`] trees
//!   (paths, `null` blocks, condition objects, array fallbacks).
//!   [`ExportTarget::resolve`] evaluates conditions in declaration
//!   order against a caller-supplied [`ResolutionContext`] (exact-name
//!   matching; `"default"` always matches), and
//!   [`ExportMap::resolve`] also matches wildcard subpath patterns
//!   (`"./features/*"` → `*` substitution, longest-prefix wins), and
//!   versioned conditions (`"node@>=18"`) match when the base
//!   condition is active and [`ResolutionContext::versions`] records
//!   a satisfying runtime version. External-specifier rewriting is
//!   not evaluated.
//! - Lifecycle scripts (`preinstall`, `prepare`, ...) live in `scripts`
//!   like any other entry; no script is executed or interpreted.

use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Which dependency section a [`PackageDependency`] came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum DepKind {
    /// `dependencies`
    Normal,
    /// `devDependencies`
    Dev,
    /// `peerDependencies`
    Peer,
    /// `optionalDependencies`
    Optional,
}

impl DepKind {
    pub fn name(self) -> &'static str {
        match self {
            DepKind::Normal => "dependencies",
            DepKind::Dev => "devDependencies",
            DepKind::Peer => "peerDependencies",
            DepKind::Optional => "optionalDependencies",
        }
    }
}

/// Classification of a dependency version spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepSpecKind {
    /// Semver range (`^1.2.3`, `~1`, `>=1 <2`, `1.x`, `*`, ...).
    SemverRange,
    /// `workspace:` protocol.
    Workspace,
    /// `file:`/`link:` local path.
    LocalPath,
    /// `git:`/`git+`/`github:`/`gitlab:`/`bitbucket:`/`gist:` source.
    Git,
    /// `npm:` alias (`npm:pkg@^1.0.0`).
    Alias,
    /// `http(s):` tarball URL.
    Url,
    /// Dist-tag or other non-semver specifier (`latest`, `beta`, ...).
    Tag,
}

impl DepSpecKind {
    /// Stable name for reporting.
    pub fn name(self) -> &'static str {
        match self {
            DepSpecKind::SemverRange => "semver",
            DepSpecKind::Workspace => "workspace",
            DepSpecKind::LocalPath => "path",
            DepSpecKind::Git => "git",
            DepSpecKind::Alias => "alias",
            DepSpecKind::Url => "url",
            DepSpecKind::Tag => "tag",
        }
    }
}

/// One dependency entry: package name -> version spec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackageDependency {
    pub name: String,
    /// Version spec exactly as written (`^1.0.0`, `workspace:*`, ...).
    pub spec: String,
    pub kind: DepKind,
}

impl PackageDependency {
    /// Classify the version spec: semver range vs. protocol specifier
    /// (`workspace:`/`file:`/`git:`/`npm:`/URL) vs. dist-tag. Specs
    /// stay verbatim — no range resolution is performed.
    pub fn spec_kind(&self) -> DepSpecKind {
        let s = self.spec.trim();
        let lower = s.to_ascii_lowercase();
        if lower.starts_with("workspace:") {
            DepSpecKind::Workspace
        } else if lower.starts_with("file:") || lower.starts_with("link:") {
            DepSpecKind::LocalPath
        } else if lower.starts_with("npm:") {
            DepSpecKind::Alias
        } else if lower.starts_with("git:")
            || lower.starts_with("git+")
            || lower.starts_with("github:")
            || lower.starts_with("gitlab:")
            || lower.starts_with("bitbucket:")
            || lower.starts_with("gist:")
        {
            DepSpecKind::Git
        } else if lower.starts_with("http://") || lower.starts_with("https://") {
            DepSpecKind::Url
        } else if semver_range_parses(s) {
            DepSpecKind::SemverRange
        } else {
            DepSpecKind::Tag
        }
    }
}

/// Ordered condition -> target pairs inside an `exports`/`imports`
/// condition object. npm evaluates conditions in declaration order —
/// the first matching condition wins — so insertion order is
/// significant (unlike subpath keys, which resolve by exact match).
#[derive(Debug, Clone, PartialEq)]
pub struct ConditionList(pub Vec<(String, ExportTarget)>);

impl ConditionList {
    /// Look up a condition's target by name (first occurrence wins).
    pub fn get(&self, name: &str) -> Option<&ExportTarget> {
        self.0.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }
}

impl serde::Serialize for ConditionList {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, target) in &self.0 {
            map.serialize_entry(key, target)?;
        }
        map.end()
    }
}

/// One target inside an `exports`/`imports` conditional map.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExportTarget {
    /// A file target (`"./dist/index.js"`).
    Path(String),
    /// `null` — the entry point is explicitly blocked.
    Blocked,
    /// A condition object evaluated in declaration order: the first
    /// condition active in the [`ResolutionContext`] wins (`"default"`
    /// always matches; `"base@range"` versioned conditions check
    /// [`ResolutionContext::versions`]). `*` substitution for pattern
    /// keys happens at the [`ExportMap`] level.
    Conditions(ConditionList),
    /// An array fallback list; entries are tried in order and the
    /// first that resolves wins (unresolvable entries are skipped).
    Fallbacks(Vec<ExportTarget>),
}

impl ExportTarget {
    /// One-line summary for text output.
    pub fn summary(&self) -> String {
        match self {
            ExportTarget::Path(p) => p.clone(),
            ExportTarget::Blocked => "blocked".to_string(),
            ExportTarget::Conditions(m) => format!(
                "conditions: {}",
                m.0.iter()
                    .map(|(k, _)| k.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            ExportTarget::Fallbacks(v) => format!("fallbacks: {} entries", v.len()),
        }
    }

    /// Resolve this target under `ctx`, following npm's condition
    /// semantics: condition objects pick the first declared condition
    /// that is active (or `"default"`), and fallback arrays return the
    /// first entry that resolves to a path or an explicit block.
    pub fn resolve(&self, ctx: &ResolutionContext) -> Resolution {
        self.resolve_subst(ctx, None)
    }

    /// `resolve` with an optional `*` capture (from a pattern key)
    /// substituted for every `*` in path targets.
    fn resolve_subst(&self, ctx: &ResolutionContext, capture: Option<&str>) -> Resolution {
        match self {
            ExportTarget::Path(p) => Resolution::Path(match capture {
                Some(c) => p.replace('*', c),
                None => p.clone(),
            }),
            ExportTarget::Blocked => Resolution::Blocked,
            ExportTarget::Conditions(list) => {
                for (name, target) in &list.0 {
                    if ctx.condition_matches(name) {
                        return target.resolve_subst(ctx, capture);
                    }
                }
                Resolution::Unresolved
            }
            ExportTarget::Fallbacks(items) => {
                for item in items {
                    match item.resolve_subst(ctx, capture) {
                        Resolution::Unresolved => continue,
                        other => return other,
                    }
                }
                Resolution::Unresolved
            }
        }
    }
}

/// The set of npm resolution conditions active for one resolution
/// context, plus runtime versions for versioned conditions such as
/// `"node@>=18"`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolutionContext {
    /// Active condition names: `"node"`, `"import"`, `"require"`,
    /// `"browser"`, `"types"`, `"module"`, custom names, ... .
    /// `"default"` need not be listed; it always matches.
    pub conditions: std::collections::BTreeSet<String>,
    /// Runtime versions for versioned conditions, keyed by runtime
    /// name (`"node"`, `"deno"`, `"bun"`, `"electron"`, ...). A
    /// versioned condition matches only when its base condition is
    /// active and the recorded version satisfies the range.
    pub versions: std::collections::BTreeMap<String, String>,
}

impl ResolutionContext {
    /// Node.js ESM resolution context (`"node"` + `"import"`).
    pub fn node_import() -> Self {
        Self::with(&["node", "import"])
    }

    /// Node.js CommonJS resolution context (`"node"` + `"require"`).
    pub fn node_require() -> Self {
        Self::with(&["node", "require"])
    }

    /// Browser-bundler context (`"browser"` + `"import"`).
    pub fn browser_import() -> Self {
        Self::with(&["browser", "import"])
    }

    /// Record a runtime version for versioned conditions
    /// (`"node@>=18"` matches when `"node"` is active and the given
    /// version satisfies the range).
    pub fn with_version(mut self, runtime: &str, version: &str) -> Self {
        self.versions
            .insert(runtime.to_string(), version.to_string());
        self
    }

    /// Whether condition `name` is active under this context.
    /// `"base@range"` is a versioned condition: the base must be
    /// active and `versions[base]` must satisfy `range`.
    /// `"default"` always matches.
    pub fn condition_matches(&self, name: &str) -> bool {
        if name == "default" {
            return true;
        }
        match name.split_once('@') {
            Some((base, range)) => {
                self.conditions.contains(base)
                    && self
                        .versions
                        .get(base)
                        .is_some_and(|v| version_satisfies(v, range))
            }
            None => self.conditions.contains(name),
        }
    }

    fn with(names: &[&str]) -> Self {
        ResolutionContext {
            conditions: names.iter().map(|s| s.to_string()).collect(),
            versions: std::collections::BTreeMap::new(),
        }
    }
}

/// Outcome of resolving one `exports`/`imports` target.
#[derive(Debug, Clone, PartialEq)]
pub enum Resolution {
    /// A concrete target path or external specifier.
    Path(String),
    /// `null` — the entry point is explicitly blocked.
    Blocked,
    /// No condition matched (and no `"default"` fallback resolved).
    Unresolved,
}

impl Resolution {
    /// One-line summary for text output.
    pub fn summary(&self) -> String {
        match self {
            Resolution::Path(p) => p.clone(),
            Resolution::Blocked => "blocked".to_string(),
            Resolution::Unresolved => "unresolved".to_string(),
        }
    }
}

// ---------------------------------------------------------------------------
// Minimal semver ranges for versioned conditions (`"node@>=18"`)
// ---------------------------------------------------------------------------

/// A parsed `major[.minor[.patch]]` triple; missing components are
/// `None` (wildcard position in a range).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ver {
    parts: [Option<u64>; 3],
}

/// Parse a dotted numeric version/range atom (`18`, `18.2`,
/// `18.2.3`, `v18.2.3`, `18.x`, `*`). Returns `None` for anything
/// else (prerelease tags are ignored — `18.2.3-rc.1` parses as
/// `18.2.3`).
fn parse_ver(s: &str) -> Option<Ver> {
    let s = s.trim().trim_start_matches('v');
    let s = s.split(['-', '+']).next().unwrap_or(s);
    let mut parts = [None; 3];
    let segs: Vec<&str> = s.split('.').collect();
    if segs.is_empty() || segs.len() > 3 {
        return None;
    }
    for (i, seg) in segs.iter().enumerate() {
        parts[i] = match *seg {
            "x" | "X" | "*" => None,
            n => Some(n.parse::<u64>().ok()?),
        };
    }
    Some(Ver { parts })
}

/// Compare two fully-specified triples.
fn cmp_ver(a: [u64; 3], b: [u64; 3]) -> std::cmp::Ordering {
    a.cmp(&b)
}

/// Strip a leading comparator operator, returning the version atom.
fn comparator_version(comp: &str) -> &str {
    for op in [">=", "<=", ">", "<", "=", "^", "~"] {
        if let Some(r) = comp.strip_prefix(op) {
            return r;
        }
    }
    comp
}

/// Whether `range` parses as a semver range in the documented
/// subset — used to distinguish semver specs from dist-tags.
/// Hyphen ranges (`1.2.3 - 2.0.0`) count as semver syntax even
/// though `version_satisfies` does not evaluate them.
fn semver_range_parses(range: &str) -> bool {
    if range.trim().is_empty() {
        return false;
    }
    if range.split_whitespace().any(|c| c == "-") {
        return true;
    }
    range.split("||").all(|alt| {
        alt.split_whitespace()
            .all(|comp| parse_ver(comparator_version(comp)).is_some())
    })
}

/// Does `version` (a concrete version string) satisfy the semver
/// `range` used by npm versioned conditions? Supports `||`
/// alternatives, comparator sets (`>=`, `<=`, `>`, `<`, `=`, `^`,
/// `~`, bare), partial versions, and `x`/`*` wildcards. Hyphen
/// ranges and prerelease matching are unmodeled (documented
/// approximation).
pub fn version_satisfies(version: &str, range: &str) -> bool {
    let v = match parse_ver(version) {
        // Missing trailing components count as 0 (`"18"` == `18.0.0`).
        Some(v) => [
            v.parts[0].unwrap_or(0),
            v.parts[1].unwrap_or(0),
            v.parts[2].unwrap_or(0),
        ],
        None => return false,
    };
    range
        .split("||")
        .any(|alt| alt.split_whitespace().all(|comp| comparator_holds(v, comp)))
}

/// Evaluate one range comparator (`>=1.2`, `^1.2.3`, `1.x`, ...)
/// against concrete version `v`.
fn comparator_holds(v: [u64; 3], comp: &str) -> bool {
    let (op, rest) = if let Some(r) = comp.strip_prefix(">=") {
        (">=", r)
    } else if let Some(r) = comp.strip_prefix("<=") {
        ("<=", r)
    } else if let Some(r) = comp.strip_prefix('>') {
        (">", r)
    } else if let Some(r) = comp.strip_prefix('<') {
        ("<", r)
    } else if let Some(r) = comp.strip_prefix('=') {
        ("=", r)
    } else if let Some(r) = comp.strip_prefix('^') {
        ("^", r)
    } else if let Some(r) = comp.strip_prefix('~') {
        ("~", r)
    } else {
        ("=", comp)
    };
    let Some(req) = parse_ver(rest) else {
        // Unparseable comparator: conservatively unsatisfied.
        return false;
    };
    let full = |default: u64| {
        [
            req.parts[0].unwrap_or(default),
            req.parts[1].unwrap_or(default),
            req.parts[2].unwrap_or(default),
        ]
    };
    // Quantized upper bound for partial-version inequalities:
    // `>1.2` means `>=1.3.0`, `<=1.2` means `<1.3.0`.
    let next = |i: usize| {
        let mut b = full(0);
        for j in (i..3).rev() {
            if req.parts[j].is_none() {
                b[j] = 0;
            } else {
                b[j] += 1;
                for slot in b.iter_mut().skip(j + 1) {
                    *slot = 0;
                }
                return b;
            }
        }
        b
    };
    let ord = cmp_ver(v, full(0));
    let partial_minor = req.parts[1].is_none();
    let partial_patch = req.parts[2].is_none();
    match op {
        ">=" => ord != std::cmp::Ordering::Less,
        "<=" => {
            if partial_minor {
                cmp_ver(v, next(0)) == std::cmp::Ordering::Less
            } else if partial_patch {
                cmp_ver(v, next(1)) == std::cmp::Ordering::Less
            } else {
                ord != std::cmp::Ordering::Greater
            }
        }
        ">" => {
            if partial_minor {
                cmp_ver(v, next(0)) != std::cmp::Ordering::Less
            } else if partial_patch {
                cmp_ver(v, next(1)) != std::cmp::Ordering::Less
            } else {
                ord == std::cmp::Ordering::Greater
            }
        }
        "<" => ord == std::cmp::Ordering::Less,
        "=" => {
            if req.parts.iter().all(Option::is_some) {
                ord == std::cmp::Ordering::Equal
            } else {
                // Partial: match the specified prefix.
                let mut ok = true;
                for i in 0..3 {
                    if let Some(p) = req.parts[i] {
                        ok &= v[i] == p;
                    } else {
                        break;
                    }
                }
                ok
            }
        }
        "^" => {
            // >= req, < breaking version: major>0 bumps major;
            // major 0 bumps minor (or patch when minor is 0).
            if ord == std::cmp::Ordering::Less {
                return false;
            }
            let upper = match req.parts {
                [None, ..] => return true,
                [Some(0), None, _] => [1, 0, 0],
                [Some(0), Some(0), None] => [0, 1, 0],
                [Some(0), Some(0), Some(p)] => [0, 0, p + 1],
                [Some(0), Some(m), _] => [0, m + 1, 0],
                [Some(mj), _, _] => [mj + 1, 0, 0],
            };
            cmp_ver(v, upper) == std::cmp::Ordering::Less
        }
        "~" => {
            // >= req, < next minor (or next major when minor absent).
            if ord == std::cmp::Ordering::Less {
                return false;
            }
            let upper = if req.parts[1].is_some() {
                [req.parts[0].unwrap_or(0), req.parts[1].unwrap() + 1, 0]
            } else {
                [req.parts[0].unwrap_or(0) + 1, 0, 0]
            };
            cmp_ver(v, upper) == std::cmp::Ordering::Less
        }
        _ => false,
    }
}

/// A parsed `exports` or `imports` field: entry-point key -> target
/// tree. For `exports` the keys are subpaths (`"."`, `"./feature"`); for
/// `imports` they are `#`-prefixed specifiers (`"#dep"`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExportMap {
    pub entries: BTreeMap<String, ExportTarget>,
}

impl ExportMap {
    /// Resolve one entry-point key (`"."`, `"./feature"`, `"#dep"`,
    /// ...) under `ctx`. Returns `None` when no literal key or
    /// wildcard pattern matches. Literal keys win over patterns;
    /// among pattern keys (`"./features/*"`) the one with the longest
    /// literal prefix before `*` wins, and the captured substring is
    /// substituted for every `*` in the target path.
    pub fn resolve(&self, key: &str, ctx: &ResolutionContext) -> Option<Resolution> {
        if let Some(t) = self.entries.get(key) {
            return Some(t.resolve(ctx));
        }
        self.resolve_pattern(key, ctx)
    }

    /// Match `key` against `*`-containing pattern keys. Only the
    /// first `*` in a key acts as the capture point (Node allows a
    /// single `*` per pattern key).
    fn resolve_pattern(&self, key: &str, ctx: &ResolutionContext) -> Option<Resolution> {
        let mut best: Option<(&String, &str)> = None;
        for k in self.entries.keys() {
            let Some(star) = k.find('*') else { continue };
            let (prefix, rest) = k.split_at(star);
            let suffix = &rest[1..];
            if !key.starts_with(prefix)
                || !key.ends_with(suffix)
                || key.len() < prefix.len() + suffix.len()
            {
                continue;
            }
            let capture = &key[prefix.len()..key.len() - suffix.len()];
            let better = match best {
                None => true,
                Some((bk, _)) => prefix.len() > bk.find('*').unwrap_or(0),
            };
            if better {
                best = Some((k, capture));
            }
        }
        let (pattern, capture) = best?;
        Some(self.entries.get(pattern)?.resolve_subst(ctx, Some(capture)))
    }
}

/// A parsed package.json manifest.
#[derive(Debug, Clone, Serialize)]
pub struct PackageModel {
    /// Path of the parsed manifest.
    pub manifest: PathBuf,
    /// Directory containing the manifest.
    pub manifest_dir: PathBuf,
    pub name: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    pub license: Option<String>,
    /// `"private": true` marker.
    pub private: bool,
    /// The `"type"` field as written (`"module"`, `"commonjs"`, ...).
    pub module_type: Option<String>,
    /// `main` entry point.
    pub main: Option<String>,
    /// `module` entry point (bundler convention).
    pub module: Option<String>,
    /// `types`/`typings` declaration entry point.
    pub types: Option<String>,
    /// Normalized `bin` entries: command name -> script path.
    pub bin: BTreeMap<String, String>,
    /// `scripts`: script name -> shell command.
    pub scripts: BTreeMap<String, String>,
    /// Workspace glob patterns as written.
    pub workspaces: Vec<String>,
    /// Workspace patterns resolved to directories containing a
    /// `package.json` (deduplicated, sorted).
    pub workspace_dirs: Vec<PathBuf>,
    /// `engines`: tool name -> version range (`node`, `npm`, ...).
    pub engines: BTreeMap<String, String>,
    /// `exports` conditional-export map, when present.
    pub exports: Option<ExportMap>,
    /// `imports` `#`-specifier map, when present.
    pub imports: Option<ExportMap>,
    /// All dependency entries across the four sections.
    pub dependencies: Vec<PackageDependency>,
}

impl PackageModel {
    /// Dependencies of one section, in declaration order is not
    /// preserved (entries are sorted by name within `dependencies`
    /// insertion order of the JSON object — serde_json preserves it via
    /// `Map`'s ordering only when the `preserve_order` feature is on;
    /// callers should not rely on ordering).
    pub fn dependencies_of(&self, kind: DepKind) -> impl Iterator<Item = &PackageDependency> {
        self.dependencies.iter().filter(move |d| d.kind == kind)
    }

    /// The ordered script names `npm run <name>` would execute:
    /// `pre<name>`, `<name>`, `post<name>`, filtered to entries that
    /// exist in `scripts` (npm skips undefined hooks). Applies
    /// uniformly to lifecycle names too (`install`, `prepare`,
    /// `prepublish`, ...).
    pub fn script_sequence(&self, name: &str) -> Vec<String> {
        [
            format!("pre{name}"),
            name.to_string(),
            format!("post{name}"),
        ]
        .into_iter()
        .filter(|s| self.scripts.contains_key(s))
        .collect()
    }
}

fn get_str<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(|x| x.as_str())
}

fn get_bool(v: &serde_json::Value, key: &str) -> bool {
    v.get(key).and_then(|x| x.as_bool()).unwrap_or(false)
}

fn get_obj<'a>(
    v: &'a serde_json::Value,
    key: &str,
) -> Option<&'a serde_json::Map<String, serde_json::Value>> {
    v.get(key).and_then(|x| x.as_object())
}

fn get_str_map(v: &serde_json::Value, key: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(obj) = get_obj(v, key) {
        for (k, val) in obj {
            if let Some(s) = val.as_str() {
                out.insert(k.clone(), s.to_string());
            }
        }
    }
    out
}

/// Parse a package.json manifest. `path` may be the manifest file or a
/// directory containing `package.json`.
pub fn parse_package_json(path: &Path) -> io::Result<PackageModel> {
    let manifest = if path.is_dir() {
        path.join("package.json")
    } else {
        path.to_path_buf()
    };
    let text = fs::read_to_string(&manifest).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("could not read {}: {e}", manifest.display()),
        )
    })?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid JSON in {}: {e}", manifest.display()),
        )
    })?;
    let Some(obj) = value.as_object() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "{}: top-level value must be a JSON object",
                manifest.display()
            ),
        ));
    };
    let root = serde_json::Value::Object(obj.clone());

    // `exports`/`imports` re-parse from the raw text: `Value` sorts
    // object keys, which would corrupt condition evaluation order.
    // The tolerant visitors above cannot fail on well-formed JSON.
    let conditional_maps: ExportsImports = serde_json::from_str(&text).unwrap_or_default();

    let name = get_str(&root, "name").map(str::to_string);
    let private = get_bool(&root, "private");

    // bin: string form binds the package's unscoped name.
    let mut bin = BTreeMap::new();
    match root.get("bin") {
        Some(serde_json::Value::String(s)) => {
            let key = name
                .as_deref()
                .and_then(|n| n.rsplit('/').next())
                .unwrap_or("bin")
                .to_string();
            bin.insert(key, s.clone());
        }
        Some(serde_json::Value::Object(m)) => {
            for (k, v) in m {
                if let Some(s) = v.as_str() {
                    bin.insert(k.clone(), s.to_string());
                }
            }
        }
        _ => {}
    }

    // workspaces: array form or {"packages": [...]}.
    let mut workspaces = Vec::new();
    match root.get("workspaces") {
        Some(serde_json::Value::Array(items)) => {
            for item in items {
                if let Some(s) = item.as_str() {
                    workspaces.push(s.to_string());
                }
            }
        }
        Some(serde_json::Value::Object(m)) => {
            if let Some(serde_json::Value::Array(items)) = m.get("packages") {
                for item in items {
                    if let Some(s) = item.as_str() {
                        workspaces.push(s.to_string());
                    }
                }
            }
        }
        _ => {}
    }

    let manifest_dir = manifest.parent().unwrap_or(Path::new(".")).to_path_buf();
    let workspace_dirs = resolve_workspaces(&workspaces, &manifest_dir);

    let mut dependencies = Vec::new();
    for (key, kind) in [
        ("dependencies", DepKind::Normal),
        ("devDependencies", DepKind::Dev),
        ("peerDependencies", DepKind::Peer),
        ("optionalDependencies", DepKind::Optional),
    ] {
        if let Some(m) = get_obj(&root, key) {
            for (dep_name, spec) in m {
                if let Some(spec) = spec.as_str() {
                    dependencies.push(PackageDependency {
                        name: dep_name.clone(),
                        spec: spec.to_string(),
                        kind,
                    });
                }
            }
        }
    }

    let types = get_str(&root, "types")
        .or_else(|| get_str(&root, "typings"))
        .map(str::to_string);

    Ok(PackageModel {
        manifest,
        manifest_dir,
        name,
        version: get_str(&root, "version").map(str::to_string),
        description: get_str(&root, "description").map(str::to_string),
        license: get_str(&root, "license").map(str::to_string),
        private,
        module_type: get_str(&root, "type").map(str::to_string),
        main: get_str(&root, "main").map(str::to_string),
        module: get_str(&root, "module").map(str::to_string),
        types,
        bin,
        scripts: get_str_map(&root, "scripts"),
        workspaces,
        workspace_dirs,
        engines: get_str_map(&root, "engines"),
        exports: conditional_maps.exports.and_then(|m| m.0),
        imports: conditional_maps.imports.and_then(|m| m.0),
        dependencies,
    })
}

/// `exports`/`imports` fields parsed with declaration order intact.
/// `serde_json::Value`/`Map` sorts object keys (the `preserve_order`
/// feature is intentionally not enabled workspace-wide — it would
/// change `Variant::to_canonical_string`, a persisted fact key), but
/// streaming deserialization still yields map entries in document
/// order, which condition evaluation requires.
#[derive(Deserialize, Default)]
struct ExportsImports {
    #[serde(default)]
    exports: Option<OrderedExportMap<false>>,
    #[serde(default)]
    imports: Option<OrderedExportMap<true>>,
}

/// One `exports`/`imports` field deserialized in document order.
/// `IMPORTS` distinguishes `#`-specifier maps from `.`-subpath maps.
/// Unsupported shapes (numbers, arrays at the top level, ...) map to
/// `None`, matching the previous tolerant subset behavior.
struct OrderedExportMap<const IMPORTS: bool>(Option<ExportMap>);

impl<'de, const IMPORTS: bool> Deserialize<'de> for OrderedExportMap<IMPORTS> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct V<const I: bool>;
        impl<'de, const I: bool> Visitor<'de> for V<I> {
            type Value = OrderedExportMap<I>;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a string or object")
            }

            fn visit_str<E>(self, s: &str) -> Result<Self::Value, E> {
                // Bare string -> "." subpath sugar.
                Ok(OrderedExportMap(Some(ExportMap {
                    entries: BTreeMap::from([(".".to_string(), ExportTarget::Path(s.to_string()))]),
                })))
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut pairs = Vec::new();
                while let Some((key, target)) = map.next_entry::<String, ExportTarget>()? {
                    pairs.push((key, target));
                }
                let entries = if I || pairs.iter().any(|(k, _)| k.starts_with('.')) {
                    // `#`-specifier keys (imports) or `.`-prefixed
                    // subpath keys (exports); other keys are recorded
                    // verbatim. Key lookup is exact-match, so sorting
                    // is harmless here.
                    pairs.into_iter().collect()
                } else {
                    // Bare conditions object -> sugar for ".".
                    BTreeMap::from([(
                        ".".to_string(),
                        ExportTarget::Conditions(ConditionList(pairs)),
                    )])
                };
                Ok(OrderedExportMap(Some(ExportMap { entries })))
            }

            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(OrderedExportMap(None))
            }

            fn visit_none<E>(self) -> Result<Self::Value, E> {
                Ok(OrderedExportMap(None))
            }

            fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
                Ok(OrderedExportMap(None))
            }

            fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
                Ok(OrderedExportMap(None))
            }

            fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
                Ok(OrderedExportMap(None))
            }

            fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
                Ok(OrderedExportMap(None))
            }

            fn visit_seq<A>(self, _: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                Ok(OrderedExportMap(None))
            }
        }
        deserializer.deserialize_any(V::<IMPORTS>)
    }
}

impl<'de> Deserialize<'de> for ExportTarget {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = ExportTarget;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a string, null, array, or object")
            }

            fn visit_str<E>(self, s: &str) -> Result<Self::Value, E> {
                Ok(ExportTarget::Path(s.to_string()))
            }

            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(ExportTarget::Blocked)
            }

            fn visit_none<E>(self) -> Result<Self::Value, E> {
                Ok(ExportTarget::Blocked)
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element::<ExportTarget>()? {
                    items.push(item);
                }
                Ok(ExportTarget::Fallbacks(items))
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut pairs = Vec::new();
                while let Some((key, target)) = map.next_entry::<String, ExportTarget>()? {
                    pairs.push((key, target));
                }
                Ok(ExportTarget::Conditions(ConditionList(pairs)))
            }

            // Scalars other than strings are invalid targets; record
            // them as blocked rather than failing the whole manifest.
            fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
                Ok(ExportTarget::Blocked)
            }

            fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
                Ok(ExportTarget::Blocked)
            }

            fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
                Ok(ExportTarget::Blocked)
            }

            fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
                Ok(ExportTarget::Blocked)
            }
        }
        deserializer.deserialize_any(V)
    }
}

/// Resolve workspace glob patterns to directories containing a
/// `package.json`. Supports literal segments and single-segment `*`
/// wildcards; patterns containing `**` or other glob syntax resolve
/// nothing (they remain recorded in [`PackageModel::workspaces`]).
fn resolve_workspaces(patterns: &[String], manifest_dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for pattern in patterns {
        let segments: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
        if segments.iter().any(|s| s.contains("**")) {
            continue;
        }
        let mut dirs = vec![manifest_dir.to_path_buf()];
        for seg in &segments {
            let mut next = Vec::new();
            for dir in &dirs {
                if *seg == "*" {
                    if let Ok(read) = fs::read_dir(dir) {
                        for e in read.flatten() {
                            let p = e.path();
                            if p.is_dir() {
                                next.push(p);
                            }
                        }
                    }
                } else {
                    let candidate = dir.join(seg);
                    if candidate.is_dir() {
                        next.push(candidate);
                    }
                }
            }
            dirs = next;
        }
        for dir in dirs {
            if dir.join("package.json").is_file() && !out.contains(&dir) {
                out.push(dir);
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_manifest(dir: &Path, text: &str) -> PathBuf {
        let path = dir.join("package.json");
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn parses_metadata_scripts_and_deps() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let manifest = write_manifest(
            &dir,
            r#"{
                "name": "@scope/my-app",
                "version": "1.2.3",
                "description": "demo",
                "private": true,
                "type": "module",
                "main": "dist/index.js",
                "types": "dist/index.d.ts",
                "bin": "./cli.js",
                "scripts": {"build": "tsc", "test": "node --test"},
                "dependencies": {"react": "^18.2.0"},
                "devDependencies": {"typescript": "~5.0.0"},
                "peerDependencies": {"react-dom": ">=18"},
                "optionalDependencies": {"fsevents": "^2.3.2"},
                "engines": {"node": ">=18"},
                "exports": {".": "./dist/index.js"}
            }"#,
        );
        let model = parse_package_json(&manifest).unwrap();
        assert_eq!(model.name.as_deref(), Some("@scope/my-app"));
        assert_eq!(model.version.as_deref(), Some("1.2.3"));
        assert!(model.private);
        assert_eq!(model.module_type.as_deref(), Some("module"));
        assert_eq!(model.main.as_deref(), Some("dist/index.js"));
        assert_eq!(model.types.as_deref(), Some("dist/index.d.ts"));
        // String bin binds the unscoped package name.
        assert_eq!(
            model.bin.get("my-app").map(String::as_str),
            Some("./cli.js")
        );
        assert_eq!(model.scripts.get("build").map(String::as_str), Some("tsc"));
        assert_eq!(model.engines.get("node").map(String::as_str), Some(">=18"));
        assert!(model.exports.is_some());
        assert_eq!(model.dependencies.len(), 4);
        assert_eq!(model.dependencies_of(DepKind::Dev).count(), 1);
        assert_eq!(model.dependencies_of(DepKind::Peer).count(), 1);
        assert_eq!(model.dependencies_of(DepKind::Optional).count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn object_bin_and_typings_fallback() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-bin-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let manifest = write_manifest(
            &dir,
            r#"{"name": "tool", "typings": "index.d.ts",
                "bin": {"tool": "./bin/tool.js", "tool-admin": "./bin/admin.js"}}"#,
        );
        let model = parse_package_json(&manifest).unwrap();
        assert_eq!(model.bin.len(), 2);
        assert_eq!(model.types.as_deref(), Some("index.d.ts"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_workspace_globs() {
        let root = std::env::temp_dir().join(format!("strata-pkg-ws-{}", std::process::id()));
        let pkgs = root.join("packages");
        fs::create_dir_all(pkgs.join("a")).unwrap();
        fs::create_dir_all(pkgs.join("b")).unwrap();
        fs::create_dir_all(pkgs.join("not-a-package")).unwrap();
        write_manifest(&root, r#"{"name": "root", "workspaces": ["packages/*"]}"#);
        write_manifest(&pkgs.join("a"), r#"{"name": "a"}"#);
        write_manifest(&pkgs.join("b"), r#"{"name": "b"}"#);
        write_manifest(&pkgs.join("not-a-package"), r#"{"name": "x"}"#);

        let model = parse_package_json(&root.join("package.json")).unwrap();
        assert_eq!(model.workspaces, vec!["packages/*".to_string()]);
        // `*` expands one level; only dirs with package.json resolve.
        assert_eq!(model.workspace_dirs.len(), 3);
        assert!(model.workspace_dirs.contains(&pkgs.join("a")));
        assert!(model.workspace_dirs.contains(&pkgs.join("b")));
        assert!(model.workspace_dirs.contains(&pkgs.join("not-a-package")));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn object_form_workspaces_and_double_star_skipped() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-ws2-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let manifest = write_manifest(
            &dir,
            r#"{"name": "root", "workspaces": {"packages": ["apps/**", "libs/*"]}}"#,
        );
        let model = parse_package_json(&manifest).unwrap();
        assert_eq!(model.workspaces.len(), 2);
        // `**` is unresolvable in the documented subset.
        assert!(model.workspace_dirs.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn malformed_json_and_non_object_error() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-bad-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let bad = write_manifest(&dir, "{not json");
        assert!(parse_package_json(&bad).is_err());
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let nonobj = write_manifest(&sub, "[1,2,3]");
        assert!(parse_package_json(&nonobj).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn exports_string_sugar_and_subpath_map() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-exp-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let manifest = write_manifest(&dir, r#"{"name": "x", "exports": "./index.js"}"#);
        let model = parse_package_json(&manifest).unwrap();
        let exports = model.exports.unwrap();
        assert_eq!(
            exports.entries.get("."),
            Some(&ExportTarget::Path("./index.js".to_string()))
        );

        let manifest = write_manifest(
            &dir,
            r#"{"name": "x", "exports": {
                ".": {"import": "./esm.js", "require": "./cjs.js", "default": "./index.js"},
                "./feature": "./feature.js",
                "./blocked": null,
                "./fb": ["./missing.js", {"node": "./node.js", "default": "./fb.js"}]
            }}"#,
        );
        let model = parse_package_json(&manifest).unwrap();
        let exports = model.exports.unwrap();
        assert_eq!(exports.entries.len(), 4);
        match exports.entries.get(".").unwrap() {
            ExportTarget::Conditions(c) => {
                assert_eq!(
                    c.get("import"),
                    Some(&ExportTarget::Path("./esm.js".to_string()))
                );
                assert_eq!(
                    c.get("require"),
                    Some(&ExportTarget::Path("./cjs.js".to_string()))
                );
            }
            other => panic!("expected conditions, got {other:?}"),
        }
        assert_eq!(
            exports.entries.get("./feature"),
            Some(&ExportTarget::Path("./feature.js".to_string()))
        );
        assert_eq!(
            exports.entries.get("./blocked"),
            Some(&ExportTarget::Blocked)
        );
        match exports.entries.get("./fb").unwrap() {
            ExportTarget::Fallbacks(v) => assert_eq!(v.len(), 2),
            other => panic!("expected fallbacks, got {other:?}"),
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn imports_hash_specifiers() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-imp-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let manifest = write_manifest(
            &dir,
            r##"{"name": "x", "imports": {
                "#dep": {"node": "dep-node-native", "default": "dep-polyfill"},
                "#internal/*": "./src/*.js"
            }}"##,
        );
        let model = parse_package_json(&manifest).unwrap();
        let imports = model.imports.unwrap();
        assert_eq!(imports.entries.len(), 2);
        match imports.entries.get("#dep").unwrap() {
            ExportTarget::Conditions(c) => {
                assert_eq!(
                    c.get("default"),
                    Some(&ExportTarget::Path("dep-polyfill".to_string()))
                );
            }
            other => panic!("expected conditions, got {other:?}"),
        }
        assert_eq!(
            imports.entries.get("#internal/*"),
            Some(&ExportTarget::Path("./src/*.js".to_string()))
        );
        // Exports untouched.
        assert!(model.exports.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn directory_argument_finds_manifest() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-dir-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        write_manifest(&dir, r#"{"name": "dirarg"}"#);
        let model = parse_package_json(&dir).unwrap();
        assert_eq!(model.name.as_deref(), Some("dirarg"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn condition_order_is_declaration_order() {
        // `"node"` precedes `"import"` in the file; sorted key order
        // would pick `"import"` first. npm semantics pick `"node"`.
        let dir = std::env::temp_dir().join(format!("strata-pkg-ord-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let manifest = write_manifest(
            &dir,
            r#"{"name": "x", "exports": {".": {"node": "./n.js", "import": "./i.js", "default": "./d.js"}}}"#,
        );
        let model = parse_package_json(&manifest).unwrap();
        let exports = model.exports.unwrap();
        let target = exports.entries.get(".").unwrap();
        assert_eq!(
            target.resolve(&ResolutionContext::node_import()),
            Resolution::Path("./n.js".to_string())
        );
        assert_eq!(
            target.resolve(&ResolutionContext::browser_import()),
            Resolution::Path("./i.js".to_string())
        );
        // No active condition -> default.
        assert_eq!(
            target.resolve(&ResolutionContext::default()),
            Resolution::Path("./d.js".to_string())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_blocked_fallbacks_and_unresolved() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-res-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let manifest = write_manifest(
            &dir,
            r#"{"name": "x", "exports": {
                ".": {"import": "./esm.js", "require": "./cjs.js"},
                "./secret": null,
                "./fb": [{"browser": "./web.js"}, "./fb.js"],
                "./strict": {"browser": "./web.js"},
                "./nested": {"node": {"import": "./n-esm.js", "default": "./n.js"}, "default": "./d.js"}
            }}"#,
        );
        let model = parse_package_json(&manifest).unwrap();
        let exports = model.exports.unwrap();
        let import_ctx = ResolutionContext::node_import();
        let require_ctx = ResolutionContext::node_require();

        assert_eq!(
            exports.resolve(".", &import_ctx),
            Some(Resolution::Path("./esm.js".to_string()))
        );
        assert_eq!(
            exports.resolve(".", &require_ctx),
            Some(Resolution::Path("./cjs.js".to_string()))
        );
        // `null` blocks the subpath.
        assert_eq!(
            exports.resolve("./secret", &import_ctx),
            Some(Resolution::Blocked)
        );
        // Fallback array: first entry unresolvable under node -> second wins.
        assert_eq!(
            exports.resolve("./fb", &import_ctx),
            Some(Resolution::Path("./fb.js".to_string()))
        );
        // No matching condition and no default -> unresolved.
        assert_eq!(
            exports.resolve("./strict", &import_ctx),
            Some(Resolution::Unresolved)
        );
        // Nested condition objects resolve recursively.
        assert_eq!(
            exports.resolve("./nested", &import_ctx),
            Some(Resolution::Path("./n-esm.js".to_string()))
        );
        assert_eq!(
            exports.resolve("./nested", &require_ctx),
            Some(Resolution::Path("./n.js".to_string()))
        );
        // Missing key -> None.
        assert_eq!(exports.resolve("./absent", &import_ctx), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wildcard_subpath_patterns() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-glob-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let manifest = write_manifest(
            &dir,
            r#"{"name": "x", "exports": {
                "./features/*": "./dist/features/*.js",
                "./features/auth/*": "./auth/*.js",
                "./features/special": "./dist/special.js",
                "./deep/*": {"node": "./deep-node/*.mjs", "default": "./deep/*/alt-*.js"},
                "./dep": null
            }}"#,
        );
        let model = parse_package_json(&manifest).unwrap();
        let exports = model.exports.unwrap();
        let ctx = ResolutionContext::node_import();

        // `*` captures the request tail; every `*` in the target is
        // replaced (multiple `*` in the target is supported).
        assert_eq!(
            exports.resolve("./features/ui/button", &ctx),
            Some(Resolution::Path("./dist/features/ui/button.js".to_string()))
        );
        // Among matching patterns the longest literal prefix wins.
        assert_eq!(
            exports.resolve("./features/auth/login", &ctx),
            Some(Resolution::Path("./auth/login.js".to_string()))
        );
        // A literal key wins over a pattern.
        assert_eq!(
            exports.resolve("./features/special", &ctx),
            Some(Resolution::Path("./dist/special.js".to_string()))
        );
        // Conditions inside a pattern target still evaluate; capture
        // propagates through them.
        assert_eq!(
            exports.resolve("./deep/a/b", &ctx),
            Some(Resolution::Path("./deep-node/a/b.mjs".to_string()))
        );
        assert_eq!(
            exports.resolve("./deep/a/b", &ResolutionContext::browser_import()),
            Some(Resolution::Path("./deep/a/b/alt-a/b.js".to_string()))
        );
        // Pattern keys do not shadow unrelated literals.
        assert_eq!(exports.resolve("./dep", &ctx), Some(Resolution::Blocked));
        assert_eq!(exports.resolve("./other/x", &ctx), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn versioned_conditions() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-ver-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let manifest = write_manifest(
            &dir,
            r#"{"name": "x", "exports": {".": {
                "node@>=20": "./node20.mjs",
                "node@>=18": "./node18.mjs",
                "deno@>=2": "./deno.mjs",
                "default": "./fallback.js"
            }}}"#,
        );
        let model = parse_package_json(&manifest).unwrap();
        let exports = model.exports.unwrap();

        // No recorded version: versioned conditions never match.
        assert_eq!(
            exports.resolve(".", &ResolutionContext::node_import()),
            Some(Resolution::Path("./fallback.js".to_string()))
        );
        // First satisfying versioned condition wins (declaration order).
        let ctx = ResolutionContext::node_import().with_version("node", "20.5.1");
        assert_eq!(
            exports.resolve(".", &ctx),
            Some(Resolution::Path("./node20.mjs".to_string()))
        );
        let ctx = ResolutionContext::node_import().with_version("node", "18.19.0");
        assert_eq!(
            exports.resolve(".", &ctx),
            Some(Resolution::Path("./node18.mjs".to_string()))
        );
        let ctx = ResolutionContext::node_import().with_version("node", "16.0.0");
        assert_eq!(
            exports.resolve(".", &ctx),
            Some(Resolution::Path("./fallback.js".to_string()))
        );
        // Other runtimes' versioned conditions need their own base.
        let ctx = ResolutionContext {
            conditions: ["deno".to_string()].into_iter().collect(),
            versions: [("deno".to_string(), "2.1.0".to_string())]
                .into_iter()
                .collect(),
        };
        assert_eq!(
            exports.resolve(".", &ctx),
            Some(Resolution::Path("./deno.mjs".to_string()))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn semver_ranges() {
        use super::version_satisfies as sat;
        assert!(sat("20.1.0", ">=18"));
        assert!(sat("18.0.0", ">=18.0.0 <19"));
        assert!(!sat("17.9.9", ">=18"));
        assert!(sat("1.2.3", "^1.2.0"));
        assert!(!sat("2.0.0", "^1.2.0"));
        assert!(sat("0.2.9", "^0.2.0"));
        assert!(!sat("0.3.0", "^0.2.0"));
        assert!(sat("0.0.3", "^0.0.3"));
        assert!(!sat("0.0.9", "^0.0.3"));
        assert!(sat("1.2.9", "~1.2.0"));
        assert!(!sat("1.3.0", "~1.2.0"));
        assert!(sat("1.9.0", "~1"));
        assert!(sat("2.0.0", ">=1 <3 || >=4"));
        assert!(sat("5.0.0", ">=1 <3 || >=4"));
        assert!(!sat("3.5.0", ">=1 <3 || >=4"));
        assert!(sat("1.2.3", "1.2.x"));
        assert!(!sat("1.3.0", "1.2.x"));
        assert!(sat("9.9.9", "*"));
        assert!(sat("1.0.0", ""));
        assert!(!sat("not-a-version", ">=1"));
        // Partial-version inequalities quantize per npm rules.
        assert!(sat("1.3.0", ">1.2"));
        assert!(!sat("1.2.9", ">1.2"));
        assert!(sat("1.2.9", "<=1.2"));
        assert!(!sat("1.3.0", "<=1.2"));
    }

    #[test]
    fn script_sequence_orders_pre_post() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-scr-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        write_manifest(
            &dir,
            r#"{"name": "x", "scripts": {
                "build": "tsc",
                "prebuild": "clean",
                "postbuild": "notify",
                "pretest": "setup",
                "test": "jest"
            }}"#,
        );
        let model = parse_package_json(&dir).unwrap();
        assert_eq!(
            model.script_sequence("build"),
            vec!["prebuild", "build", "postbuild"]
        );
        // Undefined hooks are skipped.
        assert_eq!(model.script_sequence("test"), vec!["pretest", "test"]);
        // Unknown script -> empty.
        assert!(model.script_sequence("lint").is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dependency_spec_kinds() {
        let dir = std::env::temp_dir().join(format!("strata-pkg-spec-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        write_manifest(
            &dir,
            r#"{"name": "x", "dependencies": {
                "react": "^18.2.0",
                "left-pad": "1.3.0 - 1.4.0",
                "internal": "workspace:*",
                "local": "file:../local",
                "linked": "link:./vendor/x",
                "aliased": "npm:real-pkg@^2.0.0",
                "gh": "github:user/repo",
                "tarball": "https://example.com/x.tgz",
                "beta": "beta"
            }}"#,
        );
        let model = parse_package_json(&dir).unwrap();
        let kinds: Vec<(&str, DepSpecKind)> = model
            .dependencies
            .iter()
            .map(|d| (d.name.as_str(), d.spec_kind()))
            .collect();
        // `dependencies` is a BTreeMap-backed list — sorted by name.
        assert_eq!(
            kinds,
            vec![
                ("aliased", DepSpecKind::Alias),
                ("beta", DepSpecKind::Tag),
                ("gh", DepSpecKind::Git),
                ("internal", DepSpecKind::Workspace),
                ("left-pad", DepSpecKind::SemverRange),
                ("linked", DepSpecKind::LocalPath),
                ("local", DepSpecKind::LocalPath),
                ("react", DepSpecKind::SemverRange),
                ("tarball", DepSpecKind::Url),
            ]
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
