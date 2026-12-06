//! Shared frontend model types: tiers, ranges, symbols, comments.
//!
//! Used by all language frontends so results are comparable across
//! languages. See `docs/architecture/frontend-model.md` for tier semantics.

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

/// A source position: zero-based row/column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub row: usize,
    pub column: usize,
}

impl From<tree_sitter::Point> for Position {
    fn from(p: tree_sitter::Point) -> Self {
        Position {
            row: p.row,
            column: p.column,
        }
    }
}

/// A half-open source range `[start, end)` in bytes and rows/columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextRange {
    pub start_byte: usize,
    pub end_byte: usize,
    pub start_row: usize,
    pub start_col: usize,
    pub end_row: usize,
    pub end_col: usize,
}

impl TextRange {
    pub fn of(node: &tree_sitter::Node) -> Self {
        TextRange {
            start_byte: node.start_byte(),
            end_byte: node.end_byte(),
            start_row: node.start_position().row,
            start_col: node.start_position().column,
            end_row: node.end_position().row,
            end_col: node.end_position().column,
        }
    }
}

/// Kind of a declared symbol, generalized across languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    Function,
    Struct,
    Enum,
    Union,
    Trait,
    Impl,
    Module,
    Class,
    Use,
    Const,
    Static,
    TypeAlias,
    Macro,
    Variable,
}

impl SymbolKind {
    pub fn name(self) -> &'static str {
        match self {
            SymbolKind::Function => "function",
            SymbolKind::Struct => "struct",
            SymbolKind::Enum => "enum",
            SymbolKind::Union => "union",
            SymbolKind::Trait => "trait",
            SymbolKind::Impl => "impl",
            SymbolKind::Module => "module",
            SymbolKind::Class => "class",
            SymbolKind::Use => "use",
            SymbolKind::Const => "const",
            SymbolKind::Static => "static",
            SymbolKind::TypeAlias => "type",
            SymbolKind::Macro => "macro",
            SymbolKind::Variable => "variable",
        }
    }
}

/// A symbol declaration found in a source file (Tier 2 output).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
    pub range: TextRange,
    /// Kind-specific detail (impl self type, use path, etc.).
    pub detail: String,
    /// Semantic signature: normalized parameter/return type text for
    /// functions, the detail text for other kinds, empty when unknown.
    /// Whitespace is collapsed so it is stable across formatting changes.
    pub signature: String,
}

/// A comment extracted from source (Tier 1 output).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub range: TextRange,
    /// Raw comment text including the comment marker(s).
    pub text: String,
}
