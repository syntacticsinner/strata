//! Canonical entity identity (planning 2A; `docs/planning/integration-contracts.md` §1).
//!
//! An [`EntityKey`] is the deterministic, snapshot-local identity of a
//! repository entity: kind, file, qualified symbol path, optional
//! language, and an optional disambiguator for same-name collisions.
//! It serializes to one canonical string form used by facts, CLI output,
//! plugins, and concept classifications:
//!
//! - file entities: `file:path/to/file.rs`
//! - path-like module entities: `module:path/to/mod`
//! - other entities: `function:path/to/file.rs::Container::name`
//!   (the qualified symbol path is `::`-joined; the leaf is `name`)
//! - disambiguated entities append `#<disambiguator>`
//!   (e.g. `function:src/lib.rs::helper#12` for a second `helper` at
//!   row 12)
//!
//! Call-graph entity ids (`call_edge` facts, `CallGraph::functions`)
//! use the `function:` kind prefix; concept classifications use `file:`
//! and `function:` (plus `module:`/`class:` where produced). Bare
//! entity suffixes (`name`, `Type::method`) remain valid *query*
//! inputs — [`FactStore::callers_of`] matches them as id suffixes — but
//! stored ids are always canonical.
//!
//! Documented limitations of the string form (shared with the formats it
//! replaces): file paths may not contain `::`, and symbol names may not
//! contain `#` or `::` — neither occurs in the supported languages.
//! `language` is carried structurally for future use but is not part of
//! the canonical string; durable cross-revision identity (entity UIDs)
//! is a separate, confidence-scored concern per the contract.

use std::fmt;
use std::path::Path;

/// Kind of a repository entity.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EntityKind {
    /// A whole file (or file-like entity such as a Makefile).
    File,
    /// A function, method, or other callable.
    Function,
    /// A module or namespace.
    Module,
    /// A class, struct, or similar type container.
    Class,
    /// Any other kind, stored verbatim (e.g. `symbol`, `target`).
    Other(String),
}

impl EntityKind {
    /// The canonical kind tag used in serialized entity ids.
    pub fn as_str(&self) -> &str {
        match self {
            EntityKind::File => "file",
            EntityKind::Function => "function",
            EntityKind::Module => "module",
            EntityKind::Class => "class",
            EntityKind::Other(s) => s.as_str(),
        }
    }

    fn parse(s: &str) -> EntityKind {
        match s {
            "file" => EntityKind::File,
            "function" => EntityKind::Function,
            "module" => EntityKind::Module,
            "class" => EntityKind::Class,
            other => EntityKind::Other(other.to_string()),
        }
    }
}

/// Deterministic snapshot-local identity of a repository entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityKey {
    pub kind: EntityKind,
    /// Repo- or project-relative file path, `/`-separated.
    pub file: String,
    /// Qualified container segments (`Type`, `Class`, `module`),
    /// excluding the leaf `name`.
    pub path: Vec<String>,
    /// Leaf entity name.
    pub name: String,
    /// Language display name when known (not part of the canonical
    /// string; carried for structured consumers).
    pub language: Option<String>,
    /// Collision disambiguator rendered as `#<value>` (e.g. a source
    /// row or signature hash). Not part of `name`/`path`.
    pub disambiguator: Option<String>,
}

/// Normalize a filesystem path for canonical entity ids: `/` separators.
fn normalize_file(path: &str) -> String {
    path.replace('\\', "/")
}

impl EntityKey {
    /// Key for a whole-file entity (`file:path`).
    pub fn file(path: impl AsRef<Path>) -> EntityKey {
        EntityKey {
            kind: EntityKind::File,
            file: normalize_file(&path_as_string(path.as_ref())),
            path: Vec::new(),
            name: String::new(),
            language: None,
            disambiguator: None,
        }
    }

    /// Key for a module/namespace entity (`module:path/to/mod`).
    /// Modules serialize path-like, like files: the whole module path
    /// is stored in `file`.
    pub fn module(path: impl AsRef<Path>) -> EntityKey {
        let mut k = EntityKey::file(path);
        k.kind = EntityKind::Module;
        k
    }

    /// Key for a callable entity from a `::`-qualified name
    /// (`name`, `Type::method`, `Class::Inner::fn`).
    pub fn function(file: impl AsRef<Path>, qualifier: &str) -> EntityKey {
        Self::qualified(EntityKind::Function, file, qualifier)
    }

    /// Key for any non-file kind from a `::`-qualified name.
    pub fn qualified(kind: EntityKind, file: impl AsRef<Path>, qualifier: &str) -> EntityKey {
        let segments: Vec<String> = qualifier
            .split("::")
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        let name = segments.last().cloned().unwrap_or_default();
        let path = segments[..segments.len().saturating_sub(1)].to_vec();
        EntityKey {
            kind,
            file: normalize_file(&path_as_string(file.as_ref())),
            path,
            name,
            language: None,
            disambiguator: None,
        }
    }

    /// Set the optional language tag (structured field only).
    pub fn with_language(mut self, language: impl Into<String>) -> EntityKey {
        self.language = Some(language.into());
        self
    }

    /// Set the collision disambiguator (rendered `#<value>`).
    pub fn with_disambiguator(mut self, disambiguator: impl Into<String>) -> EntityKey {
        self.disambiguator = Some(disambiguator.into());
        self
    }

    /// The qualified symbol path without the leaf (`Type::Inner`), or
    /// empty for unqualified entities.
    pub fn qualifier(&self) -> String {
        self.path.join("::")
    }

    /// The qualified entity name: `Container::name` or `name`.
    pub fn qualified_name(&self) -> String {
        let mut q = self.qualifier();
        if !q.is_empty() {
            q.push_str("::");
        }
        q.push_str(&self.name);
        q
    }

    /// The canonical serialized entity id.
    ///
    /// `file:` and bare `module:` keys are path-like (`kind:path`); every
    /// other kind appends `::{qualified_name}`. A `module:` key with an
    /// empty qualified name is the path-like module form.
    pub fn to_canonical_string(&self) -> String {
        let mut s = format!("{}:{}", self.kind.as_str(), self.file);
        let qn = self.qualified_name();
        if !qn.is_empty() {
            s.push_str("::");
            s.push_str(&qn);
        }
        if let Some(d) = &self.disambiguator {
            s.push('#');
            s.push_str(d);
        }
        s
    }

    /// Parse a canonical entity id. Returns `None` for malformed input
    /// (no `kind:` prefix, empty file, or an empty qualified name for
    /// kinds that require one).
    pub fn parse(id: &str) -> Option<EntityKey> {
        let (kind_str, rest) = id.split_once(':')?;
        let kind = EntityKind::parse(kind_str);
        if kind == EntityKind::File {
            if rest.is_empty() {
                return None;
            }
            return Some(EntityKey {
                kind,
                file: normalize_file(rest),
                path: Vec::new(),
                name: String::new(),
                language: None,
                disambiguator: None,
            });
        }
        // Non-file: `[file][::qualified][#disambiguator]`. The file ends
        // at the first `::`; a missing `::` means a path-like module
        // key. Symbol names cannot contain `#`.
        let (file, entity) = match rest.split_once("::") {
            Some((f, e)) => (f, e),
            None => (rest, ""),
        };
        if file.is_empty() {
            return None;
        }
        let (entity, disambiguator) = match entity.split_once('#') {
            Some((e, d)) => (e, Some(d.to_string())),
            None => (entity, None),
        };
        let mut key = EntityKey::qualified(kind, file, entity);
        key.disambiguator = disambiguator;
        if key.name.is_empty() && key.kind != EntityKind::Module {
            return None;
        }
        Some(key)
    }
}

impl fmt::Display for EntityKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_canonical_string())
    }
}

fn path_as_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Canonical entity id for a callable: `function:{file}::{qualifier}`.
/// This is the form stored in `call_edge` fact `caller`/`callee`
/// columns and `CallGraph::functions`.
pub fn function_entity_id(file: impl AsRef<Path>, qualifier: &str) -> String {
    EntityKey::function(file, qualifier).to_canonical_string()
}

/// Rewrite the file portion of a canonical entity id relative to
/// `base` when the file lies under it, producing `/`-separated
/// relative paths. Returns the id unchanged when it does not parse
/// or its file is not under `base`.
///
/// Project loaders (`RustProject`, `PythonProject`, ...) canonicalize
/// file paths, so call-graph entity ids embed absolute paths while
/// [`EntityKey`]-based producers (`strata entities`, `strata
/// concepts`) emit paths relative to the analysis root. Relativizing
/// at store time keeps `call_edge` endpoints joinable with the other
/// fact families and makes fact stores portable across machines.
pub fn relativize_entity_id(id: &str, base: &Path) -> String {
    let Some(mut key) = EntityKey::parse(id) else {
        return id.to_string();
    };
    let Ok(rel) = Path::new(&key.file).strip_prefix(base) else {
        return id.to_string();
    };
    if rel.as_os_str().is_empty() {
        return id.to_string();
    }
    key.file = normalize_file(&path_as_string(rel));
    key.to_canonical_string()
}

/// The entity-qualifier portion (`Container::name`) of a canonical
/// entity id located in `file`, or `None` when `id` is not a
/// `function:`/`module:`/`class:` id for that file. Tolerates
/// `/`-vs-`\\` separator differences between the stored id and the
/// caller's path.
pub fn entity_qualifier<'a>(id: &'a str, file: &Path) -> Option<&'a str> {
    let file_str = normalize_file(&path_as_string(file));
    // Fast path: exact prefix match.
    for kind in ["function", "class"] {
        let prefix = format!("{kind}:{file_str}::");
        if let Some(rest) = id.strip_prefix(prefix.as_str()) {
            return Some(rest);
        }
    }
    // Fallback: parse and compare the file component.
    let key = EntityKey::parse(id)?;
    if key.kind == EntityKind::File || key.file != file_str {
        return None;
    }
    // Reconstructing would allocate; instead locate the qualifier as
    // the substring after the first `::` following the file part.
    let after_kind = id.split_once(':')?.1;
    let file_end = after_kind.find("::")?;
    let entity = &after_kind[file_end + 2..];
    if entity.is_empty() {
        return None;
    }
    Some(entity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_key_serializes() {
        let k = EntityKey::file("app/src/lib.rs");
        assert_eq!(k.to_canonical_string(), "file:app/src/lib.rs");
    }

    #[test]
    fn function_key_serializes_qualified() {
        let k = EntityKey::function("app/src/lib.rs", "Foo::bar");
        assert_eq!(k.to_canonical_string(), "function:app/src/lib.rs::Foo::bar");
        assert_eq!(k.qualified_name(), "Foo::bar");
        assert_eq!(k.name, "bar");
        assert_eq!(k.path, vec!["Foo".to_string()]);
    }

    #[test]
    fn disambiguator_appends_hash() {
        let k = EntityKey::function("src/lib.rs", "helper").with_disambiguator("12");
        assert_eq!(k.to_canonical_string(), "function:src/lib.rs::helper#12");
    }

    #[test]
    fn parse_roundtrips() {
        for id in [
            "file:app/src/lib.rs",
            "function:app/src/lib.rs::transform_record",
            "function:app/src/lib.rs::Foo::bar",
            "function:app/src/lib.rs::helper#12",
            "module:src/pkg",
            "class:src/lib.rs::Foo",
        ] {
            let key = EntityKey::parse(id).unwrap_or_else(|| panic!("parse {id}"));
            assert_eq!(key.to_canonical_string(), id, "roundtrip {id}");
        }
    }

    #[test]
    fn parse_rejects_malformed() {
        assert!(EntityKey::parse("no-colon").is_none());
        assert!(EntityKey::parse("file:").is_none());
        assert!(EntityKey::parse("function:file.rs").is_none());
        assert!(EntityKey::parse("function:file.rs::").is_none());
    }

    #[test]
    fn entity_qualifier_strips_file_prefix() {
        let id = "function:app/src/lib.rs::Foo::bar";
        assert_eq!(
            entity_qualifier(id, Path::new("app/src/lib.rs")),
            Some("Foo::bar")
        );
        assert_eq!(entity_qualifier(id, Path::new("app/src/other.rs")), None);
        assert_eq!(
            entity_qualifier("file:app/src/lib.rs", Path::new("app/src/lib.rs")),
            None
        );
    }

    #[test]
    fn nested_and_same_name_entities_disambiguate() {
        // Nested functions and same-name entities in one file stay
        // distinct: the qualified path separates scopes, and the
        // disambiguator separates true collisions.
        let outer = EntityKey::function("src/lib.rs", "Outer::inner");
        let sibling = EntityKey::function("src/lib.rs", "inner");
        assert_ne!(outer.to_canonical_string(), sibling.to_canonical_string());
        let first = EntityKey::function("src/lib.rs", "helper").with_disambiguator("10");
        let second = EntityKey::function("src/lib.rs", "helper").with_disambiguator("42");
        assert_ne!(first.to_canonical_string(), second.to_canonical_string());
        // Same qualified name in different files stays distinct.
        let a = EntityKey::function("src/a.rs", "helper");
        let b = EntityKey::function("src/b.rs", "helper");
        assert_ne!(a.to_canonical_string(), b.to_canonical_string());
    }

    #[test]
    fn relativize_entity_id_rewrites_file_portion() {
        let base = Path::new("/repo");
        assert_eq!(
            relativize_entity_id("function:/repo/app/src/lib.rs::f", base),
            "function:app/src/lib.rs::f"
        );
        assert_eq!(
            relativize_entity_id("function:/repo/app/src/lib.rs::Foo::bar#3", base),
            "function:app/src/lib.rs::Foo::bar#3"
        );
        assert_eq!(
            relativize_entity_id("file:/repo/app/src/lib.rs", base),
            "file:app/src/lib.rs"
        );
        // Outside the base, unparseable, or already-relative ids pass
        // through unchanged.
        assert_eq!(
            relativize_entity_id("function:/other/x.rs::f", base),
            "function:/other/x.rs::f"
        );
        assert_eq!(
            relativize_entity_id("function:app/src/lib.rs::f", base),
            "function:app/src/lib.rs::f"
        );
        assert_eq!(relativize_entity_id("not-an-id", base), "not-an-id");
        // A file exactly at the base stays absolute (empty rel path).
        assert_eq!(
            relativize_entity_id("function:/repo::f", base),
            "function:/repo::f"
        );
    }

    #[test]
    fn generated_file_paths_are_ordinary_files() {
        // Generated sources are identified by path like any other file;
        // no special identity handling is required at this layer.
        let k = EntityKey::function("target/generated/bindings.rs", "init");
        assert_eq!(
            k.to_canonical_string(),
            "function:target/generated/bindings.rs::init"
        );
        assert_eq!(EntityKey::parse(&k.to_canonical_string()), Some(k));
    }

    #[test]
    fn windows_separators_normalize() {
        let k = EntityKey::function("app\\src\\lib.rs", "f");
        assert_eq!(k.to_canonical_string(), "function:app/src/lib.rs::f");
    }
}
