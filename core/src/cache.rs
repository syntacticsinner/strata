//! Content-addressed on-disk cache for expensive per-file analysis
//! products (roadmap 2.3).
//!
//! The first cached product is the lowered CFG set produced by
//! `strata dataflow`: parsing and CFG construction dominate analysis
//! time, while the analyses themselves are cheap. [`ContentCache`]
//! stores serialized `(FunctionGraph, Variant)` pairs keyed by an
//! FNV-1a fingerprint of the language tag, file name, and source
//! bytes, so re-running `strata dataflow --cache <dir>` on an
//! unchanged file skips parsing and lowering entirely. Analysis
//! results are never cached: they are recomputed from the cached CFGs
//! on every run, so fact provenance (source path, producer,
//! assumptions, invocation variant) is always fresh.
//!
//! Entries are written atomically (temp file + rename) as JSON under
//! `<dir>/<kind>-<key>.json`. The cache is opt-in via `--cache` and
//! safe to delete at any time.
//!
//! Keys are content-addressed and salted with [`CACHE_FORMAT_VERSION`]
//! plus the producing crate version, so entries written by older
//! strata builds or payload formats are never reused after an upgrade
//! (roadmap 2E/E6 key contract: content + producer version). Callers
//! needing config/variant sensitivity fold those into the `seed`/key
//! inputs themselves (e.g. [`ContentCache::tree_key`]).

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::dataflow::FunctionGraph;
use crate::variant::Variant;

/// Bumped when cached payload shapes or key derivation change in a
/// way that would make old entries unsafe to reuse. Also folded into
/// `corpus run`'s options fingerprint so `--resume` does not reuse
/// results produced under a different analysis/format generation.
pub const CACHE_FORMAT_VERSION: &str = "10";

/// Hit/miss counters for one artifact kind (`semantic`, `graphs`,
/// `calls`, `variants`, …). Recorded by [`ContentCache::get_graphs`]
/// and [`ContentCache::get_entry`]; shared across clones of the same
/// cache so callers that fan the cache out (e.g. `ProjectContext`)
/// still report into one counter set (roadmap 4.1).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheKindStats {
    /// Lookups that returned a decodable entry.
    pub hits: u64,
    /// Lookups that missed (absent or undecodable entry).
    pub misses: u64,
}

/// An on-disk content-addressed cache directory.
#[derive(Clone)]
pub struct ContentCache {
    dir: PathBuf,
    stats: Arc<Mutex<BTreeMap<String, CacheKindStats>>>,
    tree_memo: Arc<Mutex<TreeKeyMemo>>,
}

/// Per-run memo of per-file content digests for
/// [`ContentCache::tree_key`]. Project loaders seed overlapping trees
/// (crate roots, nested source dirs), so without memoization every
/// seed re-reads every file's bytes. Entries live as long as the
/// [`ContentCache`] — one command invocation — matching the cache's
/// content-addressed lifetime assumptions.
#[derive(Debug, Default)]
struct TreeKeyMemo {
    /// (canonical root, path relative to that root) → FNV-1a of the
    /// file's content bytes. Only successfully read files are
    /// recorded; read failures are retried on the next lookup,
    /// matching the unmemoized behavior.
    digests: HashMap<(PathBuf, PathBuf), u64>,
}

/// Serialized form of one cached CFG plus its derived variant.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct GraphEntry {
    graph: FunctionGraph,
    variant: Variant,
}

/// One cache file: whether the source had syntax errors (so callers
/// can re-emit the warning on a hit) plus the lowered graphs.
#[derive(Debug, Serialize, Deserialize)]
struct GraphsEntry {
    had_error: bool,
    graphs: Vec<GraphEntry>,
}

impl ContentCache {
    /// Open (creating if needed) a cache directory.
    pub fn open(dir: impl AsRef<Path>) -> io::Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir)?;
        Ok(ContentCache {
            dir,
            stats: Arc::new(Mutex::new(BTreeMap::new())),
            tree_memo: Arc::new(Mutex::new(TreeKeyMemo::default())),
        })
    }

    /// Snapshot of per-kind lookup counters accumulated since this
    /// cache (or any clone sharing its stats) was opened. Diff two
    /// snapshots to attribute lookups to a phase or entry.
    pub fn stats(&self) -> BTreeMap<String, CacheKindStats> {
        self.stats.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn record(&self, kind: &str, hit: bool) {
        if let Ok(mut s) = self.stats.lock() {
            let e = s.entry(kind.to_string()).or_default();
            if hit {
                e.hits += 1;
            } else {
                e.misses += 1;
            }
        }
    }

    /// Cache key for a file's lowered CFGs: FNV-1a over the cache
    /// format version, producer (crate) version, language tag, file
    /// name (Go filename-implied build constraints make the name
    /// semantically relevant), and source bytes.
    pub fn graphs_key(language: &str, file_name: &str, content: &[u8]) -> String {
        file_content_key("graphs", language, file_name, content)
    }

    /// Cache key for a file's lowered [`SemanticFile`] plus parse
    /// diagnostics (roadmap 2E/E6): same inputs as
    /// [`ContentCache::graphs_key`] under a distinct kind seed.
    pub fn semantic_key(language: &str, file_name: &str, content: &[u8]) -> String {
        file_content_key("semantic", language, file_name, content)
    }

    /// Cache key for a file's derived per-entity [`Variant`] map
    /// (roadmap 4.1): same inputs as [`ContentCache::graphs_key`]
    /// under a distinct kind seed. Callers fold any extra inputs the
    /// variant computation reads (e.g. compile-command defines) into
    /// `file_name`, mirroring the `graphs` key contract.
    pub fn variants_key(language: &str, file_name: &str, content: &[u8]) -> String {
        file_content_key("variants", language, file_name, content)
    }

    fn entry_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("graphs-{key}.json"))
    }

    /// Look up cached lowered CFGs. Returns `None` on a miss or on any
    /// read/decode error (the cache is best-effort).
    pub fn get_graphs(&self, key: &str) -> Option<(bool, Vec<(FunctionGraph, Variant)>)> {
        let bytes = fs::read(self.entry_path(key)).ok();
        let entry = bytes.and_then(|b| serde_json::from_slice::<GraphsEntry>(&b).ok());
        self.record("graphs", entry.is_some());
        let entry = entry?;
        let graphs = entry
            .graphs
            .into_iter()
            .map(|e| (e.graph, e.variant))
            .collect();
        Some((entry.had_error, graphs))
    }

    /// Store lowered CFGs under `key`, replacing any prior entry.
    /// Write is atomic: a temp file is renamed into place so a crash
    /// cannot leave a truncated entry.
    pub fn put_graphs(
        &self,
        key: &str,
        had_error: bool,
        graphs: &[(FunctionGraph, Variant)],
    ) -> io::Result<()> {
        let entry = GraphsEntry {
            had_error,
            graphs: graphs
                .iter()
                .map(|(graph, variant)| GraphEntry {
                    graph: graph.clone(),
                    variant: variant.clone(),
                })
                .collect(),
        };
        let json = serde_json::to_vec(&entry)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let tmp = self.dir.join(format!("graphs-{key}.tmp"));
        fs::write(&tmp, json)?;
        fs::rename(&tmp, self.entry_path(key))
    }

    /// Look up a JSON-serialized cache entry of any serde type under
    /// `<kind>-<key>.json`. Returns `None` on a miss or decode error.
    pub fn get_entry<T>(&self, kind: &str, key: &str) -> Option<T>
    where
        T: for<'de> Deserialize<'de>,
    {
        let bytes = fs::read(self.dir.join(format!("{kind}-{key}.json"))).ok();
        let value = bytes.and_then(|b| serde_json::from_slice::<T>(&b).ok());
        self.record(kind, value.is_some());
        value
    }

    /// Store a JSON-serialized cache entry of any serde type under
    /// `<kind>-<key>.json`, atomically (temp file + rename).
    pub fn put_entry<T: Serialize>(&self, kind: &str, key: &str, value: &T) -> io::Result<()> {
        let json =
            serde_json::to_vec(value).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let tmp = self.dir.join(format!("{kind}-{key}.tmp"));
        fs::write(&tmp, json)?;
        fs::rename(&tmp, self.dir.join(format!("{kind}-{key}.json")))
    }

    /// Fingerprint a set of project input roots for content-addressed
    /// caching: FNV-1a over `seed` plus, for every regular file under
    /// `roots` (recursive, sorted by path) whose extension is in `exts`
    /// (empty `exts` means all files), the file's path relative to its
    /// root and a digest of its content bytes. Directories named in
    /// [`SKIP_DIRS`] are pruned. This is a conservative invalidation
    /// key: it covers everything the language loaders could read
    /// without re-implementing their discovery logic.
    ///
    /// Per-file content digests are memoized for this cache's lifetime
    /// (shared across clones), so overlapping roots do not re-read
    /// unchanged files. The emitted key folds digests rather than raw
    /// bytes and carries a scheme marker, so entries written by the
    /// pre-memoization key derivation are never reused — they are
    /// simply never hit again.
    pub fn tree_key(&self, seed: &str, roots: &[PathBuf], exts: &[&str]) -> String {
        let mut h = Fnv1a::new();
        h.write(seed.as_bytes());
        h.write(&[0]);
        h.write(CACHE_FORMAT_VERSION.as_bytes());
        h.write(&[0]);
        h.write(env!("CARGO_PKG_VERSION").as_bytes());
        h.write(&[0]);
        h.write(b"tree-digest-v1");
        h.write(&[0]);
        for root in roots {
            let root = root.canonicalize().unwrap_or_else(|_| root.clone());
            let mut files = Vec::new();
            collect_files(&root, &root, exts, &mut files);
            files.sort();
            for rel in files {
                let Some(digest) = self.file_digest(&root, &rel) else {
                    continue;
                };
                h.write(rel.to_string_lossy().as_bytes());
                h.write(&[0]);
                h.write(&digest.to_le_bytes());
                h.write(&[0]);
            }
        }
        format!("{:016x}", h.finish())
    }

    /// FNV-1a of the file at `root.join(rel)`, memoized per
    /// (canonical root, relative path) for the cache's lifetime.
    /// `None` when the file cannot be read — the caller skips it,
    /// exactly as the unmemoized walk did.
    fn file_digest(&self, root: &Path, rel: &Path) -> Option<u64> {
        let memo_key = (root.to_path_buf(), rel.to_path_buf());
        if let Ok(memo) = self.tree_memo.lock() {
            if let Some(digest) = memo.digests.get(&memo_key) {
                return Some(*digest);
            }
        }
        let bytes = fs::read(root.join(rel)).ok()?;
        let mut h = Fnv1a::new();
        h.write(&bytes);
        let digest = h.finish();
        if let Ok(mut memo) = self.tree_memo.lock() {
            memo.digests.insert(memo_key, digest);
        }
        Some(digest)
    }
}

/// Shared key derivation for per-file artifacts: FNV-1a over the kind
/// seed, cache format version, producer crate version, language tag,
/// file name, and content bytes.
fn file_content_key(kind: &str, language: &str, file_name: &str, content: &[u8]) -> String {
    let mut h = Fnv1a::new();
    h.write(kind.as_bytes());
    h.write(&[0]);
    h.write(CACHE_FORMAT_VERSION.as_bytes());
    h.write(&[0]);
    h.write(env!("CARGO_PKG_VERSION").as_bytes());
    h.write(&[0]);
    h.write(language.as_bytes());
    h.write(&[0]);
    h.write(file_name.as_bytes());
    h.write(&[0]);
    h.write(content);
    format!("{:016x}", h.finish())
}

/// Directory names pruned from [`ContentCache::tree_key`] walks.
pub const SKIP_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "target",
    "node_modules",
    "__pycache__",
    ".venv",
    "venv",
    "dist",
    "build",
    ".idea",
    ".vscode",
];

/// Recursively collect regular files under `dir` (relative to `root`)
/// whose extension is in `exts` (`exts` empty matches all files).
fn collect_files(root: &Path, dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_ref()) {
                collect_files(root, &path, exts, out);
            }
        } else if ft.is_file() {
            let included = exts.is_empty()
                || path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| exts.contains(&e));
            if included {
                if let Ok(rel) = path.strip_prefix(root) {
                    out.push(rel.to_path_buf());
                }
            }
        }
    }
}

/// FNV-1a 64-bit hash (same construction as `config`'s content
/// fingerprint; duplicated to keep this module self-contained).
struct Fnv1a(u64);

impl Fnv1a {
    fn new() -> Self {
        Fnv1a(0xcbf29ce484222325)
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x100000001b3);
        }
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dataflow::{BasicBlock, DefId, Definition, SourcePos, Statement};

    fn sample_graph() -> FunctionGraph {
        FunctionGraph {
            name: "f".to_string(),
            entry: 0,
            blocks: vec![BasicBlock {
                id: 0,
                statements: vec![Statement {
                    uses: vec![],
                    defs: vec![Definition {
                        id: DefId(0),
                        variable: "x".to_string(),
                        pos: SourcePos { row: 0, col: 0 },
                        value: None,
                        rhs_is_call: false,
                        uninitialized: false,
                    }],

                    expr_uses: Vec::new(),

                    ..Default::default()
                }],
                successors: vec![],
            }],
            branches: Vec::new(),

            ..Default::default()
        }
    }

    #[test]
    fn cache_roundtrip_and_key_stability() {
        let dir = std::env::temp_dir().join(format!("strata-cache-test-{}", std::process::id()));
        let cache = ContentCache::open(&dir).unwrap();
        let key = ContentCache::graphs_key("js", "a.js", b"const x = 1;");
        assert!(cache.get_graphs(&key).is_none(), "expected a miss");

        let graphs = vec![(sample_graph(), Variant::agnostic())];
        cache.put_graphs(&key, false, &graphs).unwrap();
        let (had_error, got) = cache.get_graphs(&key).unwrap();
        assert!(!had_error);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0.name, "f");
        assert_eq!(got[0].1, Variant::agnostic());

        // Same inputs -> same key; different content/name/language ->
        // different key.
        assert_eq!(ContentCache::graphs_key("js", "a.js", b"const x = 1;"), key);
        assert_ne!(ContentCache::graphs_key("js", "a.js", b"const x = 2;"), key);
        assert_ne!(ContentCache::graphs_key("js", "b.js", b"const x = 1;"), key);
        assert_ne!(ContentCache::graphs_key("py", "a.js", b"const x = 1;"), key);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn generic_entries_roundtrip() {
        let dir = std::env::temp_dir().join(format!("strata-cache-gen-{}", std::process::id()));
        let cache = ContentCache::open(&dir).unwrap();
        assert!(cache.get_entry::<Vec<String>>("calls", "k1").is_none());
        cache
            .put_entry("calls", "k1", &vec!["a".to_string(), "b".to_string()])
            .unwrap();
        assert_eq!(
            cache.get_entry::<Vec<String>>("calls", "k1").unwrap(),
            vec!["a".to_string(), "b".to_string()]
        );
        // Wrong kind misses.
        assert!(cache.get_entry::<Vec<String>>("graphs", "k1").is_none());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn stats_track_hits_and_misses_per_kind() {
        let dir = std::env::temp_dir().join(format!("strata-cache-stats-{}", std::process::id()));
        let cache = ContentCache::open(&dir).unwrap();
        let key = ContentCache::graphs_key("js", "a.js", b"const x = 1;");
        assert!(cache.get_graphs(&key).is_none());
        let graphs = vec![(sample_graph(), Variant::agnostic())];
        cache.put_graphs(&key, false, &graphs).unwrap();
        assert!(cache.get_graphs(&key).is_some());
        cache
            .put_entry("calls", "k", &vec!["a".to_string()])
            .unwrap();
        let _ = cache.get_entry::<Vec<String>>("calls", "k");
        let _ = cache.get_entry::<Vec<String>>("calls", "absent");

        let stats = cache.stats();
        assert_eq!(stats["graphs"].hits, 1);
        assert_eq!(stats["graphs"].misses, 1);
        assert_eq!(stats["calls"].hits, 1);
        assert_eq!(stats["calls"].misses, 1);
        // Clones share the same counters.
        let clone = cache.clone();
        let _ = clone.get_entry::<Vec<String>>("calls", "absent");
        assert_eq!(cache.stats()["calls"].misses, 2);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn tree_key_tracks_file_contents() {
        let dir = std::env::temp_dir().join(format!(
            "strata-cache-tree-{}-{}",
            std::process::id(),
            jiff::Timestamp::now().as_nanosecond()
        ));
        let src = dir.join("src");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::create_dir_all(src.join("node_modules")).unwrap();
        fs::write(src.join("a.py"), "x = 1").unwrap();
        fs::write(src.join("sub").join("b.py"), "y = 2").unwrap();
        fs::write(src.join("ignored.txt"), "no").unwrap();
        fs::write(src.join("node_modules").join("c.py"), "z = 3").unwrap();

        let cache_dir = dir.join("cache");
        let cache = ContentCache::open(&cache_dir).unwrap();
        let roots = vec![dir.clone()];
        let key1 = cache.tree_key("seed", &roots, &["py"]);
        // Deterministic.
        assert_eq!(cache.tree_key("seed", &roots, &["py"]), key1);
        // Content change invalidates. The memo is per cache
        // instance, so a fresh cache sees the new bytes; within one
        // instance the memo assumes files do not change mid-run.
        fs::write(src.join("a.py"), "x = 2").unwrap();
        let fresh = ContentCache::open(&cache_dir).unwrap();
        assert_ne!(fresh.tree_key("seed", &roots, &["py"]), key1);
        // Filtered-out files and pruned dirs do not affect the key.
        fs::write(src.join("ignored.txt"), "changed").unwrap();
        fs::write(src.join("node_modules").join("c.py"), "z = 4").unwrap();
        let key2 = fresh.tree_key("seed", &roots, &["py"]);
        fs::write(src.join("ignored.txt"), "changed again").unwrap();
        assert_eq!(fresh.tree_key("seed", &roots, &["py"]), key2);
        fs::remove_dir_all(&dir).ok();
    }
}
