//! Shared recursion-depth guard for syntax-tree walks.
//!
//! Frontend semantic extraction and CFG lowering recurse over
//! tree-sitter nodes; hostile input with deeply nested expressions
//! (e.g. `x = ((((...))))`) can otherwise overflow the stack
//! (AUDIT-SEC-001). Recursive functions take a [`DepthGuard`] on
//! entry; once [`MAX_DEPTH`] nested guarded calls are active the
//! guard refuses and the callee returns its empty/default result,
//! which degrades gracefully to an under-approximation of the deep
//! subtree rather than a crash.
//!
//! The counter is thread-local so parallel analysis (`rayon`) and
//! nested CLI invocations cannot leak depth across files.

use std::cell::Cell;

/// Maximum nested guarded calls on one thread. Sized so the deepest
/// realistic recursion (several instrumented frames per syntax level —
/// e.g. walker + child-iteration helper + closure — each a few hundred
/// bytes to a few KiB in debug builds) fits a default 2 MiB stack for
/// library consumers; `strata`'s CLI workers install 256 MiB stacks
/// (`cli/src/main.rs::WORKER_STACK_SIZE`) regardless. Beyond the cap
/// walks degrade to an under-approximation rather than crash.
pub const MAX_DEPTH: usize = 256;

thread_local! {
    static DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// RAII guard for one recursion level. While held it counts toward
/// [`MAX_DEPTH`]; dropping it releases the level, including on early
/// return.
///
/// The struct deliberately carries a runtime field: a zero-sized
/// guard can be const-promoted by the compiler, which observably
/// shortened the guard's lifetime in deeply recursive debug builds
/// (the drop ran while the owning frame was still on the stack).
pub struct DepthGuard {
    active: bool,
}

impl DepthGuard {
    /// Enter one recursion level. When the limit is already reached
    /// the returned guard is inactive: it counts for nothing and its
    /// drop is a no-op, so callers only need `if !_depth.active {
    /// return ...; }`.
    #[must_use]
    pub fn enter() -> DepthGuard {
        DEPTH.with(|d| {
            let v = d.get();
            if v >= MAX_DEPTH {
                DepthGuard { active: false }
            } else {
                d.set(v + 1);
                DepthGuard { active: true }
            }
        })
    }

    /// Whether this guard holds a live recursion level.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Current nesting depth on this thread (diagnostics/tests).
    pub fn current() -> usize {
        DEPTH.with(Cell::get)
    }
}

impl Drop for DepthGuard {
    fn drop(&mut self) {
        if self.active {
            DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recurse(n: usize) -> usize {
        let _g = DepthGuard::enter();
        if !_g.is_active() {
            return n;
        }
        if n == 0 {
            return 0;
        }
        recurse(n - 1)
    }

    #[test]
    fn guard_bounds_recursion() {
        // Far deeper than MAX_DEPTH: must terminate via the guard.
        recurse(1_000_000);
        assert!(DepthGuard::current() < MAX_DEPTH);
    }
}
