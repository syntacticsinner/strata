//! Best-effort VCS revision detection.
//!
//! Reads `.git` metadata directly — never spawns `git` — so structured
//! results can carry a `snapshot.revision` without a subprocess or a
//! hard dependency on the VCS CLI.

use std::fs;
use std::path::{Path, PathBuf};

/// Return the short (12-char) HEAD commit hash for the git worktree
/// containing `path`, or `None` when `path` is not inside a git
/// worktree or the revision cannot be determined.
pub fn head_revision(path: &Path) -> Option<String> {
    let gitdir = find_git_dir(path)?;
    // Linked worktrees keep `HEAD` in the per-worktree gitdir but share
    // refs via `commondir`.
    let common = fs::read_to_string(gitdir.join("commondir"))
        .ok()
        .map(|t| resolve_adjacent(&gitdir, t.trim()))
        .filter(|p| p.is_dir());
    let ref_base = common.as_deref().unwrap_or(&gitdir);

    let head = fs::read_to_string(gitdir.join("HEAD")).ok()?;
    let head = head.trim();
    if let Some(reference) = head.strip_prefix("ref:") {
        resolve_ref(ref_base, reference.trim())
    } else {
        // Detached HEAD: the file holds the commit hash directly.
        head.split_whitespace()
            .next()
            .filter(|s| is_sha(s))
            .map(short)
    }
}

/// Walk ancestors of `path` for a `.git` entry (directory or worktree
/// `gitdir:` pointer file).
fn find_git_dir(path: &Path) -> Option<PathBuf> {
    let start = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent()?.to_path_buf()
    };
    for dir in start.ancestors() {
        let dotgit = dir.join(".git");
        if dotgit.is_dir() {
            return Some(dotgit);
        }
        if dotgit.is_file() {
            let text = fs::read_to_string(&dotgit).ok()?;
            let target = text.trim().strip_prefix("gitdir:")?.trim();
            let resolved = resolve_adjacent(dir, target);
            return resolved.is_dir().then_some(resolved);
        }
    }
    None
}

/// Resolve `target` (possibly relative) against `base`'s directory.
fn resolve_adjacent(base: &Path, target: &str) -> PathBuf {
    let p = Path::new(target);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p)
    }
}

/// Resolve a symbolic ref (`refs/heads/main`) to a commit hash: loose
/// ref file first, then `packed-refs`.
fn resolve_ref(gitdir: &Path, reference: &str) -> Option<String> {
    if let Ok(text) = fs::read_to_string(gitdir.join(reference)) {
        if let Some(sha) = text.split_whitespace().next() {
            if is_sha(sha) {
                return Some(short(sha));
            }
        }
    }
    let packed = fs::read_to_string(gitdir.join("packed-refs")).ok()?;
    for line in packed.lines() {
        if line.starts_with('#') || line.starts_with('^') {
            continue;
        }
        let mut parts = line.split_whitespace();
        if let (Some(sha), Some(name)) = (parts.next(), parts.next()) {
            if name == reference && is_sha(sha) {
                return Some(short(sha));
            }
        }
    }
    None
}

fn is_sha(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn short(sha: &str) -> String {
    sha[..12].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_revision_in_real_repo() {
        // This crate's own checkout is a git worktree.
        let rev = head_revision(Path::new(env!("CARGO_MANIFEST_DIR")));
        assert!(rev.is_some(), "expected a HEAD revision");
        assert_eq!(rev.unwrap().len(), 12);
    }

    #[test]
    fn returns_none_outside_worktree() {
        assert_eq!(head_revision(Path::new("/nonexistent-strata-path")), None);
    }
}
