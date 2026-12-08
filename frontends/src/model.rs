//! Shared frontend model types: tiers, ranges, symbols, comments, imports.
//!
//! The canonical "language semantic model" vocabulary lives in
//! `strata_core::semantic_model` (the semantic fabric's language semantic
//! model row — see `docs/decisions/no-universal-ir.md`). This module
//! re-exports those types so existing `crate::model::` paths keep working,
//! and adds the tree-sitter-dependent helpers core cannot provide.
//!
//! Used by all language frontends so results are comparable across
//! languages. See `docs/architecture/frontend-model.md` for tier semantics.

pub use strata_core::semantic_model::{
    CallSite, Callee, Comment, FunctionCalls, Import, ImportedName, Position, Reference,
    ReferenceKind, SemanticFile, Symbol, SymbolKind, TextRange,
};

use tree_sitter::Node;

/// Frontend capability tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Zero = 0,
    One = 1,
    Two = 2,
    Three = 3,
    Four = 4,
    Five = 5,
}

/// A half-open source range for a syntax node: bytes and rows/columns.
pub fn range_of(node: &Node) -> TextRange {
    TextRange {
        start_byte: node.start_byte(),
        end_byte: node.end_byte(),
        start_row: node.start_position().row,
        start_col: node.start_position().column,
        end_row: node.end_position().row,
        end_col: node.end_position().column,
    }
}
