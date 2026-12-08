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
//! `<dir>/graphs-<key>.json`. The cache is opt-in via `--cache` and
//! safe to delete at any time.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::dataflow::FunctionGraph;
use crate::variant::Variant;

/// An on-disk content-addressed cache directory.
pub struct ContentCache {
    dir: PathBuf,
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
        Ok(ContentCache { dir })
    }

    /// Cache key for a file's lowered CFGs: FNV-1a over the language
    /// tag, file name (Go filename-implied build constraints make the
    /// name semantically relevant), and source bytes.
    pub fn graphs_key(language: &str, file_name: &str, content: &[u8]) -> String {
        let mut h = Fnv1a::new();
        h.write(language.as_bytes());
        h.write(&[0]);
        h.write(file_name.as_bytes());
        h.write(&[0]);
        h.write(content);
        format!("{:016x}", h.finish())
    }

    fn entry_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("graphs-{key}.json"))
    }

    /// Look up cached lowered CFGs. Returns `None` on a miss or on any
    /// read/decode error (the cache is best-effort).
    pub fn get_graphs(&self, key: &str) -> Option<(bool, Vec<(FunctionGraph, Variant)>)> {
        let bytes = fs::read(self.entry_path(key)).ok()?;
        let entry: GraphsEntry = serde_json::from_slice(&bytes).ok()?;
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
                    }],
                }],
                successors: vec![],
            }],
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
}
