//! Rust crate-level (Tier 3-lite) resolution: module tree and `use` paths.
//!
//! Loads a crate root (`lib.rs`/`main.rs`), follows `mod name;` declarations
//! to sibling files, and resolves `use` paths (`crate::`, `self::`,
//! `super::`, plain paths, `::*`, braced groups) to files and symbols.
//!
//! This is syntax-directed resolution, not type checking: it answers "which
//! file/symbol does this path name" for the common cases and reports what it
//! cannot resolve rather than guessing.

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};

use crate::depth::DepthGuard;
use crate::rust::{RustFile, SymbolKind};

/// Highest tier supported by crate-level resolution. Syntax-directed, not
/// type-checked — see module docs.
pub const SUPPORTED_TIER: crate::rust::Tier = crate::rust::Tier::Three;

/// A `use` path resolved to a concrete file and optional symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    /// File containing the resolved module or symbol.
    pub file: PathBuf,
    /// Module path (e.g. `crate::format`), `""` for the crate root.
    pub module: String,
    /// Resolved symbol name, if the path ends in one.
    pub symbol: Option<String>,
    pub symbol_kind: Option<SymbolKind>,
    /// Local binding name from a `use path as alias` declaration, if any.
    /// `None` when the path is imported under its own final segment.
    pub alias: Option<String>,
}

/// A loaded Rust crate: all reachable module files plus the module map.
pub struct RustProject {
    /// Crate root file (`lib.rs` or `main.rs`).
    pub root: PathBuf,
    /// All loaded files keyed by absolute path.
    pub files: BTreeMap<PathBuf, RustFile>,
    /// Module path -> file. The crate root is `""`.
    pub modules: BTreeMap<String, PathBuf>,
    /// `mod name;` declarations whose file could not be found (e.g. generated
    /// sources not yet produced). Recorded, not fatal.
    pub unresolved_modules: Vec<(PathBuf, String)>,
    /// Reverse index for [`RustProject::module_of`]: canonicalized file
    /// path -> module path. Built once at load; the first module path
    /// (in `modules` order) wins on collisions, matching the previous
    /// linear `find` semantics.
    file_to_module: BTreeMap<PathBuf, String>,
}

impl RustProject {
    /// Load a crate starting at `root` (typically `src/lib.rs` or
    /// `src/main.rs`), recursively following `mod name;` declarations.
    pub fn load(root: &Path) -> io::Result<Self> {
        let root = root.canonicalize()?;
        let mut files = BTreeMap::new();
        let mut modules = BTreeMap::new();
        let mut unresolved = Vec::new();
        let mut queue = VecDeque::new();

        modules.insert(String::new(), root.clone());
        queue.push_back((String::new(), root.clone()));

        while let Some((mod_path, path)) = queue.pop_front() {
            if files.contains_key(&path) {
                continue;
            }
            let file = RustFile::parse(&path)?;
            let dir = module_dir(&path);
            for decl in file.module_decls() {
                let child = child_module_path(&mod_path, &decl);
                let candidates = [
                    dir.join(format!("{decl}.rs")),
                    dir.join(&decl).join("mod.rs"),
                ];
                match candidates.iter().find(|p| p.is_file()) {
                    Some(found) => {
                        let found = found.canonicalize().unwrap_or_else(|_| found.clone());
                        modules.insert(child.clone(), found.clone());
                        queue.push_back((child, found));
                    }
                    None => unresolved.push((path.clone(), decl)),
                }
            }
            files.insert(path, file);
        }

        let file_to_module = modules.iter().map(|(m, p)| (p.clone(), m.clone())).fold(
            BTreeMap::new(),
            |mut acc, (p, m)| {
                acc.entry(p).or_insert(m);
                acc
            },
        );
        Ok(RustProject {
            root,
            files,
            modules,
            unresolved_modules: unresolved,
            file_to_module,
        })
    }

    /// Module path for a file, or `None` if the file is not part of the crate.
    pub fn module_of(&self, file: &Path) -> Option<&str> {
        let canon = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
        self.file_to_module.get(&canon).map(String::as_str)
    }

    /// Resolve all paths in a `use` declaration text (e.g.
    /// `std::io::{self, BufRead}` or `crate::format::format_name`).
    ///
    /// Returns one [`Resolution`] per imported path. External-crate paths
    /// (first segment not `crate`/`self`/`super` and not a crate module)
    /// resolve with `file` set to the importing file and `symbol: None` —
    /// they are recorded as external, not resolved.
    pub fn resolve_use(&self, from_file: &Path, use_text: &str) -> Vec<Resolution> {
        let path = use_text
            .trim()
            .strip_prefix("use")
            .unwrap_or(use_text.trim())
            .trim_end_matches(';')
            .trim();
        let mut out = Vec::new();
        for single in split_use_paths(path) {
            if let Some(r) = self.resolve_single(from_file, &single) {
                out.push(r);
            }
        }
        out
    }

    fn resolve_single(&self, from_file: &Path, path: &str) -> Option<Resolution> {
        let (path, alias) = split_use_alias(path);
        let mut segments: Vec<&str> = path.split("::").filter(|s| !s.is_empty()).collect();
        if segments.is_empty() {
            return None;
        }

        // Determine the base module for relative prefixes.
        let from_mod = self.module_of(from_file).unwrap_or("").to_string();
        let mut base = match segments[0] {
            "crate" => {
                segments.remove(0);
                String::new()
            }
            "self" => {
                segments.remove(0);
                from_mod.clone()
            }
            "super" => {
                segments.remove(0);
                parent_module(&from_mod)
            }
            _ => {
                // Plain paths in `use` are crate-relative in Rust 2018.
                String::new()
            }
        };

        // A bare `crate`/`self`/`super` path — the base `import_glob`
        // extracts from `use super::*`-style globs — resolves to the
        // base module itself.
        if segments.is_empty() {
            let file = self.modules.get(&base)?.clone();
            return Some(Resolution {
                file,
                module: base,
                symbol: None,
                symbol_kind: None,
                alias: alias.clone(),
            });
        }

        // Walk module segments; the last segment may be a symbol or `*`.
        while segments.len() > 1 {
            let seg = segments.remove(0);
            if seg == "*" {
                return None;
            }
            let child = join_module(&base, seg);
            if self.modules.contains_key(&child) {
                base = child;
            } else {
                // Could be an external crate or unresolved module.
                return Some(Resolution {
                    file: from_file.to_path_buf(),
                    module: base,
                    symbol: None,
                    symbol_kind: None,
                    alias: alias.clone(),
                });
            }
        }

        let last = segments.remove(0);
        if last == "*" || last == "self" {
            // `use a::*` or `use a::self` resolves to the module itself.
            let file = self.modules.get(&base)?.clone();
            return Some(Resolution {
                file,
                module: base,
                symbol: None,
                symbol_kind: None,
                alias: alias.clone(),
            });
        }

        // Last segment could be a submodule or a symbol in `base`.
        let child_mod = join_module(&base, last);
        if let Some(file) = self.modules.get(&child_mod) {
            return Some(Resolution {
                file: file.clone(),
                module: child_mod,
                symbol: None,
                symbol_kind: None,
                alias: alias.clone(),
            });
        }

        let file = self.modules.get(&base)?.clone();
        let rust_file = self.files.get(&file)?;
        let symbol = rust_file
            .symbols()
            .into_iter()
            .find(|s| s.name == last || s.name == format!("{last} as _"));
        Some(Resolution {
            file,
            module: base,
            symbol: symbol.as_ref().map(|s| s.name.clone()),
            symbol_kind: symbol.map(|s| s.kind),
            alias,
        })
    }
}

/// Directory in which `mod name;` declarations inside `file` are resolved.
fn module_dir(file: &Path) -> PathBuf {
    let parent = file.parent().unwrap_or_else(|| Path::new("."));
    match file.file_stem().and_then(|s| s.to_str()) {
        Some("mod") | Some("lib") | Some("main") => parent.to_path_buf(),
        Some(stem) => parent.join(stem),
        None => parent.to_path_buf(),
    }
}

fn child_module_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        format!("{parent}::{name}")
    }
}

fn join_module(base: &str, seg: &str) -> String {
    if base.is_empty() {
        seg.to_string()
    } else {
        format!("{base}::{seg}")
    }
}

fn parent_module(module: &str) -> String {
    match module.rfind("::") {
        Some(i) => module[..i].to_string(),
        None => String::new(),
    }
}

/// Split a trailing `as <ident>` alias off a single use path
/// (`crate::a::b as c` -> (`crate::a::b`, `Some("c")`)).
pub(crate) fn split_use_alias(path: &str) -> (&str, Option<String>) {
    let trimmed = path.trim();
    if let Some(pos) = trimmed.rfind(" as ") {
        let alias = trimmed[pos + 4..].trim();
        let valid = !alias.is_empty()
            && alias.chars().all(|c| c.is_alphanumeric() || c == '_')
            && !alias.chars().next().is_some_and(|c| c.is_ascii_digit());
        if valid {
            return (trimmed[..pos].trim_end(), Some(alias.to_string()));
        }
    }
    (trimmed, None)
}

/// Split a use tree into single paths, expanding one level of `{a, b}`.
/// Nested braces are flattened recursively.
pub(crate) fn split_use_paths(path: &str) -> Vec<String> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return vec![path.to_string()];
    }
    let path = path.trim();
    if let Some(open) = path.find('{') {
        let close = path.rfind('}').unwrap_or(path.len());
        // A `}` before the `{` means the braces are unbalanced (e.g.
        // `a}b{c` from a malformed or macro-adjacent use path): treat
        // the path literally rather than slicing an inverted range.
        if close <= open {
            return vec![path.to_string()];
        }
        let prefix = &path[..open];
        let inner = &path[open + 1..close];
        let suffix = &path[close + 1..];
        let mut out = Vec::new();
        for part in split_top_level_commas(inner) {
            let combined = format!("{prefix}{part}{suffix}");
            out.extend(split_use_paths(&combined));
        }
        return out;
    }
    vec![path.to_string()]
}

fn split_top_level_commas(s: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut current = String::new();
    for c in s.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(current.trim().to_string());
                current.clear();
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_string());
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn fixture(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/vertical-slice")
            .join(rel)
    }

    #[test]
    fn loads_crate_modules() {
        let project = RustProject::load(&fixture("app/src/lib.rs")).unwrap();
        assert!(project.modules.contains_key(""));
        assert!(project.modules.contains_key("format"));
        // main.rs is a separate crate root, not part of lib's module tree.
        assert_eq!(project.files.len(), 2);
    }

    #[test]
    fn resolves_crate_paths_to_symbols() {
        let project = RustProject::load(&fixture("app/src/lib.rs")).unwrap();
        let lib = fixture("app/src/lib.rs");
        let resolutions = project.resolve_use(&lib, "crate::format::format_name");
        assert_eq!(resolutions.len(), 1);
        let r = &resolutions[0];
        assert!(r.file.ends_with("format.rs"));
        assert_eq!(r.module, "format");
        assert_eq!(r.symbol.as_deref(), Some("format_name"));
        assert_eq!(r.symbol_kind, Some(SymbolKind::Function));
    }

    #[test]
    fn resolves_self_and_super() {
        let project = RustProject::load(&fixture("app/src/lib.rs")).unwrap();
        let format = fixture("app/src/format.rs");
        let r = &project.resolve_use(&format, "self::format_name")[0];
        assert!(r.file.ends_with("format.rs"));
        assert_eq!(r.symbol.as_deref(), Some("format_name"));

        // `super::transform_record` from format.rs reaches the crate root.
        let r = &project.resolve_use(&format, "super::transform_record")[0];
        assert!(r.file.ends_with("lib.rs"));
        assert_eq!(r.symbol.as_deref(), Some("transform_record"));
    }

    #[test]
    fn expands_braced_use_groups() {
        let project = RustProject::load(&fixture("app/src/lib.rs")).unwrap();
        let lib = fixture("app/src/lib.rs");
        let rs = project.resolve_use(&lib, "crate::format::{format_name, missing}");
        assert_eq!(rs.len(), 2);
        assert_eq!(rs[0].symbol.as_deref(), Some("format_name"));
        // `missing` doesn't exist: symbol is None but file/module resolve.
        assert_eq!(rs[1].symbol, None);
        assert!(rs[1].file.ends_with("format.rs"));
    }

    #[test]
    fn records_unresolved_generated_modules() {
        // main.rs declares `mod gen;` but gen.rs is generated at build time
        // and absent — must be recorded, not fatal.
        let project = RustProject::load(&fixture("app/src/main.rs")).unwrap();
        assert_eq!(project.unresolved_modules.len(), 1);
        assert_eq!(project.unresolved_modules[0].1, "gen");
    }

    #[test]
    fn resolves_use_alias() {
        let project = RustProject::load(&fixture("app/src/lib.rs")).unwrap();
        let lib = fixture("app/src/lib.rs");
        let r = &project.resolve_use(&lib, "crate::format::format_name as fname")[0];
        assert_eq!(r.symbol.as_deref(), Some("format_name"));
        assert_eq!(r.alias.as_deref(), Some("fname"));
        // Non-aliased imports report no alias.
        let r = &project.resolve_use(&lib, "crate::format::format_name")[0];
        assert_eq!(r.alias, None);
    }

    #[test]
    fn resolves_bare_module_prefixes() {
        let project = RustProject::load(&fixture("app/src/lib.rs")).unwrap();
        let format = fixture("app/src/format.rs");
        // `use super::*` reaches the resolver as the bare base `super`;
        // it must resolve to the parent module rather than panic.
        let r = &project.resolve_use(&format, "super")[0];
        assert!(r.file.ends_with("lib.rs"));
        assert_eq!(r.module, "");
        let r = &project.resolve_use(&format, "self")[0];
        assert!(r.file.ends_with("format.rs"));
        assert_eq!(r.module, "format");
        let r = &project.resolve_use(&format, "crate")[0];
        assert!(r.file.ends_with("lib.rs"));
    }

    #[test]
    fn treats_external_crates_as_unresolved() {
        let project = RustProject::load(&fixture("app/src/lib.rs")).unwrap();
        let lib = fixture("app/src/lib.rs");
        let rs = project.resolve_use(&lib, "std::io::BufRead");
        assert_eq!(rs.len(), 1);
        assert_eq!(rs[0].symbol, None);
        assert!(rs[0].file.ends_with("lib.rs"));
    }
}
